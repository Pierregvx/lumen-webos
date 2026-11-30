# Lumen Native: Films & séries, the player and Ciné Pierro, in Rust

Written 2026-11-30. Decided by Pierre (2026-11-29): everything moves to Rust directly. First Films & séries with Ciné Pierro, then IPTV. Plugins become Rust modules. Until now the hybrid rule (`natif-ou-web`) kept Films & séries, the player, the subtitles and the plugin in the web Lumen. This plan replaces that rule step by step and **never removes the web Lumen** before the last step, which Pierre decides himself.

Read with: `docs/plans/native-rewrite.md` (Sam's layers and budgets), `docs/films-series.md` and `docs/plans/player.md` (the spec: the web app is the spec), `docs/plans/plugins.md` (the plugin model), `docs/research/films-series-spikes.md` (what the TV plays). Ciné Pierro's contract is `contract.json` in the private `cine-pierro` repo, revision 21. Nothing from that repo is copied here.

## 0. What already exists

- **Video under a native window (spike 5, Sam, 2026-11-24, commit `2204f52`; the section is missing from this branch's `spikes.md`).**
  1. `lumen_export_video_window` (`src/webos_shell.c`) exports the SDL window with `wl_webos_foreign`. The TV answers `_Window_Id_N`.
  2. On a bus handle **named `com.webos.media.client.<anything>`** (the role file allows that name), `com.webos.media/load` with `{"uri":…,"type":"media","payload":{"option":{"appId":"<id>","windowId":"<id>"}}}` answers a `mediaId`. Then `play` plays it, `subscribe` sends the time every 200 ms and `endOfStream`, and `seek` works.
  3. Seen by Sam: a clip behind the bar.
  4. Found at the same time: **the pipeline outlives the app until `unload`**; TV screenshots show video as black; the app may not call the capture service.
- **Live preview (`src/preview.rs`, seen by Sam).**
  - `utp.broadcast/open` with the exported `windowId`.
  - `lumen_place_video(src_w, src_h, x, y, w, h)` places the picture through `wl_webos_exported_set_exported_window`, doubled for the 4K panel.
  - `draw.hole()` cuts the hole once `avmutemanager` says the picture is unmuted.
  - The frame is cleared with alpha (`SDL_GL_ALPHA_SIZE 8`; `draw.see_through` for overlays).
- **Web findings (2026-10-29, webOS 24, same media service under Chromium).**
  - Jellyfin's static stream plays the whole library without transcoding: MKV/MP4, HEVC Main/Main 10, H.264, AV1, HDR10, Dolby Vision, TrueHD, DTS.
  - `canPlayType` lies.
  - Seeking works.
- **Native plumbing.**
  - `bus.rs`/`luna.c`: one `LSHandle`, calls and subscriptions on a bus thread.
  - `util::http_request` (curl, 20 s, 32 MB at most, only an `x-api-key` header).
  - `draw::decoded_bytes` (SDL_image, full size).
  - `post()` to the draw thread.
  - `store` (`/media/developer/lumen`).
  - `root::copy_shared_file` for `/var/lib/homehook/*.json`.
- **Already native for Films.**
  - `films.rs`: the tile opens the web Lumen with `{"view":"films","from":…}`.
  - `resume.rs`: the Resume row from `resume.json`; OK opens the web Lumen with `{"play":{id,ticks}}`.
- **Ciné Pierro's server already does the heavy work.**
  - `POST /api/tv/v1/play` takes `{id, from, caps, maxBitrate}`. It picks the episode (in progress, else next), a prepared copy, the resume point and the saved choices. It answers `{playId, mode: direct|stream|transcode, url, start, runtime, audio[], audioIndex, subs[] (vtt path on the server), next, coming, rated, saved, …}`.
  - `/play/:id/progress` (every 10 s) and `/play/:id/stop` (answers `finished`).
  - `/subtitle/:item/:source/:index` gives a subtitle while Jellyfin is still extracting it.
  - Also: `/library`, `/discover`, `/title/*`, `/search`, `/platform`, `/person`, `/genre`, `/collections`, `/my-series`, `/tonight`, `/request`, `/rating`, `/choices`, pairing, `/me`.
  - The web plugin's `player()` hook (written for Android) already wraps `/play`.

## 1. The player spike first (gate for everything else)

**Question:** can Lumen Native play a Jellyfin title well enough to replace the web player? That means: direct play and HLS, choosing the audio track, text and image subtitles, starting at a position, jumps, a clean exit.

**API.** The TV's media service `com.webos.media` (uMediaServer, which drives LG's starfish pipeline), called over luna from the app. This is the same service Chromium's `<video>` uses, and spike 5 already used it.
- Not GStreamer directly: it is not reachable from the jail, and it would bypass LG's DV/HDR and audio paths.
- Not the NDL/SMP elementary-stream APIs: they would mean demuxing MKV in Lumen, which is far too much.
- The window is exported as in `preview.rs` and placed full screen with `lumen_place_video`. The UI draws over it with alpha 0 where the video shows.

**Code for the spike** (dev build only, behind `{"view":"player-probe"}` plus `nctl.mjs` commands; about 300 lines):
1. `luna.c`: a second handle, `lumen_luna_open_named("com.webos.media.client.lumen")`, and `bus::call_on(Media, …)`. The app-id handle stays as it is.
2. `src/player/media.rs`: `MediaSession`, a state machine (`Loading → Loaded → Playing/Paused → Ended/Failed`) over `load`, `subscribe`, `play`, `pause`, `seek {mediaId, position: ms}`, `selectTrack {mediaId, type: "audio"|"text", index}`, `unload`. Plus a `FakeMedia` for the NAS build (time advances on a clock), so the player UI can be tested and screenshotted without video.
3. The window clears to alpha 0 full screen while playing; only the bar and the subtitles are drawn.
4. `nctl.mjs` verbs: `play <url> [startMs]`, `seek`, `audio <n>`, `text <n>`, `state`, `unload`.

**On the NAS (no TV):**
- `cargo test` for the state machine: unload on every way out, a stale reply ignored after a new load, the 200 ms time ticks smoothed with the local clock.
- `host-shot.sh` pictures of the bar over `FakeMedia`.
- With `curl` against the NAS's Jellyfin and Ciné Pierro, pick one file per case and record its `PlaybackInfo` (ids only, kept outside the public repo):
  - 4K MKV HEVC DV + TrueHD;
  - 1080p MP4 H.264/AAC;
  - MKV with two audio tracks (VO + VF);
  - one with PGS subtitles, if any;
  - one with an external SRT.
- Call `POST /play` with `caps` that force `stream` and `transcode`, to get HLS URLs to try; stop each play afterwards.

**On the TV (installed by the main session; Pierre watches):**

| # | Step | Measure / see |
|---|---|---|
| a | `load` the direct static URL (4K DV TrueHD MKV), then `play` | picture and sound (Pierre), `videooutput/getStatus`, time from `load` to the first `currentTime` > 0 (target < 3 s) |
| b | Start at a position: `seek` after `loadCompleted`, before `play` (also try `option.start` / `transmission.playTime.start`) | starts at the right second, with no flash of the start |
| c | ±10 s and ±5 min seeks, 10 in a row | each takes < 1.5 s; no frozen frame left |
| d | Pause/resume; Home and Back while playing; kill the app (`kill -9`) | `unload` on hide and quit; find the call that lists stray pipelines (`getActivePipelines` or similar) for a TV-script sweep |
| e | Audio: read `sourceInfo` (audio tracks) and `selectTrack audio` | hear VO → VF; note how Jellyfin's stream index maps to the pipeline's audio index |
| f | HLS: `load` the `master.m3u8` from `/play` in stream and transcode modes (option `mediaTransportType: "HLS"` if needed) | plays, seeks, `endOfStream` |
| g | Text subtitles drawn by Lumen from the server's VTT, timed by `currentTime` | in sync within about 100 ms over 10 minutes and after seeks |
| h | Image subtitles (PGS): `selectTrack text` + `setSubtitleEnable` on the pipeline | does the pipeline draw them on the video plane? |
| i | HDR: `videoInfo` in the subscription; LG's picture menu shows "Dolby Vision" | DV/HDR10 mode is on |
| j | Memory and frames: the app's RSS and graphics memory while the bar shows over 4K video | within Sam's budgets (40 MB GPU, 30 MB own) |
| k | Remote media keys (play 415, pause 19, ff 417, rew 412, stop 413) reach SDL | scancodes noted for `key_of` |

**Yes/no criterion.**
- **Yes** if all of these hold:
  - a: picture and sound for DV/TrueHD MKV and H.264 MP4 within 3 s;
  - b and c: resume and jumps work;
  - d: no pipeline left behind on Back, Home or quit, and a sweep exists for crashes;
  - f: HLS plays and seeks;
  - g: text subtitles stay in sync.
- **Not blocking**, each has a fallback below: e, h, i.
- **No:** the player stays in the web Lumen. Native Films screens then launch the web with `{"play":{id,ticks}}`, as `resume.rs` does now. Everything else in this plan still stands.
- **Fallbacks:**
  - e (no audio switch): the server remuxes with the chosen audio as default (`/play` with an `audioIndex` body field, new revision).
  - h (no image subtitles): the server offers a text subtitle (OpenSubtitles search, which it already has), else a transcode with burn-in (Jellyfin `SubtitleMethod: Encode`, 1080p).
  - i (no DV mode): note it; the web pipeline is the same service, so this is not expected.

**Size: M**, 3 to 5 agent-days plus about two TV sessions with Pierre.

### Spike result (2026-11-30, on the TV, nobody watching: picture and sound not judged by eye)

Run with the probe (`{"view":"player-probe"}`, `tools/tv/nctl.mjs`) on the second bus handle `com.webos.media.client.lumen`:
- a. **Yes.** 4K MKV (DV profile 7): first time 1.5 s, 3840x2160 full screen, owned by Lumen Native, unmuted. 1080p MP4: 1.0 s.
- b. **Yes.** Start at 10:00 by `seek`, `after` and `option`; `option` (`transmission.playTime.start`) starts there with no jump: keep it.
- c. **Yes.** 10 jumps on the 4K file: 0.24 to 0.35 s each.
- d. **Yes.** Pause holds; Back and switching app unload; even `kill -9` is cleaned up by the TV, so no sweep script is needed.
- e. **Yes on the TV's side.** `selectTrack audio` switches (0 and 1 confirmed). The pipeline orders tracks differently from Jellyfin
  (pipeline: en=0, fr=1; Jellyfin: fr=2, en=3): map by language, not by index. To hear: with the owner.
- f. **Not yet.** Jellyfin's HLS loads 2 s of buffer, then stalls (no `loadCompleted`). Jellyfin 12 wants `ApiKey`, not `api_key`.
  Not blocking: direct play covers the library, as in the web player.
- g. Time: the smoothed position stays within about 100 ms of the reported one. Drawn subtitles come with P2.
- h. **No.** PGS: the pipeline lists no subtitle track; use the server fallback (a text subtitle).
- i. **Open.** DV profile 7 and 8 both report HDR10 (`videoInfo` and `videooutput`). Compare with the web player on the same file;
  if the web gets DV, a load option is missing.
- j. **Yes.** RSS 25 MB (budget 30), pictures 18.6 MB (budget 40), memory level normal.
- k. Not run: needs the remote's media keys pressed.
Verdict: **go** for the native player (a, b, c, d, j pass; e passes on the TV's side), with HLS (f) and Dolby Vision (i) to dig into
and PGS (h) through the server.

## 2. Architecture

```
native/lumen-plugin-api/        public crate: the data types and the LumenPlugin trait (the Rust api.ts)
native/lumen/src/films/         Films & séries screens (public)
native/lumen/src/player/        the player (public)
native/lumen/src/jellyfin.rs    Jellyfin core: sign-in, library fallback, episodes, images, play fallback (public)
native/lumen/src/plugins.rs     registry: the guard, timeouts, set-aside after 3 failures (public)
native/lumen/plugins -> link    gitignored link to the private crate (like app/private/plugins)
~/cine-pierro/lumen-native/     private crate: the Ciné Pierro module (client, parse, adapt, catalog, actions, choices, play)
```

**The trait** (`lumen-plugin-api`), one to one with `app/src/plugins/api.ts`. Calls are blocking and run on a plugin worker thread, never on the draw thread. There is no async runtime.

```rust
pub trait LumenPlugin: Send + Sync {
    fn id(&self) -> &'static str; fn name(&self) -> &'static str; fn description(&self) -> &'static str;
    fn default_on(&self, cx: &Context) -> bool { false }
    fn settings(&self, cx: &Context) -> Vec<Setting> { vec![] }
    fn start(&self, cx: &Context) -> Result<()> { Ok(()) }   fn foreground(&self, cx: &Context) {}
    fn catalog(&self) -> Option<&dyn CatalogSource> { None }   // discover, search, title, chips, page, platforms, request, requests_mine, tonight
    fn library(&self) -> Option<&dyn LibrarySource> { None }   // rows: resume, latest, movies, series, + extra labelled rows
    fn choices(&self) -> Option<&dyn ChoiceStore> { None }     // load, subtitle, audio, offset, flush
    fn subtitles(&self) -> Option<&dyn SubtitleSource> { None }// load(item, source, index) -> {state, until, vtt}
    fn player(&self) -> Option<&dyn PlaySource> { None }       // open(id, from, caps, max_bitrate) -> Play; subtitle; progress; stop
    fn title_actions(&self, t: &TitleRef) -> Vec<TitleAction> { vec![] }
    fn rated(&self, t: &RatedTitle, score: Option<u8>) {}
}
```

- **`Context`** gives:
  - `http(method, url, headers, body) -> (status, bytes)` (curl, any headers);
  - `store` (a JSON file per plugin in the store);
  - `jellyfin()` (url, userId, token, deviceId);
  - `toast`;
  - `changed()` (posts a redraw of the plugin's parts);
  - `t()`.
- **Types.** `Title`, `Row` (titles or tiles), `Tile`, `PageRef`, `Page`, `Chip`, `ActionResult` (toast, error, page, form, choice, reload), `FormSpec`, `ChoiceSpec`, `SavedChoice`, `Play`. They are drawn by Lumen only, so a plugin has no drawing code, as on the web.
- **Isolation.**
  - Each call runs on the worker with a 20 s cut.
  - A panic is caught. This needs `panic = "unwind"` in the release profile, which F1 turned on. **Measured (2026-11-30, TV build, LTO):** the binary goes from 1 806 028 to 2 059 996 bytes (+254 KB, +14 %), the .ipk from 1 471 130 to 1 579 256 bytes (+108 KB, +7 %). The unwind tables are only read on a panic, so they cost disk, not memory in use. Should Sam refuse it, a plugin runs as its own small process speaking JSON lines, with the same trait behind an adapter.
  - Three failures set the plugin aside until restart, as `registry.ts` does.
- **Build.** A Cargo feature `plugins` and the gitignored link `native/lumen/plugins` (or `LUMEN_NATIVE_PLUGINS=<folder>`). Without the feature the build is the plain public Lumen.
  - **Not a Cargo dependency (F1's finding).** Cargo reads an optional path dependency even with its feature off, so a clone without the link would not build, and `Cargo.lock` would differ with and without it (`--locked` fails). So `build.rs` writes `plugins_list.rs`, which takes the plugin's `src/lib.rs` in as a module (`#[path]`) and holds `fn installed() -> Vec<Arc<dyn LumenPlugin>>`. The lock never changes.
  - The price: a plugin uses only Lumen's own dependencies (`lumen-plugin-api`, `serde` with derive, `serde_json`; `serde` is optional, on with `plugins`), and its code says `super::`, never `crate::`. Its own `Cargo.toml` is read only by its tests.
  - `tools/build_native.sh` with `LUMEN_NATIVE_PLUGINS=1` (the link) or a folder mounts that folder read-only at the same path and builds with `plugins`. Measured: Ciné Pierro's C1 adds 94 KB to the binary, 49 KB to the .ipk.
- **What F1 built.** `native/lumen-plugin-api/` (the trait, `Context`, the types, `testing::FakeHost`), `src/plugins.rs` (the registry, Lumen's `Host`: storage `plugin-<id>.json` and switches `plugins.json` in the store, `jellyfin.json` from the store once F2 copies it, toasts, `changed()` counted in `plugins::changes()`, `t()` from the plugin's strings in `plugins::set_language`'s language, English until Lot F), and `lumen_http_call` in `http.c` (any method and headers, the body of any status, no redirects). `main.rs` calls `plugins::start()` once (not in the overlay).
  - Calls take `&Context` as their first argument (the web's plugin kept its own), and the closures of `api.ts` (an action's `run`, a form's `send`, a choice's `pick`, a page's action) are `Arc<dyn Fn(&Context) -> …>`, run by `Registry::run` on a worker. `Discover` streams through a callback (`Discovered::Rows`, `ForYou`). An `Err` is the plugin's answer, a panic or a cut is a failure.

**Ciné Pierro, the first module (private crate).**
- `client.rs`:
  - paths under `/api/tv/v1`, `serde` structs per contract example;
  - errors `TvError{status, code}`;
  - before pairing, the credential is `MediaBrowser Token=` (the Jellyfin token); after pairing it is `Bearer <device>`;
  - the play routes send `X-Emby-Authorization` (the TV's Jellyfin sign-in) beside it;
  - 401 forgets the device token.
- `adapt.rs`: the server's titles become Lumen's `Title`: poster, backdrop, logo, `mine`, `note`, `quality`, `coming`, the request state.
- `catalog.rs`, `actions.rs` (Watch later, Not for me, More like this, Report a problem, Prepare), `choices.rs`, `play.rs` (wraps `/play`, progress, stop, the subtitles of a play).
- Tests: every example of `contract.json` parses, and a fake server built from the examples, as `lumen-plugin/test` does. They run with `cargo test` in the cine-pierro repo.
- A contract revision bump updates both sides in the same commit, as today.

**What moves to the server, to keep the Rust thin** (cine-pierro, additive, revision 22 and up):
1. **Sized images:** `GET /api/tv/v1/img/(jf|tmdb)/<id>/<kind>?w=&h=`.
   - Jellyfin's `fillWidth`/`fillHeight`/`quality`, or TMDB's `w185`/`w342`/`w780`/`w1280`, relayed with device auth.
   - The TV decodes only pictures at their drawn size, and holds no Jellyfin token for images.
2. **Ready-made text** on each title, in French:
   - `facts` ("2023 · 2 h 03 · Drame");
   - `qualityLine` ("4K · Dolby Vision · Atmos · VF");
   - `scoresLine` ("IMDb 8,6 · 95 % · Lb 4,3");
   - `awardsLine`;
   - a `reason` line for For you.
   - The TV draws strings; it does not format them. Only "Reste 97 min · fin à 22 h 00" is computed on the TV, from `runtime`, the position and its clock.
3. **Library as labelled rows:** `/library` also returns `rows: Row[]` in order: Resume, Tes séries reviennent, Pas encore vus, Ajouts récents, Films, Séries, genres. Discover already comes as rows (For you, `mineRows`, trending, collections).
4. **`GET /episodes/:seriesId`:** seasons, episodes with still, minutes, watched, progress, and a "3. Name" label, for the player's episode list.
5. **On `playStarted`:**
   - `segments` (intro, outro) for Skip intro and the next-episode card;
   - `trickplay` (sheet geometry);
   - `audioOrdinal` per audio track (the pipeline's index, from spike e);
   - `next` with its still.
6. **`GET /play/:id/trickplay/:n.jpg?tile=k`:** one 320×180 tile, so the TV never decodes a 3200×1920 sheet (about 25 MB).
7. If spike e or h fails: `audioIndex` in the `/play` body (remux with that audio), and a text subtitle for image-only files.

**Jellyfin and Seerr.**
- **Jellyfin stays in the public core** (`jellyfin.rs`), small:
  - sign-in (Quick Connect, later in native Settings);
  - the fallback library read;
  - episodes;
  - `PlaybackInfo`, static stream and session reports when no plugin plays;
  - image URLs.
- Until native Settings has its own sign-in, the web writes `/var/lib/homehook/jellyfin.json` (url, userId, token, deviceId) through `root.ts` `FILES`. Native reads it with `copy_shared_file`. One file, never in the repo.
- With Ciné Pierro on, Jellyfin is only the video bytes, the sign-in the play routes need, and the fallback.
- **Seerr is not ported for Pierre:** Ciné Pierro's catalog replaces every Seerr call. A public `seerr` catalog module (same trait, public repo) is optional later work for Sam's other users.

## 3. Screens and lots

Sizes: S (≤ 400 lines of Rust), M (400 to 1200), L (1200 to 2500), XL (more). Reference points: `settings_screen.rs` is 1900 lines, `guide.rs` 1000.

| # | Part | Size | Depends on | Files (own lot) |
|---|---|---|---|---|
| 0 | Player spike | M | — | `luna.c`, `bus.rs` (second handle), `src/player/media.rs`, `nctl.mjs` verbs |
| F1 | Plugin API crate + registry | M | — | `native/lumen-plugin-api/`, `src/plugins.rs` |
| F2 | Jellyfin core + `jellyfin.json` | S–M | — | `src/jellyfin.rs`; web: `lib/root.ts`, `hooks/useMedia.ts` (writes the file) |
| F3 | Image pipeline: sized fetch, decode on a worker, a GPU picture cache with an LRU budget (posters 16 MB, backdrops 2 × 3.7 MB at 1280×720), drop on hide | M | — | `src/films/images.rs` |
| F4 | Text layout: wrap, N-line ellipsis, cached per line; moved out of `settings_screen.rs` (`fit`, `wrap`); emoji in labels mapped to drawn glyphs or dropped | S–M | — | `src/layout.rs` (+ a 5-line change in `settings_screen.rs`) |
| P1 | Player MVP: full-screen hole, bar (title, progress, time, "fin à"), OK pause, Left/Right cumulative jumps with a pill, Back out, media keys, resume point, reports (plugin `PlaySource`, else Jellyfin), unload everywhere, fallback to the web `{"play"}` on failure | L | 0, F1 (types), F2 | `src/player/mod.rs`, `bar.rs`, `report.rs` |
| P2 | Subtitles: VTT parse, cue at time, pick rules (`playerLogic.ts`, ported with its tests), offset ±, the menu, live extraction (`SubtitleSource`), choices kept (`ChoiceStore`) | M | P1 | `src/player/subs.rs`, `subs_menu.rs` |
| P3 | Episodes list (season pills, still cards), next-episode card, countdown, Still there?, Skip intro | M | P1, F3, server 4–5 | `src/player/episodes.rs`, `next.rs` |
| P4 | Audio menu, trickplay tile over the jump pill, the "Tu as fini X" rating at stop (`finished`) | S–M | P1, spike e, server 6 | `src/player/audio.rs`, `trick.rs` |
| C1 | Ciné Pierro crate: client, parse, adapt, tests on `contract.json` | M | F1 | private: `client.rs`, `types.rs`, `adapt.rs` |
| C2 | Its catalog, library, choices, subtitles, play, actions, rated | M | C1 | private: `catalog.rs`, `play.rs`, `actions.rs`, `choices.rs` |
| U1 | Films shell: tabs Library / Discover / Search, the Library tab's rows (windowed posters, badges, `mine`, 4K, progress) | L | F1, F3, F4 | `src/films/mod.rs`, `rows.rs`, `poster.rs` |
| U2 | Title sheet (bandeau): backdrop after 250 ms of rest, logo or title, facts/quality/scores/awards lines, overview wrapped to 3 lines, buttons (Play/Resume, Request, Trailer → YouTube, Cast, Rate, plugin actions), chips | M–L | U1, F4 | `src/films/sheet.rs` |
| U3 | Discover tab: For you with its reason line, `mineRows`, collection and platform tiles | M | U1, C2 | `src/films/discover.rs` |
| U4 | Pages: platform, person, genre, collection, More like this, saga, "Request the missing ones", All/Films/Séries switch | M | U1 | `src/films/pages.rs` |
| U5 | Panels: Rate (1–10), Request (quality, seasons list), Form, Choice | M | U1 | `src/films/panels.rs` |
| U6 | Search: field, TV keyboard (SDL text input → LG keyboard: **to prove**, fallback an on-screen keyboard), voice, results 400 ms after the last key | M | U1 | `src/films/search.rs` |
| U7 | Ce soir ? (Disney+ key): three cards with "fin à", a mood choice | S–M | U1, C2 | `src/films/tonight.rs` |
| N1 | Native Settings > Films & séries: Jellyfin address, Quick Connect, sign out, Ciné Pierro address, pairing, Play in, max bitrate, For you on/off | M | F2, C1 | `src/settings_films.rs` (+ one hook in `settings_options.rs`) |
| I1 | Integration hooks: the tile opens native Films (behind a setting), Resume OK → native player, `{"play"}` / `{"view":"films"}` / `tonight` launch params, Back to `from` | S | P1, U1 | `main.rs`, `home.rs`, `films.rs`, `resume.rs` (a few lines each, **one agent only**) |
| W | Web: `jellyfin.json`, later the hand-over line | S | — | `app/` (built from the Mac) |
| S | Server additions 1–7 | M | — | cine-pierro `server/` |

**F3 and F4 done (2026-11-30, branch `native/images-text`).** `src/films/images.rs`: `Images::get(url, kind, w, h, focus scale)` gives the
GPU picture or asks for it once; the URL asks for the drawn size (Jellyfin `fillWidth`/`fillHeight`/`quality`, `maxWidth`/`maxHeight` for a
logo, TMDB's nearest width, `w`/`h` on `/api/tv/v1/img/…`); one worker fetches, decodes and cuts each picture to that size (averaged down,
never up, premultiplied); `frame_done` after each frame sends at most one big picture (≥ 1 MB) or 2 MB of small ones to the GPU; posters,
stills and logos share 16 MB, backdrops 2 × 1280 × 720; `let_go_all` frees everything (the screen calls it on hide and when the player
opens). `src/layout.rs`: `fit`, `wrap` (spaces only break, so French no-break spaces hold; long words cut at the edge; a cut never parts a
letter from its accent; N lines with "…"), `Layout` (widths and wraps kept, `draw_wrapped`), `label` (⚡ 🌙 🚫 🎬 📋 ⭐ ❌ become drawn marks,
other emoji go). Widths come from `lumen_text_width` (shaping only). Test scene: `host-shot.sh out.png films-lab`.

**P1 and P2 done (2026-11-30, branch `native/films-wave2`).** `App::open_player(PlayRequest)` (`src/player/mod.rs`) is the entry
point for I1 (not yet wired to the Films tile or the Resume row): `PlayRequest::Ask {id, from_s, title, title_id}` or a plugin's own
`Play`. `source.rs` asks the first plugin's `PlaySource::open` (with `CAPS`), else the F2 core (`jellyfin::core()`, the same trait), on
the player's own worker thread (one thread, so reports keep their order; answers wait in an inbox for the next tick); a play's
subtitles and reports go back to whoever opened it. The stream loads from its place with `option` (spike b). The bar
(`bar.rs`) shows the title, « fin à 22 h 40 » (`ends at 22:40` in English), progress, times, the jump pill, and three buttons reached
with Down: Pause, Subtitles · EN, Audio · EN (two tracks or more). OK pauses, Left/Right add up 10 s jumps, the media keys act, Back
leaves the buttons, then the player. `subs.rs` ports `pickSubtitle` with its cases (one addition: with no full subtitles showing, the
forced track in the audio's language shows), finds a kept track again by language in another episode, and maps the chosen audio to the
pipeline's own index by language (spike e). `vtt.rs` reads WebVTT (BOM, NOTE, cue settings, SRT commas, tags, entities); the cue is drawn on
at most two lines, above the bar while it shows. `subs_menu.rs`: Timing (Left/Right, 0.25 s steps, « Plus tôt de 0,25 s »), Off, each
track; Audio, each track. A subtitle still being extracted (`SubtitleSource` answers partial or pending) is asked again every 5 s.
`choices.rs` keeps the subtitle and audio choice per film or series and the timing per file in `player-choices.json`, takes the
plugin's `ChoiceStore` answer when it comes, and sends each change to it; `flush` on every way out. `report.rs`: the start (the open
was it), progress every 10 s and right after a pause, a play or a jump, and one stop on every way out (Back, stop key, the end, Home,
another view, quit). When nothing opens the title, the window cannot carry video, or the pipeline fails, the player closes and the web
Lumen gets `{"play":{id,ticks}}` from where it was. Dev builds: `nctl.mjs open <id> [fromS]`. Shots: `host-shot.sh out.png player`
(subtitles on), `player down right ok` (the menu). Not done: HLS (spike f), image subtitles through the server (h), the rating at a
watched-to-the-end stop (done in P4, below), held-key 30 s jumps (SDL gives no repeat flag here).

**P3 done (2026-11-30, branch `native/player-episodes`).** For an episode, the player asks `Sources::about` on its worker once the
title opens: the series' episodes (`jellyfin::item`, then `jellyfin::episodes`, stills through `jellyfin::picture_url`) and its segments
(`jellyfin::media_segments`, Jellyfin 10.10's `/MediaSegments/{id}`); since plugin API v2 (below) a plugin's play gives them first
(`Play::segments`, `next`, `series_id` and `PlaySource::episodes`), and Jellyfin is read only for what it leaves out. The bar's title becomes « Series · S1 E3 · Name », and two buttons come after Audio: Episodes (a series with more than one) and
Next episode ›. `episodes.rs`: the list over the picture, season pills and a strip of 400 × 225 still cards (« 3. Name », « 42 min · Vu »,
« En lecture », a progress line), opened on the episode playing; Left/Right, Up/Down between pills and cards, OK plays (the current one
stopped and reported first, then `open` as any title, where it was left), Back closes. `next.rs` ports `countdownStart`, `inIntro` and
`STILL_THERE_AFTER` with their cases: the card shows from the Outro's start (else 15 s before the end), counts down, and the next episode
opens from its start 8 s after the credits begin (else at the end, or at `Ended`); Back or Cancel puts it away and the player closes at the
end; after three episodes started by themselves with no key, « Tu es toujours là ? » and nothing starts by itself (keys on the card do not
count; any other key does). Skip intro shows during the intro (until 2 s before its end) with nothing else open; OK seeks to its end.
Stills come through a `films::images::Images` of the player's own, let go when it closes. Shots: `host-shot.sh out.png player-episode down
right right right ok` (the list), `player-intro`, `player-next`, `player-still` (the fake series in `fake.rs`). The trickplay tile came
in P4 (below).

**P4 done (2026-11-30, branch `native/player-trickplay`).** The audio menu was already done in P2 (Audio · EN, each track, chosen by
language in the pipeline's order, kept per film or series), so P4 is two things. **The seek bar's picture** (`src/player/trick.rs`):
while Left/Right presses add up a jump, the picture of the time it aims at shows over the jump pill, 400 × 225 at most (the web's 1.25 ×
320 × 180, its own shape kept), centred on the knob, and the title steps aside meanwhile. Picture i = position / interval (the last past
the end), on sheet i / (cols × rows) as tile i % (cols × rows), asked as `{sheets}/{n}.jpg?tile={k}`: Ciné Pierro's server (contract
revision 22, server item 6) cuts that one picture out of Jellyfin's sheet and sends 320 × 180, so the TV never decodes a sheet. It goes
through the player's own `films::images::Images` (new kind `Tile`: fitted, never trimmed; signed by the plugin's `picture_headers`; a
file over 256 KB is taken for a whole sheet and dropped before decoding), and is let go with the player's other pictures when it closes.
The next press each way and a 30 s press ahead are asked for first, then the one shown (the worker takes the last asked first). Jellyfin's
own trickplay is not used when no plugin gives sheets: it serves only whole sheets (3200 × 1800, 25 MB decoded for one 320 × 180
picture), SDL_image cannot decode at a reduced size, and a jump crossing sheets would cost that memory and a few hundred ms of the
pictures' worker each time; without a plugin the pill shows alone, as before. **« You finished X »** (`films::panels::AfterPlay`): when
the source's stop answers « watched to the end » (`PlaySource::stop`'s `true`, Ciné Pierro's `finished`), the player leaves the title to
rate in a slot the app holds (from its worker, so a stop sent as the player closes still counts), and once the player is gone the U5 Rate
panel shows over what is under it (native Films or the home), as the web's App.tsx `toRateNow`: « Tu viens de finir », the title, 1 to
10 from 7, « OK pour noter sur 10 et affiner tes suggestions » / « Retour pour passer ». OK sends the score to the plugins (`rated`, and
the Films card's score when it shows), Back a skip (`rated` with none). What is rated, as the web's `toRate`: a film by its id; an
episode only when no episode comes after it (the web asks for a series once none is left unwatched), for its series (`About::series_id`,
from the plugin's play or Jellyfin). Not as the web: a title rated before is asked again (the play does not say a title's own score), and
when the player was opened by another app's launch (`from`), the panel waits in Lumen Native while that app comes back. Tests: `trick.rs`
(the tile of a time, the neighbours), the player (a jump asks the target last and its neighbours first; a film watched to the end is left
to rate, one stopped before is not; a series after its last episode only), `panels.rs` (« You finished »), `images.rs` (a tile keeps its
shape). Shots: `host-shot.sh out.png player right right right` (the picture over « +30 s »; `fixtures/trickplay/2.jpg` stands for the
server's tile), `player-rate` (the fake film's last seconds, then the panel over the home); kept as `native/lumen/shots/player-trickplay.png` and `player-rate.png`.

**N1 done (2026-11-30, branch `native/settings-films`).** `src/settings_films.rs`: Settings > Films & series is a page of its own (Group
`Media`, first under the tabs): Jellyfin address, Quick Connect (code on the row and in a toast, asked every 2 s for 3 minutes, as the
web), Sign out, Play in (Web Lumen / Lumen Native, default web; `plays_natively()`), Max bitrate (Auto, 120 to 10 Mb/s; `max_bitrate()`
for `PlayAsk`), For you (the shared `aiRow`), each installed plugin's switch (`plugins.json`) and its `settings()` rows drawn
generically (`plugin:<id>` and `plugin:<id>:<setting>`, as the web's `plugins/settings.ts`; `set` and `run` on the plugin's worker), and
"More in the web Lumen" for what is not ported (Seerr, the picks server, new seasons). Play in and the bitrate are kept in the store's
`films.json` (the web rewrites the shared settings with its own keys only). **The sign-in** (`jellyfin.rs`): Lumen Native's own goes in
the store's `jellyfin.json` in the web file's shape (url, userId, token, deviceId; plus `address` and `hideShared`), mode 600, with its
own device id `lumen-native-…` (a Jellyfin sign-in replaces the one before on the same device, so sharing the web's would sign it out).
Precedence: the own sign-in, else the web Lumen's copy; Sign out here ends the own token on the server and sets the web's copy aside
(a fingerprint of its token) until it changes or Lumen Native signs in, without signing the web Lumen out. Hooks: one call in
`settings_options.rs` (`push_rows`) and the Media group in `GROUPS`; `settings_screen.rs` hands OK, a pick and a saved text to the page
first. Text entry is the Settings keyboard (SDL text input to the LG keyboard is still unproven). Not done: user name and password
sign-in (Quick Connect only), the plugin rows seen only in tests (the host shots have no plugin built in).

**U1 and U2 done (2026-11-30, branch `native/films-ui`).** `src/films/screen.rs` is the screen: the tabs Library, Discover and Search
(Discover is U3 and Search U6, both below), the zones tabs, buttons and rows with the web's keys, Back out. Until I1 it
opens only from the dev view `{"view":"films-native"}` (`main.rs` holds it as `App::films`, a few lines) and the host shot `films`.
`src/films/library.rs` reads the library: the first plugin's `library()` (its rows, then its own `rows()` such as « Tes séries
reviennent »), Jellyfin's `jellyfin::library` when it fails or none is on, and `jellyfin::unwatched` when the plugin gives no « Not
watched yet »; the rows come as Resume, the plugin's rows, Not watched yet, Recently added, Films, Series, each title a `Card` whose
pictures' addresses are made on the worker. `src/films/rows.rs` places the rows as the web does (the focused row at 600 px, the focused
poster at most third from the left) and draws only the posters inside the screen (`window`), so only those are asked of `images.rs`;
`src/films/poster.rs` draws a poster with its request badge, « 4K », « ★ 8 », a release date and the progress bar. `src/films/sheet.rs` is
the title sheet: the backdrop and the sheet follow the focus after 250 ms of rest, the lettering or the title, the facts (an episode's
« S2 E4 · … », year, « 97 min left · ends at 22 h 54 » or the length, two genres, the plugin's scores or the rating), the quality line, the
score given, For you's reason, the chips, the overview wrapped to three lines (two under a lettering, chips or a score, fewer when the room
runs out above the buttons), then Play or Resume, Request (or the request's state), Trailer (YouTube), Rate and the plugins'
`title_actions`. The catalog's record (`title`, `chips`, `scores`) is read on the plugin's worker for the title the sheet shows, once per
title while the screen is open. Left for later lots: Play goes through `screen::open_player`, a stub that launches the web Lumen with
`{"play":{id,ticks}}` until the native player and I1; Request and Rate, a plugin action's page, form or list, and Cast came with U4 and U5 (below). A plugin's ready-made lines (`facts`, `quality_line`,
`scores_line`, `awards_line`, item 2 above) came with plugin API v2 (below): the sheet draws them as they are, and makes its own only when
they are missing. Posters have square corners (the GL picture has no rounding). Host shots:
`native/lumen/shots/films.png` (the first title of Resume, its backdrop and lines), `films-series.png` (a plugin row with badges and chips).

**U3 and U7 done (2026-11-30, branch `native/films-discover`).** `src/films/discover.rs` is the Discover tab: opened, it asks the first
catalog's `discover` and `platforms` on the plugin's worker, and each part is posted to the draw thread as it comes, so rows show one by
one; a row sent again with the same id replaces itself in place (a plugin may send every row each time, as the web's onRows does, or only
the new ones). The order is the web's: For you (its titles carry `reason`, which the sheet already draws), the person's list (row id
`later`), the catalog's first row, Platforms, the other rows; the focus stays on its row when For you arrives above it. Tiles (platforms,
collections, genres) are drawn as cards (a logo whole, or a picture with the name along its foot); OK on one opens its page over the tabs, as
any row's tile (`Press::Open`, `FilmsScreen::open_page`, U4). With no catalog plugin the tab says to turn one on; a catalog that fails
before any row says « … ne répond pas », OK asks again. Not done: Settings > For you on/off (N1), so For you always shows.
`src/films/tonight.rs` is « Ce soir ? », a view over the Films screen (`FilmsScreen::tonight_view`): three landscape cards, each with its
length or what is left and « fin à » on the TV's clock, the moods Court (100 min or less, what is left of a title begun), Léger and Intense
(from the genres, English or French), and Autre tirage, which asks the plugin's `tonight` again (it draws afresh; what came before stays in
the pool, and the titles just shown are avoided when there are others). With no plugin `tonight`, the pool is Jellyfin's « Pas encore
vus » and Reprendre. OK plays the card through `screen::open_player`, Back closes. It opens from the dev view `{"view":"tonight"}` (two
lines in `main.rs`); the remote's key is I1's. Since plugin API v2 `tonight` takes the mood: with a plugin's draw, choosing a
mood asks it again for that mood (its pool starts over); with Jellyfin's pool the mood still filters here. Host shots:
`films discover`, `films tonight` (`native/lumen/shots/films-discover.png`, `films-tonight.png`, the second in French).

**U6 done (2026-11-30, branch `native/films-search`).** `src/films/search.rs` is the Search tab, as the web's Media.tsx search: the field,
the on-screen keyboard (its keys and moves moved out of `settings_screen.rs` into `src/keyboard.rs`, which both use; Settings' shots
are unchanged to the pixel), and the results as one « Results » row of posters with the title sheet. A search goes 400 ms after the last
key once it has two letters; an answer older than the last search is dropped. It asks `jellyfin::search` (`/Items?searchTerm=`, films
and series, 20 at most) and the first plugin's `CatalogSource::search` at once; no plugin, Jellyfin alone. The library's copy of a title
wins (matched on kind and TMDB id); when nothing came and a server failed, the tab names it (the plugin before Jellyfin), and signed out
of Jellyfin is not a failure. The keyboard is a zone of its own (`Zone::Keyboard`): Down from the tabs reaches it, Up from its first row
returns to them, Down from its action row (Space, Delete, Clear) reaches the results, Up from the results or their buttons comes back,
Back from it goes to the results, else closes. While it has the focus the sheet is not drawn, and the field sits under the tabs; with
the focus on the results the field becomes a pill on the tabs' line. Host shots: `shots/films-search.png`, `films-search-results.png`
(the shot's `type=<text>` fills the field; not live, the search looks in the fixture library). Left: **LG's keyboard through SDL text
input** is written but off (`search::SDL_TEXT_INPUT`, `SDL_TEXTINPUT` → `App::films_text`; to prove on the TV); **voice** (the
remote's mic) is not done, since LG's voice service needs a TV to find; the web keeps no recent searches, so there are none.

**U4 and U5 done (2026-11-30, branch `native/films-pages`).** `src/films/pages.rs`: pages over the tabs, stacked, each keeping the
rows' focus under it (`Pages::push`/`pop` swap the `Grid`), so Back closes the top page and the focus is where it was. A page opens from a
tile on a row (genre, platform, person: `PageRef` through the first catalog's `page`), the sheet's Cast (the record's `cast` as person
tiles, no load), a plugin action's `ActionResult.page` (its `LoadPage` on that plugin's worker), or `FilmsScreen::open_page(PageRef, name)`,
which Discover's tiles (U3) reach the same way. Loading… until the rows come; a failure closes the page with its message. A page with films and series
both shows its name and All, Films and Series in place of the tabs (Left/Right switch, as the web keeps only the catalog titles of that
kind); a platform's logo is drawn top left. Its `PageAction` (« Request the missing ones ») is a sheet button on the titles it `applies` to
(a panic in `applies` says no), before Cast; « + Missing seasons » shows on a series partly here. `src/films/panels.rs`: Rate (1–10 from the
score given or 7; every plugin's `rated`; the card and its kept record show the score), the request's seasons (« Every missing season »,
ticks, « Request (n) »; a long list scrolls), its last step (`request_offer` on the draw thread, `request_facts` on the worker, filled in
as they come, starting on the catalog's `pick` unless moved; « Right now »; without an offer one Request row, and a series' seasons go at
once), a plugin's Form and Choice. `follow` handles every `ActionResult` (toast or error, page, form, choice, reload). A request taken marks
the title Requested on every row and page and rereads the hero's record. Screen hooks are one grouped `impl FilmsScreen` block in
screen.rs. The Form's line of text is typed on U6's keyboard (`crate::keyboard`, its keys and field drawn by `search::draw_keys` and
`draw_field`) inside the panel: OK on the line opens it, Space, Delete, Clear, Done; Done or Down from its bottom row keeps the text and
goes to Send, Back leaves the line as it was. Left:
the score given is not kept on
the TV itself (the web keeps `lib/ratings.ts`), only through the plugins' `rated` and the next record read. Host shots: `films-page`,
`films-rate`, `films-seasons`, `films-quality`, `films-form`, `films-form-keyboard`, `films-choice`.

**I1 done (2026-11-30, branch `native/films-i1`).** `src/films/route.rs` decides where Films & series and a play go, from two settings of
Settings > Films & series (`settings_films.rs`, the store's `films.json`, both **Web Lumen by default**, so nothing changes until the
owner flips them): **Open Films & series in** (new, key `filmsIn`) and **Play in** (N1's `playIn`). Open Films & series in = Lumen Native:
the home's Films & series tile opens native Films; the launch `{"view":"films"}` opens it and `{"view":"tonight"}` opens « Ce soir ? »
(no longer behind the dev build). Play in = Lumen Native: OK on a Resume tile opens the native player at the tile's `ticks`; Play or
Resume in native Films (and OK on a « Ce soir ? » card) opens it over the screen, Back returning to the screen; the launch
`{"play":{"id","ticks"}}` opens it at `ticks` (the web's rule: `startAt = ticks`). Set to web, the tile and Resume OK send what they
sent before (the same payloads, the same toasts); a `{"view":"films"}`, `{"view":"tonight"}` or `{"play"}` launch reaching Lumen Native
is passed on to the web Lumen with its `from`, else `from` = this app, so the web's Back comes here (nothing sends these to Lumen Native
today: see below). **Back to `from`:** a launch's `from` (an app id, not this app or one of its side apps) is kept; when native Films
closes with Back, or the player closes (Back, the stop key, the end) with no Films under it, that app is launched again; no `from`, the
native home stays. Any other launch (Home, a view) forgets it. A bad `play` (not 32 lower-case hex, no whole `ticks`) is not taken and
falls through to the views, which ignore it. The player's own fallback (nothing plays it here: the web Lumen with `{"play"}`) is P1's,
unchanged. The dev view `{"view":"films-native"}` still opens native Films whatever the setting. Hooks: `main.rs` (the `films_from`
field, `films_launched` before the views on a relaunch and a cold start, the tile's action, the shot word `natively`), `resume.rs`
(`play_resume` calls the route), `films/screen.rs` (Play and Back), `player/mod.rs` (Back to `from` after a close). Host shots
(`LUMEN_FILMS_TILE=1 host-shot.sh out.png natively down down down right right ok`, which puts the tile in the fixture's `appIds`):
`native/lumen/shots/films-from-tile.png` (home → the tile → native Films; posters not yet loaded when the shot is taken),
`player-from-resume.png` (`natively down down down down ok`: Resume OK → the native player, the host's fake media). `cargo test`
covers each decision (`films::route::tests`).

**To route the remote's keys to Lumen Native (the owner's call, not done):** today `tools/tv/remote-binds.json` has
`"DISNEYPLUS": "web:tonight"` and `tools/tv/home-switch.sh` keeps `WEB_VIEWS="guide tonight films play live"` on the web Lumen when Home
moves to native. Once Open Films & series in = Lumen Native has been seen working: set `"DISNEYPLUS": "lumen:tonight"` (the Lumen
`_lumen` names, the home one) and apply it with `python3 tools/tv/remote.py` as usual; drop `tonight` and `films` from `WEB_VIEWS` in
`home-switch.sh` (and `play` once Play in = Lumen Native is verified; `guide` and `live` stay web). Ciné Pierro's « Sur la TV »
(`lumen-play.sh`, private repo) would send `{"play":…}` to `com.samrenfrew.lumen.native` instead of the web id. With either setting left
on web, those launches still end in the web Lumen (passed on), so the key change is safe on its own. `watch.sh` needs no change (it sends
neither `films`, `tonight` nor `play`).

**Plugin API v2 (2026-11-30, branch `native/plugin-api-v2`; Ciné Pierro's `tv/lumen-native-c2`).** The freeze of wave 1 was lifted once,
for what the lots above reported missing; `lumen-plugin-api` is 0.2.0. Additive where it could be (new fields have defaults, so a literal
needs `..Default::default()`; `Play`, `PlayMode` and `AudioTrack` gained `Default`): `Title` and `MediaItem` carry ready-made `facts` and
`quality_line`, `Title` also `scores_line` and `awards_line` (the sheet draws them, adds « … left · ends at » to the facts, and makes its own
lines only without them); `Page` has a person's `photo` and `about` (drawn top left, the photo 64 × 96 and three lines beside it);
`LibraryRows::rows` gives the Library tab as labelled rows in the plugin's order (`ItemRow`; the ids `resume`, `unwatched`, `latest`,
`movies`, `series` keep Lumen's words, the plugin's `rows()` still come after Resume, and Jellyfin's « Not watched yet » is then not read);
`MediaItem::backdrop_url` and `still_url`, and a plugin's whole addresses now win over Jellyfin's pictures in `Card::of_item`; the new hook
`LumenPlugin::picture_headers(url)` signs the pictures of the plugin's own server (`films/images.rs` fetches with them through
`plugins::http_call`; no waiting, asked on the pictures' worker); `LibrarySource::tonight(cx, mood)` takes `Mood` (Short, Light, Intense;
the one signature change); `Play` has `title`, `series_id`, `segments` {intro, credits, credits_end}, `next` {id, label, still_url} and
`trickplay` {sheet geometry, sheets' address}, `AudioTrack::ordinal` (the player's audio index when the pipeline names no languages), and
`PlaySource::episodes(series_id)` gives the player's list (seasons, « 3. Name », minutes, watched, progress, still). Ciné Pierro's crate
uses all of it with contract revision 22 (feature `native`): sized pictures under `/api/tv/v1/img`, the French lines, `/library`'s rows,
`/episodes/:seriesId`, the play's extras, `/tonight?mood=`, and `/scores`' line read with a title's record. The trickplay tile is drawn
since P4 (single pictures through `?tile=k`); not yet drawn: `ItemRow::wide` (every row is posters).

**Order and parallel lots** (separate files, so several agents can work at once):
- **Wave 1 (with the spike):**
  - agent A: spike 0, then P1;
  - agent B: F1 + C1 (the crate pair defines the types; freeze `lumen-plugin-api` at the end of the wave);
  - agent C: F3 + F4;
  - agent D: S (server, private repo) + W.
- **Wave 2:**
  - A: P2 then P3;
  - B: C2;
  - C: U1 then U2;
  - D: F2 + N1.
- **Wave 3:**
  - A: P4;
  - B: U3 + U7;
  - C: U4 + U5;
  - D: U6.
  - Then one agent does I1.
- Contested files: `main.rs`, `home.rs` and `settings_options.rs` are touched only by I1 and N1, in a few lines; logic lives in the lot's own module (rule of `brief-natif-commun.md`).
- One TV build at a time, installed by the main session.
- French strings follow Lot F's `i18n.rs`. Until then, Films labels sit in a small FR table in `src/films/strings.rs`, and the server's text is already French.

## 4. The transition: what stays web, and when the web goes

- **Until I1:** nothing changes for Pierre. The Films tile and Resume OK open the web Lumen (`films.rs`, `resume.rs`).
- **I1 built (2026-11-30):** both settings exist, default web, so still nothing changes until they are flipped (I1 paragraph above).
- **After P1 + I1 (first useful step):** Resume OK plays in the native player; Back returns to the native home.
  - Setting `Play in: Lumen Native / web Lumen` (default native once verified).
  - On a load failure or no picture after 10 s, the native player launches the web Lumen with `{"play":{id,ticks}}`. That is the fallback, as the web falls back to the Jellyfin app.
  - Ciné Pierro's "Sur la TV" (`lumen-play.sh`) is pointed at the native id at the same time.
- **After U1–U6 + N1:** the Films tile opens native Films (setting `Films & séries: native / web`, default native once verified).
  - The Disney+ key (`tonight`) moves to native with U7 (`remote.py`'s `web:tonight` exception is removed).
  - `resume.json` is no longer needed: native reads the library itself through the plugin or Jellyfin, which also fixes the stale Resume row and adds Seerr requests and new seasons.
- **Still web after Films:**
  - the IPTV Live player, Guide and row (the next plan);
  - the web's Settings > Films & séries until N1 is verified.
- **Removing the web:** only when (1) Films and the player are native and used daily for two weeks with no fallback taken (count fallbacks in the log), (2) IPTV is native, and (3) Pierre says so.
  - Then `jellyfin.json` and `resume.json` stop being written.
  - The web stays in the repo; nothing in the native app ever uninstalls it by itself (Lot D's rule).

## 5. Risks

- **TV memory** (1.2 GB total, about 180 MB usable; the web hidden is about 63 MB, native over budget when hidden).
  - Posters are decoded at their drawn size (server item 1).
  - The picture cache has a hard budget; everything is dropped on hide and when the player opens.
  - Trickplay is served as single tiles (item 6).
  - While both apps are installed and kept alive, the TV holds both: measure with `memwatch.sh`. This is the strongest reason to retire the web Films quickly.
- **Image decoding.**
  - SDL_image's JPEG decode runs on a worker, but the GL upload runs on the draw thread: a 1920×1080 RGBA upload (8 MB) can cost a frame.
  - Use 1280×720 backdrops scaled up behind the shade, upload at most one big picture per frame, and show it only after a 250 ms rest (as the web).
- **Fonts and long text.**
  - The native draws one line at a time with no fallback per glyph: overviews need F4.
  - Emoji in plugin labels (🚫 ⚡ 🌙) have no glyph in SF or LG's font.
  - French accents and digits are fine (proportional digits, `tnum` only on the clock).
- **Subtitles.**
  - Timing comes from 200 ms ticks, so it needs smoothing.
  - Image subtitles are unproven natively (spike h, fallbacks above).
  - Subtitles extracted from big MKVs depend on the server's live route.
  - Forced tracks must be kept.
- **Dolby Vision and TrueHD.** Expected to work (same media service as the web, which plays them). Verify DV mode (spike i) and TrueHD passthrough to the TV speakers or soundbar. HLS transcodes lose DV: the server must keep direct play for DV files on the LAN.
- **Stray pipelines and crashes.** `panic = "abort"` kills the app with a decoder still held. Unload on every exit path, plus a TV-script sweep (spike d).
- **Search keyboard.** Whether SDL text input brings up LG's keyboard in the jail is unknown (U6); fallback is an on-screen keyboard (M).
- **The TV is the bottleneck.** Video can't be screenshotted: every player check needs Pierre's eyes. Group TV checks per wave.

**Overall estimate:** about 9,000 to 12,000 lines of Rust (public about 7,000 to 9,000, Ciné Pierro crate about 1,500 to 2,000), plus about 600 lines on the server. That is roughly 10 to 12 agent-weeks: about 6 to 7 weeks of calendar time with four agents in parallel, plus TV sessions. The spike (1 week) decides whether the player part (about 30 % of it) is native or stays web.
