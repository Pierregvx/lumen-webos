# Lumen roadmap

Target TV: LG 43UT91006LA, webOS 25 (Chromium 120), rooted, Homebrew Channel installed, Home button remapped with LG Input Hook.
Apps in daily use: PlxNative (Plex), youtube-webos, BBC iPlayer, Channel 4, Channel 5.

This is a personal fork. Nothing goes back to partridgeworks/webos-launcher. Features are tried against this TV first and kept only if they work here.

Code that needs a TV answer is written defensively (it does nothing harmful if the answer is no) and goes in **Verify on the TV** until
Sam has seen it work. The agent installs each change on the TV over SSH (`npm run deploy:home`), so "verify" means: Sam tries it on the TV
and reports back. Once Sam has seen it work, delete the item; git history keeps it.

The list was cleared on 2026-10-26. Older items that were never ticked are in git history (`git show 19db1f3:PLAN.md`); treat them as
seen unless something looks wrong.

---

## Where things stand (2026-11-08)

- **2026-11-30: upstream's `main` (Lumen Native 3.1.0, web Lumen frozen at 2.2.1) is merged in** (branch `integration/sam-main`), so the
  fork's history meets upstream's again. Upstream's Rust was the copy this fork imported on 2026-11-29, so `native/` keeps this fork's
  version. Taken from upstream on the web side: the gear button through `watch.sh` and `gear.sh`, Control Center's All settings and its
  `layout` (Lumen Quick Settings), the side apps in `watch.sh` (Lumen Overlay, the native screensaver over an app), steadier channel
  reads, reads on return after 1.5 s; Print look is gone, as upstream. Kept as this fork has them: `home-setup.sh` (no `retire-web`, no
  `saver-mount`: the web Lumen is never uninstalled), `deploy_native.sh` (uninstalls nothing), `build_native.sh` (plugins, packed with
  `pack_ipk.py`), the web Lumen first in `ME`, and no Side apps page in the web Settings (upstream's would install its native builds over
  this fork's). Upstream's own Verify items stay in its repository; the ones that now apply here are under Verify (merge of upstream).

- Lumen 2.2.0 is the latest release, numbered for Lumen Guide (2.1.6 had it first). 2.1.5 brought branch `live-tv-preview` to `main`: the Guide's rail and placeholder shapes, the
  live preview (dev builds), the brightness per input, the Home stand-in fix, the Stadia script fixes, and Lumen Guide, the overlay
  over Live TV (`docs/plans/guide-overlay.md`). From 2.2.0 the release workflow builds Lumen Guide too and lists it
  in the Homebrew Channel beside Lumen. `watch.sh` does nothing for it when it is not installed.
- Credits for the forks and projects this work drew on are in `README.md` (Credits) and `THIRD_PARTY_NOTICES.md`.
- Pick up next: the Verify items below, then Lumen Guide's own (verify) list in `docs/plans/guide-overlay.md` (Status).
- 2026-11-13, branch `live-tv-preview`: Lumen Screensaver is being moved into LG's screensaver's place (`docs/plans/side-apps.md`
  section 4), all four steps built, on the TV as a dev build. The trials over Plex and the plan are in that file.
- 2026-11-11, branch `live-tv-preview`: a third side app, Lumen Screensaver (the photos over the app you are in, so it resumes where you
  left it), Settings > Side apps (turn each side app on or off, and update them), and a version of its own for each side app, set by the
  release from whether its built files changed. Quick Settings and the screensaver join the release. Plan and status:
  `docs/plans/side-apps.md`.

---

## Plugins, and Ciné Pierro par tv/v1 (2026-11-11, branch `claude/tv-v1-parite-6eb48b`)

Lumen has a generic plugin system (`docs/plans/plugins.md`): plugins compiled in from a folder outside the repository
(`LUMEN_PLUGINS_DIR`, or `app/private/plugins/`), each turned on in Settings > Plugins, every call into one guarded. Without a plugin Lumen
is the plain launcher. It is written to be proposed upstream as it is.

**Ciné Pierro is a plugin, kept out of this public repository**: its draft is in `~/cine-pierro-wt/lumen-plugin-draft/` on the Mac (not a
git checkout; to become `lumen-plugin/` in the private `cine-pierro` repository). It talks to the cine-pierro server through its
versioned contract `/api/tv/v1` (revision 4 on cine-pierro's branch `tv-play`, with pairing), so Films & series has what the web page has. Build:
`LUMEN_PLUGINS_DIR=~/cine-pierro/lumen-plugin npm run deploy:home` (or that line in `.env`). Its README says what is wired, what waits for
the server (Jellyfin's address in `/me`, `mine` on every list) and its tests (`npm test` there: the contract check and 20 tests).

What it brings, through Lumen's hooks: Discover from the server in the page's order (For you, Watch later, Trending, Platforms, Popular
films, Film genres, Popular series, Series genres, the categories, Coming soon at the bottom), Watch later, More like this (the saga with
Request the missing ones, Recommended, In the same spirit), each season's state as chips, the score already given on posters and the
title, Report a problem on a title that is here, ⚡ Prepare now or 🌙 tonight (main account), requests through the server, and the
subtitle choice and timing shared with the page's player (Lumen keeps its own copy as the fallback). Tried in the preview against a fake
server made from the contract's examples, built in from the draft folder; not on the TV.

---

## Verify on the TV (built, not yet seen working)

- [ ] Merge of upstream (2026-11-30, branch `integration/sam-main`) **(verify)**: the gear button opens Control Center in Lumen and Lumen
      Quick Settings elsewhere when it is installed (`gear.sh`); Control Center's All settings opens LG's Settings; with Lumen Overlay or
      the native screensaver installed, the screensaver comes up over the app and a key leaves the app where it was; the GUIDE key outside
      Live TV still opens the web Lumen's Guide (`guide_lumen` in `watch.sh`); Home still opens the Lumen in `home-mount`.

- [ ] Lumen Native in French (2026-11-30, branch `native/french`) **(verify)**: every label, description, choice, toast, the date
      ("mardi 24 novembre") and the weather are in French when the TV's menu language is French, or when the shared `language`
      setting is `fr`; English otherwise, as in the web Lumen (`auto` follows the TV). The TV's language is read with
      `getPreferences {"keys":["localeInfo"]}` (`localeInfo.locales.UI`), kept in the store (`tv-locale.txt`) so the next start opens in
      it. Seen on the NAS only (`cargo test`, host shots with `LUMEN_LANG=fr-FR`); the LG font on the TV has every accent. Check on the
      TV: Home, Control Center, Settings and the Guide read in French at the first start; log line `language: fr`; long labels fit.
      The texts are in `native/lumen/src/i18n.rs`, made by `tools/gen_native_i18n.py` from the web's table.
- [ ] Lumen Native: Films & series pictures and long text (2026-11-30, branch `native/images-text`, plan F3 + F4) **(verify)**:
      nothing shows it yet on the TV (the Films screens, U1, use it); what to check there is that the build starts and Settings looks as
      before (its text is now measured by shaping only, `lumen_text_width` in `text.c`, with no drawing). On the NAS: `cargo test`, the
      `films-lab` host shot (`native/lumen/shots/films-lab.png`) and the Settings shots, unchanged to the pixel. The scene holds 8 posters
      (2.3 MB), one backdrop (3.6 MB) and its text (0.9 MB) on the GPU. Still to see on the TV: the GPU upload of a 1280 × 720 backdrop
      costs no visible frame, and the Jellyfin and TMDB size parameters give the sizes asked.
- [ ] Lumen Native: native Films & series, the Library tab and the title sheet (2026-11-30, branch `native/films-ui`, lots U1 + U2)
      **(verify)**: only behind the dev view `{"view":"films-native"}` (the home tile still opens the web Lumen until lot I1). Check on
      the TV: the Library tab reads Ciné Pierro's library when the plugin is on (log `films: library from plugin`), else Jellyfin's with
      the web Lumen's sign-in (`from jellyfin`); rows in the order Reprendre, Tes séries reviennent, Pas encore vus, Ajoutés récemment,
      Films, Séries; Left/Right/Up/Down move with no visible lag; the sheet and its backdrop follow the focus 250 ms after it rests
      (a 1280 × 720 upload per rest, no dropped frame); OK on a poster reaches its buttons, OK again opens the web Lumen playing it (the
      native player comes with I1); Trailer opens YouTube on the trailer; a plugin's button answers with its toast; Back closes the
      screen and the log says `films: closed, its pictures let go`. On the NAS: `cargo test`, host shots `host-shot.sh out.png films
      [keys…]` (`native/lumen/shots/films.png`, `films-series.png`).
- [ ] Lumen Native: native Films' Discover tab and « Ce soir ? » (2026-11-30, branch `native/films-discover`, lots U3 + U7) **(verify)**:
      behind the dev views `{"view":"films-native"}` (tab Découvrir) and `{"view":"tonight"}` (the Disney+ key still opens the web
      Lumen until lot I1). Check on the TV: with Ciné Pierro on, Découvrir shows its rows as they come, in the order Pour toi (each
      title's reason line under its facts), À voir plus tard, the first row, Plateformes, the other rows; For you arriving keeps the
      focus on its row; OK on a platform or collection tile opens its page (Loading…, then its rows; Back returns to the tile); without the plugin the tab says to turn
      one on. « Ce soir ? » draws three titles from the plugin's `tonight` (else Jellyfin's Pas encore vus and Reprendre), each with
      « fin à » on the TV's clock; Court, Léger, Intense keep the titles that fit; Autre tirage asks the plugin again; OK plays the
      card (the web Lumen until the native player); Back closes. Host shots: `host-shot.sh out.png films discover [keys…]`,
      `films tonight [keys…]` (`native/lumen/shots/films-discover.png`, `films-tonight.png`).
- [ ] Lumen Native: native Films' Search tab (2026-11-30, branch `native/films-search`, lot U6) **(verify)**: behind the same dev view.
      Check on the TV: Down from the tabs reaches the on-screen keyboard (the one native Settings uses); two letters or more send a
      search 400 ms after the last key, to Jellyfin (`/Items?searchTerm=`) and Ciné Pierro's catalog at once; the library's copy of a
      title comes first and alone; « Recherche… » while it waits, « Ciné Pierro ne répond pas » when nothing came and a server failed;
      Down from the keyboard's bottom row reaches the results and the sheet, Up comes back; Back from the keyboard goes to the
      results, else closes. **LG's own keyboard through SDL text input is unproven**: it is behind `search::SDL_TEXT_INPUT` (off); to
      try it, set it to `true` on a dev build, open the keyboard and see whether LG's keyboard appears and its letters reach the field
      (log `films: SDL text input on`; the `SDL_TextInputEvent` layout on webOS's SDL is a guess too). Voice is not done. On the NAS:
      `cargo test`, host shots `films-search.png`, `films-search-results.png` (`host-shot.sh out.png films … type=dune …`).
- [ ] Lumen Native: native Films' pages and panels (2026-11-30, branch `native/films-pages`, lots U4 + U5) **(verify)**: behind the
      dev view `{"view":"films-native"}`, with Ciné Pierro on. Check on the TV: Cast on a title opens its people, OK on one opens their
      page (Loading…, then their rows); a page with films and series offers All, Films and Series (Up to it, Left/Right); a genre or
      platform tile opens its page; Back closes each page and the focus is back where it was; a plugin action answering with a page,
      a form (Report a problem) or a list (⚡ Prepare) opens it, and its answer toasts; « Request the missing ones » on a page's titles;
      Request on a film shows the pictures with their sources filling in after a few seconds, OK requests it and the poster says
      Requested; Request on a series lists its missing seasons first; « + Missing seasons » on a series partly here; Rate keeps 1–10
      and the button shows « ★ 8/10 » (Ciné Pierro's `rated`). OK on the Form's line of text opens the on-screen
      keyboard (Search's) in the panel; Done keeps the text and goes to Send, Back leaves the line as it was. Host shots `films-page`,
      `films-rate`, `films-seasons`, `films-quality`, `films-form`, `films-form-keyboard`, `films-choice`.
- [ ] Lumen Native: native Films & series wired in (2026-11-30, branch `native/films-i1`, lot I1, `docs/plans/native-films.md` > I1
      done) **(verify)**: two settings in Settings > Films & series, **Open Films & series in** and **Play in**, both Web Lumen by
      default (nothing changes until flipped). Check on the TV, Open Films & series in = Lumen Native: the Films & series tile opens native
      Films, Back returns to the native home; `luna-send … launch '{"id":"com.samrenfrew.lumen.native","params":{"view":"tonight","from":"youtube.leanback.v4"}}'`
      opens « Ce soir ? » and Back relaunches YouTube. Play in = Lumen Native: Resume OK plays in the native player at its place (log
      `play <id> here`), Back returns to home; Play in native Films plays over it and Back returns to the title; `{"play":{"id","ticks"}}`
      sent to the native id plays there. Set back to web: the tile and Resume OK open the web Lumen as before, and a `films`/`tonight`/
      `play` launch sent to the native id ends in the web Lumen. The remote's keys still go to the web Lumen (`remote-binds.json`
      `DISNEYPLUS: web:tonight`); what to change to route them is in the plan. Host shots `films-from-tile.png`, `player-from-resume.png`.
- [ ] Lumen Native's player, P4 (2026-11-30, branch `native/player-trickplay`, `docs/plans/native-films.md` > P4 done) **(verify)**:
      with Ciné Pierro's server at contract revision 22 with `?tile=k` (its branch `server/trickplay-tile`, not live yet) and Play in =
      Lumen Native, on a film Jellyfin has made trickplay for. Check: Left/Right show the picture of the aimed time over the pill within
      a moment, the right one (compare after the jump lands), and the title steps aside; holding presses back and forth stays smooth;
      `nctl.mjs state` `rss_kb` does not grow by tens of MB after a few minutes of jumps. Watch a film's last minutes to its end (or Back
      in the credits): « Tu viens de finir » shows over native Films or the home, OK rates it (the score on the title in Films and in
      Ciné Pierro's page), Back skips. The last episode of a series asks for the series; an episode with one after it asks nothing.
      Host shots `host-shot.sh out.png player right right right`, `player-rate`.
- [ ] Lumen Native's player spike (2026-11-30, branch `native/player-spike`, `docs/plans/native-films.md` section 1) **(verify)**:
      on a dev build, `{"view":"player-probe"}` or `tools/tv/nctl.mjs play <url> [startMs]` loads a title on `com.webos.media` through a
      second bus handle (`com.webos.media.client.lumen`), with the window exported, placed full screen and cleared to alpha 0, and the
      bar drawn over it (`native/lumen/src/player/`). Steps a to k of the plan's table decide whether the player moves to Rust: picture
      and sound within 3 s, the start position, jumps, `unload` on Back, Home and quit (no pipeline left), audio and text tracks, HLS,
      Dolby Vision, memory, and the scancodes of the remote's media keys (`nctl.mjs state`, field `keys`).
- [ ] Lumen Native's player, P1 and P2 (2026-11-30, branch `native/films-wave2`, `docs/plans/native-films.md` > P1 and P2 done)
      **(verify)**: on a dev build, `tools/tv/nctl.mjs open <jellyfin id> [fromS]` (the Films tile and the Resume row do not open it yet,
      lot I1). Check: the title starts at its place with picture and sound; the bar's « fin à », progress and times; OK pauses; Left/Right
      add up and land once; Down reaches Pause, Sous-titres, Audio; English subtitles show by themselves on an English film and none on
      a French one, in sync over 10 minutes and after jumps, and the Décalage row moves them; the Audio menu switches VO/VF (by language:
      `nctl.mjs state`, fields `audio` and `pipeline_audio`); the choices hold the next time (and in the web player with Ciné Pierro on);
      Jellyfin's dashboard (or Ciné Pierro) shows the play, its place every 10 s and the stop; Back, Home and the end leave no
      pipeline; a title that cannot play here opens in the web Lumen at the same place; the remote's media keys (scancodes in `keys`).
- [ ] Lumen Native's player, P3 (2026-11-30, branch `native/player-episodes`, `docs/plans/native-films.md` > P3 done) **(verify)**: on a
      dev build, `nctl.mjs open <episode id> [fromS]`. Check: the title reads « Série · S1 E3 · Nom »; Down reaches Épisodes and Épisode
      suivant; Épisodes opens on the season and the episode playing, with stills, « 3. Nom », minutes, Vu / En cours; Up reaches the
      season pills; OK on a card stops this one (Jellyfin's dashboard shows the stop) and opens that one where it was left; the card
      « Épisode suivant dans 8 s » at the credits (an episode with an Outro segment) or 15 s before the end, the next episode from its
      start when it runs out, Retour puts it away and the player closes at the end; after three in a row with no key, « Tu es toujours
      là ? » and nothing starts by itself; « Passer l'intro » during an Intro segment (Jellyfin 10.10 MediaSegments: `nctl.mjs state`,
      fields `intro` and `credits`), OK lands at the intro's end. Seen only in host shots against fakes.
- [ ] Switching between the web Lumen and Lumen Native (2026-11-30, branch `native/scripts-switch`) **(verify)**:
      `sh /var/lib/homehook/home-switch.sh native` then `web` (`docs/home-and-power-on.md`). Tested against fake folders only
      (`tools/tv/switch_test.sh`, `tools/tv/remote_test.py`). Check on the TV: after `native`, Home, Exit and Back open Lumen Native (the
      stand-in page is closed so it reloads with the new id), the gear, Prime and Source open its panels, LG Channels and GUIDE still open
      the web Lumen's Guide, Disney+ the web « Ce soir ? »; a wake from standby after a film in the web Lumen opens Lumen Native; after a
      reboot, power-on opens it. Then `web` puts every button back as it was (`cmp` with `keybinds.json.bak-avant-native`).
- [ ] Lumen Native's plugin registry (2026-11-30, branch `native/plugin-api`, lot F1) **(verify)**: built with a plugin
      (`LUMEN_NATIVE_PLUGINS=1 sh tools/build_native.sh`, the link `native/lumen/plugins` to Ciné Pierro's `lumen-native/`), the log
      says `plugins: cinepierro` at start, and nothing else changes (no screen uses a plugin before lot U1). Check on the TV: the app starts
      and runs as before (the release profile now unwinds, `panic = "unwind"`, so the registry can catch a plugin's panic), and with
      `plugin-cinepierro.json` holding `{"server": "http://<address>:8787"}` in the store, `plugins.json`'s switch on, a start writes
      the server's features there (`hello`). `cargo test` covers the registry (cut after 20 s, a panic caught, set aside after 3) and
      the HTTP call (any method and headers, the body of an error) on the host.
- [ ] Lumen Native's Settings > Films & series (2026-11-30, branch `native/settings-films`, lot N1) **(verify)**: a page of its own,
      first under the tabs: Jellyfin address (the Settings keyboard), Sign in with Quick Connect (the code shows on the row and in a
      toast; approve it in Jellyfin on a phone, avatar > Quick Connect; it waits 3 minutes), Sign out, Play in (Web Lumen by default),
      Max bitrate, For you row (`aiRow`, shared with the web), each installed plugin's switch and own rows, and "More in the web Lumen"
      (Seerr, the picks server, the seasons). Check on the TV: Quick Connect against the real Jellyfin signs in (store `jellyfin.json`,
      mode 600, device id `lumen-native-…`, so the web Lumen stays signed in), the web Lumen's sign-in is used until then, Sign out
      here sets the web's aside without signing it out; built with Ciné Pierro, its server address and pairing rows work. Host shots
      and `cargo test` (Quick Connect against a fake Jellyfin, the precedence, a fake plugin's rows) only so far.

- [ ] Lumen Native's Settings guard rails (2026-11-30, branch `native/scripts-switch`) **(verify)**: no "Old Lumen" row and no
      `retire-web` verb anywhere, Side apps hidden; Settings > Films & series > More in the web Lumen opens the web Lumen with
      `{"view":"settings","page":"media","from":"com.samrenfrew.lumen.native"}` (needs the web side, lot W); Home Screen > Resume picture
      writes `resumePicture` as the web does; System > LG Home touches `/tmp/allow_lg_home` and opens `com.webos.app.home` (with the Home
      takeover mounted, that is the stand-in, which opens Lumen again, as from the web Lumen); Home and Power shows "Web Lumen" when Home
      is the web one, and OK then moves Home here rather than off. Seen in host shots; `cargo test` covers the rest.

- [ ] Lumen Native's Films & series tile (2026-11-29, branch `native/films-tile`) **(verify)**: the tile (`native/lumen/src/films.rs`, id
      `lumen:media`, the web Lumen's own, so it keeps its place in `appIds`) shows only while `com.samrenfrew.lumen` is installed and opens
      it with `{"view":"films","from":"com.samrenfrew.lumen.native"}`. The web Lumen opens on Films & series, cold or already running, and
      Back from Films & series's top level relaunches the native home. Seen in a host shot; `cargo test` covers the payload. Check on the TV:
      the web Lumen comes up on Films & series with no home screen first, and Back lands on the native home, not the web one.
- [ ] Lumen Native: Control Center's Home row (2026-11-29, branch `native/cc-home`) **(verify)**: as in the web Lumen, under the backlight
      bar, the living-room lights, the speaker's volume (Left/Right on the bar, sent 300 ms after the last press) and play/pause, with the
      air on one line under them (`native/lumen/src/home_assistant.rs`). The web Lumen writes the picks server's address to
      `/var/lib/homehook/recos-server.json` (`{"url": …}`, no token) once a launch and when it is changed in Settings; the native one
      copies it when it starts, returns and opens Control Center, then asks the server on a thread of its own. Seen in `host-shot.sh`
      against a fake server (`LUMEN_HOME=1`, `fixtures/home.json`); never sent to the real one. Check on the TV, someone at home: after
      the web Lumen has run once, the file holds the address; the row shows in the native Control Center; each press shows at once, then
      the state the server sends back; with the address cleared, Control Center opens as before, with no row.
- [ ] Lumen Native's Resume row (2026-11-29, branch `native/resume-row`) **(verify)**: the web Lumen writes the titles in progress (its
      Resume row, through Ciné Pierro's plugin when it is on) to `/var/lib/homehook/resume.json` each time it reads them: on a start, each
      time it comes to the front, and 3 s after it goes to the back (`app/src/hooks/useMedia.ts`, `shareResume`). Lumen Native copies it on
      a start and each time it comes to the front (`native/lumen/src/resume.rs`), draws the row under the apps and above Live TV, fetches
      each title's picture from Jellyfin into its store, and OK opens the web Lumen with `{"play":{"id","ticks"}}`, which plays the title
      where it was left. A moment after the focus rests on a title, its picture (with the web's shade) takes the wallpaper's place, after
      the web's Settings > Home Screen > Resume picture (Off, Quick 300 ms, Normal 700 ms). Seen on the NAS only (`host-shot.sh`,
      `shots/home-resume.png`, from `fixtures/resume.json`). Check on the TV: the row is there once the web Lumen has run once with
      Jellyfin signed in; the pictures come; OK plays the title in the web Lumen from its place; after a film and Home, the row shows the
      new place (the web's re-read 3 s after it goes to the back has to land before Lumen Native copies the file); moving along the row
      keeps every frame with the picture on.
- [ ] Lumen Native's Live TV row with IPTV channels (2026-11-29, branch `native/iptv-row`) **(verify)**: on a TV without aerial
      channels, the row shows the IPTV channels (Jellyfin's Live TV) of the web Lumen's own row, from `/var/lib/homehook/livetv-row.json`
      (written by the web Lumen, branch `web/native-bridge-2`; the format is at the top of `native/lumen/src/iptv_row.rs`). Lumen Native
      copies it on a start and each time it comes to the front, fetches the logos into its store, and draws logo, now and next and progress
      as for aerial channels; aerial channels, when the TV has any, keep the row as before. OK on a channel opens the web Lumen with
      `{"live":"jf:<id>","from":"com.samrenfrew.lumen.native"}`; the Guide tile and the `guide` view open the web Guide (`{"view":"guide"}`)
      while the TV has no aerial channel. No preview on IPTV tiles. Seen on the NAS only (`LUMEN_IPTV=1 host-shot.sh`, from
      `fixtures/livetv-row.json`). Check on the TV: the row is there once the web Lumen has run once; the logos come; now and next move on
      when a programme ends (the file's next takes over, until the web writes it again); OK plays the channel in the web Lumen and Back
      comes back to the native home; the Guide tile opens the web Guide.
- [ ] Lumen Native: plugged-in inputs on the home row, and settings shared with the web Lumen (2026-11-29, branch `native/home-parity`)
      **(verify)**: with `homeInputs` on (the web's Settings > Home Screen > Plugged-in inputs, the default), each input that
      `getAllInputStatus` says has something plugged in (`connected`, Live TV counts when the TV has a tuner) gets a tile at the end of the
      apps, as in the web Lumen, with its LG icon and name; one already on the row as an app is not shown twice; OK switches to it; it
      cannot be moved or removed (`native/lumen/src/inputs.rs`). The inputs are read on a start and each time Lumen Native comes to the
      front. Settings: both apps write the whole `/var/lib/homehook/lumen-config.json`. Lumen Native now copies it each time it comes to the
      front, and before each write copies it again and puts in only the keys it changed since it last read it (`settings::merged`), one
      write at a time. Seen on the NAS only (`cargo test`, a host shot with the fake inputs). Check on the TV: the tiles match what is
      plugged in, and a box switched on and plugged in shows after Home; OK switches; change something in the web's Settings, then
      reorder a tile in Lumen Native: both changes are in the file. The web side (merge before its own write) is lot W.
- [ ] Down on the last home row no longer hides the dock (2026-11-29, branch `web/no-dock-down`, not built): a Down too many left an
      empty screen and cost a key, and the slide of the whole screen lagged (the owner, confirmed by a design review). Settings > Home
      Screen > Hide the dock is now Off or After idle, Off by default; a saved Down arrow becomes Off, Both becomes After idle. Type check
      and build pass (in Docker on the NAS). Check: Down on the Live TV row does nothing; After idle still hides the dock after 30 s.
- [ ] « Ce soir ? » on the Disney+ button (2026-11-29, branch `claude/tonight-key` on `tv-1129-native-web`; Ciné Pierro `b5a4311`, its
      plugin reads `GET /api/tv/v1/tonight`) **(verify)**: built and tested (app 18/18, plugin 33/33), **not installed** (the install was
      stopped by the agent's safety check; the owner says when). Then `tools/tv/remote.py apply --yes --label ce-soir` binds Disney+ (1042)
      to `{"view":"tonight"}`. Check: Disney+ from another app opens Lumen on the home screen with the Resume row titled « Ce soir ? » and
      three titles, focused; OK plays one; Disney+ again draws three others; Home, or leaving Lumen, gives the Resume row back. Lumen Native
      has no films yet, so this key stays on the web Lumen when Home moves to Native.
- [ ] The web side of the bridge with Lumen Native (2026-11-30, branch `web/native-bridge-2`, on `tv-1129-native-web`) **(verify)**:
      `{"live":"jf:<id>","from":…}` opens the live player on that IPTV channel and Back goes back to `from` (not when Lumen went to the
      back); `{"view":"settings","page":"media"}` opens Settings > Films & series alone, and Back goes back to `from`. Lumen writes the Live
      TV row's IPTV channels to `/var/lib/homehook/livetv-row.json` (`app/src/lib/liveRowFile.ts`, format in `native/lumen/src/iptv_row.rs`)
      when the row or what is on changes. `lumen-config.json` is read again after start-up and each time Lumen comes back in front, and
      each write changes only the keys Lumen changed, on top of the file's copy (`app/src/lib/configMerge.ts`, Lumen Native's own keys
      kept). Settings > Home and Power shows "Lumen Native" when the scripts point at it, and OK there leaves it alone. Tested in Node
      (`app/test/native-bridge.test.mjs`) only. Check: OK on a native Live TV tile, Back; a tile moved in Lumen Native survives a setting
      changed here, and the other way round; `cat /var/lib/homehook/livetv-row.json` has the row, no `api_key`.
- [ ] Films & series takes up Ciné Pierro's page (2026-11-29, branch `web/films-from-cine`, plugin branch `tv/films-from-cine` in
      cine-pierro) **(verify)**: « Reste 97 min · fin à 22 h 00 » on a title begun and « fin à » in the player's bar; the title's
      lettering in place of its name (fades in, name when none); « Tes séries reviennent » and « Pas encore vus » under Resume in the
      Library; « 4K · Dolby Vision · Atmos · VF » under the facts and « 4K » on posters; « IMDb 8,6 · RT 95 % · Lb 4,3 » in the facts' line;
      « Pour tes goûts » rows before Trending. Seen only in a headless Chrome against a fake Jellyfin (no plugin). Check on the TV: the
      lettering loads from Jellyfin (episodes: their series'), nothing under it moves, the buttons stay clear of the rows; the plugin parts
      with the real server.
- [ ] The Source button opens Lumen's Inputs panel (2026-11-29, branch `claude/remote-keys`, `docs/remote.md`) **(verify)**: on the TV
      since 2026-11-29 22:00, bound with `tools/tv/remote.py apply --label source-inputs`. The installed build is the Mac's
      `tv-1128-seek-pictures`, which lacks the branch, so a stopgap script was added to it from the NAS: `assets/source-inputs.js`, loaded
      by `index.html` (copy `index.html.bak-avant-source-inputs`); it opens the panel through the top bar's Inputs pill. Seen working in
      the hidden page over DevTools (three presses: Live TV, Freebox, HDMI 2; Back closes). **Before the next `deploy:home`, merge
      `claude/remote-keys` into the branch you build**, or Source only brings Lumen to the front. Check: Source from another app, an
      HDMI input and Lumen; each next press moves one input down; OK switches; Back closes; Input held down still opens LG's Input Hub.
      Undo: `remote.py restore keybinds.json.bak-avant-source-inputs --yes`.
- [ ] The picture of the moment a jump aims at (2026-11-28, branch `claude/seek-pictures-tv`, on top of `claude/subs-live-tv`) **(verify)**:
      Left/Right (10 s, held 30 s) and the remote's ⏩/⏪ show, over the progress line at the place aimed at, Jellyfin's trickplay picture
      of that moment (`app/src/lib/trickplay.ts`: the sheet `/Videos/{id}/Trickplay/320/{n}.jpg` as a background, moved with
      `background-position`; 400 × 240 on the bar). A title with no pictures yet shows the time alone, as before. Seen against a fake
      numbered sheet in Chromium (the right tile, kept inside the screen at the ends); `npm --prefix app test` covers the tile maths. Check
      on the TV: the picture comes within a press or two (one sheet, about 1 MB, covers 16 minutes), nothing stutters while jumping, and
      a long film jumped from end to end does not make the TV's browser short of memory (one sheet is about 25 MB decoded).
      2026-11-29: installed on the TV (2.2.0, 2026-11-28) but no picture showed: what played was always a copy on the quiet disk
      (prepared hours before; Jellyfin draws pictures at night, so a copy has none yet), and Lumen asked the copy only. A copy now takes
      its original's pictures (`picturesOf`, the same file byte for byte), as Ciné Pierro's page already did. Check with the next episode
      of a series that is « Prêt, sans bruit ».
- [ ] Subtitles while they are taken out of a big file (2026-11-15, branch `claude/subs-live-tv` for the TV, `claude/subs-live` on `main`; Ciné Pierro's roadmap has the steps) **(verify)**: the first time a subtitle of a
      big file is asked for, the server's Jellyfin reads the whole file before it answers (minutes). With a plugin that has the
      `subtitles()` hook (Ciné Pierro, feature `subs-live`), the player shows the cues already out, asks again every 15 s, and shows
      « Téléchargement des sous-titres… » (with « Prêts jusqu'à … » once some are out) while the film is past them. Check on a film
      whose subtitles were never taken out: the note shows, the subtitles come within a minute from the start, the note goes once they
      are whole; and that a film whose subtitles are already out shows no note at all. Built and type-checked with the plugin, not run.
- [ ] The UX review fixes of 2026-11-15 (branch `fix/ux-player`) **(verify)**: in the player, the opening shows the title's picture with
      a turning ring, a file that will not play asks « Open it in Jellyfin / Close » instead of opening Jellyfin by itself, the subtitle
      menu scrolls past eight tracks, and an Audio button shows on a film with several audio tracks and switches them (only if webOS
      gives `video.audioTracks` with as many tracks as Jellyfin lists: if the button never shows on a VO + VF film, it does not).
      In Films & series: with the NAS off, Library and Discover name the server at once and OK reads again; a search says
      Searching… then which server did not answer; the focus stays on Cast when Trailer arrives. On home: a refused Jellyfin sign-in
      keeps the tile and says why. `GET /prepared` stops in standby and while a film plays (the NAS's log).
- [ ] Upstream 2.2.0 merged into the fork (2026-11-11, branch `claude/merge-upstream-2-2-7857a1`) **(verify)**, installed on the TV
      that evening with the plugin (and Lumen Guide). **Switch-on seen working, 2026-11-11, the owner at home:** TV scripts updated (the
      old ones kept in `/var/lib/homehook/backup-avant-upstream-2-2/`), Home takeover and power-on set to Lumen, then a reboot: Lumen was
      in front as soon as the TV answered (41 s after the boot, `poweron_loaded` Lumen). Then with the remote: switch off, switch on 15 s
      later, and Home from an app: the owner saw all of it right (Lumen in front, no LG Home, no HDMI 1). Recorded on the TV: after 14 s
      in standby, Lumen in front 1 s after the wake (it had been preloaded 10 s into standby); after 2 s in standby, about 3 s; from
      YouTube, Home brought Lumen back with nothing in front between. `homeAutoLaunch` is still off.
      **The Guide, seen working the same evening** (keys sent over DevTools, the owner watching): GUIDE opens it with the search field
      and the category button at the top; Left opens the rail, Down and OK switch to the Full guide; Up from the first channel reaches
      the search field, Left the category button, OK its menu (14 categories, 2938 channels), Back closes it; Left past the earliest
      programme opens the rail again. The French hint at the top was cut off by the two buttons: « ▲ Search · » is dropped (the field
      is beside it), and « Now » and « Next » are in Lumen's own table (« Next » showed in English); the owner approved both live. Not tried: OK held to star a channel, typing a search.
      **Control Center, seen working the same evening** (over DevTools, the owner watching): the settings button's launch opens it with
      the Home row (lamp, Living Room at 25, play) and the air line; OK on Sound opens its 7 choices with the whole grid, the Home row and
      the air line faded to 0 behind them; Back closes the list with nothing changed and the grid comes back. Not tried: its 460 ms open
      by eye, a choice picked from a list.
      **The screensaver, seen the same evening**: after the update the setting reads Disabled (Show: Wallpaper pictures) and
      `/var/lib/homehook/no-screensaver` is gone; Control Center's picture button opens Lumen's screensaver on a wallpaper picture with
      the clock and the date, and a key goes back to the home screen. The fork's old « Off » choice is gone, so LG's own screensaver
      runs again where it was set to Off (upstream's choice: turning it off belongs to the service menu). Not tried: the idle timer
      (set to 0), Immich photos, a key over an app. Brightness is off (`brightnessOn` false), not tried.
      **Films & series with the plugin, seen unchanged the same evening**: Library opens on Resume, The Last of Us first with « Prêt,
      sans bruit », its score (« ★ Déjà noté : 8 / 10 »), the season chips (S1 · là, S2 · là) and the plugin's buttons (À voir plus tard,
      Dans le même genre, Signaler un problème, Préparer); Discover has the server's rows in the page's order, For you to Séries à venir.
      Not tried: playing a title, the speaker bar.
      Still to try: (4) The
      screensaver (Enabled/Disabled, Show: wallpaper or Immich), Brightness, the two-value settings that flip on OK. (5) Films & series
      with the plugin, Resume's prepared copies, the speaker bar: unchanged.

Add new items here, with the branch and what to check. Delete an item once Sam has seen it work.

- [ ] The library through Ciné Pierro (branch `claude/tv-v1-parite-6eb48b`: the plugins' `library()` hook; the plugin and the server on
      cine-pierro's main, contract revision 6; deployed and installed 2026-11-12 with the Up/Down fix, and the TV's page was seen reading
      `/api/tv/v1/library` (200) after its first Resume from Jellyfin) **(verify)**: with the plugin on and the
      server deployed, the home screen's Resume row and Films & series > Library's Recently added, Films and Series look as before (the
      same titles and pictures); an episode resumes where it stopped; a prepared copy still plays from the NVMe; with the server stopped,
      the rows still come (Lumen reads Jellyfin). The genre rows, a series' episodes and the play stay Jellyfin's.
- [ ] Pairing with Ciné Pierro (in the plugin; server deployed and plugin build installed 2026-11-11). Pairing seen on 2026-11-12: Pair
      showed a code, typed in Réglages > TV it paired the TV as the main account. **(verify)** what is left: a request from the TV still
      approved at once; unpairing there makes the next Films & series call fall back to the TV's Jellyfin sign-in, and Pair shows again.
- [ ] Review fixes of 2026-11-12 (branch `fix/review-2026-11-12`) **(verify)**. Not installed. Built and type-checked only. To try:
      with the video wallpaper on, play a film, press Home to another app and come back: the clip does not load behind the player;
      close a film started from Films & series: no clip starts behind that screen. Control Center's picture button over a film or an
      IPTV channel: the player closes (Jellyfin keeps the place), the screensaver shows with no sound under it. A film paused for
      more than 15 s while the NAS is asleep, or the TV in standby during a start: Jellyfin's app does not open by itself. Several
      episodes in a row, and fast zaps on IPTV: each plays (the old video is let go at once). Cold start, then at once an IPTV channel
      from the Live TV row that is not a favourite: once the full list has come, the banner still names it and Up/Down go from it.
      Films & series: move down two rows in Library on opening; the focus stays on its shelf while the others come in.

- [ ] Plugins and Ciné Pierro (branch `claude/tv-v1-parite-6eb48b`, the section above) **(verify)**. Not installed. Built with the plugin:
      Settings > Plugins shows Ciné Pierro on, its Server row says « v1.2 »; turned off, Films & series is Lumen's own again; Discover's rows come in the page's
      order (For you, Watch later, Trending, Platforms, Popular films, Film genres, Popular series, Series genres, the categories, Films and
      Series coming soon at the bottom) and scroll smoothly with the genre tiles; a poster already rated shows « ★ 8 »; a coming film shows
      its date; Watch later on and off follows in the row; More like this on a film of a saga (Harry Potter) shows the saga first, and
      Request the missing ones asks each; a series' sheet shows its seasons' chips (an episode in Resume too); Report a problem (only on a
      title that is here) reaches Telegram and shows in the page; ⚡ Prepare › Tonight shows « 🌙 Tonight, 1 am » on the poster; a request
      shows in Seerr under the person's own name; the requests' row on home; a subtitle picked on the TV shows picked in the page's
      player for the same series, and the other way; the timing (‹ ›) set on the TV holds after a restart of Lumen and in the page; with
      the server stopped, the player keeps the TV's own choice and Films & series falls back to nothing worse than « Seerr is not
      answering ». Nothing of it is seen on the TV yet.
      **Speed against the version before (fork `main`, `7151467`): no worse than 10 %.** Measure each version the same way, the TV on,
      Lumen in front, three times, and keep the median (DevTools commands: `~/tv-outils/tv eval '…'` from the NAS, or
      `node tools/tv/cdp.mjs` from the Mac; see the `tv` skill):
      - First screen: launch Lumen cold three times; `grep ' boot ' /var/lib/homehook/lumen.log | tail -3` gives `frame` and `grid` in ms
        (`docs/research/startup-perf.md`). Pass: each within 10 % of the old version's.
      - Opening a title: in Discover, OK on a poster (`key enter`, a real key: a KeyboardEvent made in `eval` has no key code), captured
        as `tools/tv/perf/updown.mjs` does, then `node tools/tv/perf/key-timeline.mjs <capture> <mark>`: the time from the key to the frame
        with the buttons. Then the record's extra buttons (Watch later…) by eye. Pass: within 10 %, and the extra buttons in under 1 s.
      - A row's scroll: `node tools/tv/perf/swaps-per-key.mjs` on ten Right presses in Discover's Trending row (`docs/research/frame-rate.md`:
        frames in the 320 ms after each key). Pass: at most 10 % fewer frames than the old version.
      - Memory: `eval 'Math.round(performance.memory.usedJSHeapSize/1e6)'` after opening Discover and scrolling it to the bottom. Pass: at
        most 10 % more.
      **Measured on the TV on 2026-11-11** (the owner at home; median of 3; installed then and left installed): cold launch, script
      ready 223 → 267 ms, first frame 375 → 423 ms (+48 ms, +13 %: the 40 KB more script before the first frame), app grid 2883 → 2691 ms;
      a Discover row scrolled 54.6 → 53.3 frames/s (−2.4 %, the page's own frames); OK on a poster to its buttons 30 → 25 ms; memory 10 →
      10 MB. The plugin turned itself on (the picks server's address was set); the server answered contract revision 3. Seen with the keys,
      nothing written: Discover's rows in the page's order with 31 genre tiles, the ★ scores and the dates, a series' season chips, a
      library film's buttons (Report a problem's form and Prepare's Now / Tonight open and close with Back), More like this. Still to see:
      a saga, the subtitles shared with the page (needs a play), Watch later on and off (writes). The way back: `build/rollback/` has the
      previous version's package (the same files as the build installed before).
      Measured without the TV (2026-11-11): the app's script is 504.6 KB before, 519.7 KB with the plugin system and no plugin (+3.0 %),
      545.0 KB with Ciné Pierro (+8.0 %; gzip 157.5, 162.8, 172.0 KB); the .ipk 2.96, 2.97, 2.98 MB. At start the home screen asks what
      it asked before, once, and the plugin adds `GET /api/tv/v1`, `/requests/mine` (in place of Seerr's request list and one call per
      pending title) and `/me`, all after the first frame.
- [ ] Films & series (`nas-split`, `docs/films-series.md` > The Films & series screen) **(verify)**: Library opens on Resume; Rate on a
      title's buttons (library and Seerr titles), the score shown on it after; the season list of a long series (South Park) scrolls in
      the request panel. Installed 2026-11-08; not yet tried with the remote. Installed again on 2026-11-10 (branch `tv/dev-speaker`,
      after a build from `main` had left it out).
- [ ] Sur la TV (`nas-split`, Ciné Pierro's player) **(verify)**: `luna-send -n 1 luna://com.webos.applicationManager/launch
      '{"id":"com.samrenfrew.lumen","params":{"play":{"id":"<an episode's id>","ticks":6000000000}}}'` opens the episode at 10 min, with
      Lumen closed or already open; it replaces a title already playing; the position sent wins over Jellyfin's; an unknown id says so.
- [ ] IPTV channels from Jellyfin's Live TV (`nas-split`, `docs/plans/live-tv-build.md` > IPTV): seen on the TV over DevTools on
      2026-11-05: TF1 plays, Down zaps to M6, Back returns to the row and Jellyfin keeps no stream open. Still to see: the channels after
      the aerial ones in the Guide and in Settings > Channels, CH+/CH- on the remote, and how a zap of about 10 s feels.
- [ ] The player's episode list (`main`, `docs/films-series.md` > The player): Episodes on the bar of a series opens on the season
      and episode playing; Up to the seasons, Left/Right changes the season; OK on another episode plays it where it was left and Jellyfin
      keeps the place of the one left; Back closes the list; the next-episode card shows the episode's own picture. And a poster with no
      picture has its title in the middle.
- [ ] The player with the pointer (`main`, `docs/films-series.md` > The player > Pointer): moving it shows the bar; hover and click on
      Pause, Subtitles, Episodes, Next episode, the card's buttons, the subtitle rows and ‹ ›, the seasons and episodes; a click on the
      progress line jumps there; a click on the picture pauses; the wheel scrolls the episodes; one press of OK on a button acts once,
      not twice (pause toggling back would show it); pressing Down after using the pointer still reaches the buttons.
- [ ] Platforms, categories and actors in Films & series (branch `feat/platforms-tv`, `docs/films-series.md`): seen working on
      2026-11-02: the Platforms row, the category rows, Netflix's page with its logo above the title, Cast on every title (Discover and the
      library), an actor's page, OK on a poster in any row reaching its buttons, and Back out of each. Still to see: switching All / Films /
      Series on a page, and Discover scrolling smoothly down all 19 rows.
- [ ] Home Assistant in Control Center (branch `films-series`, `server/README.md` > Home Assistant in cine-pierro): the Home row shows under the
      backlight bar; the lamp turns the four living-room plugs on and off; Left/Right on the speaker bar changes the Sonos volume; play and
      pause; the air line reads right; with the server off, Control Center opens as before with no Home row. Seen 2026-11-10 over
      DevTools, the owner at home: the Home row under the backlight bar; the air line matches Home Assistant (20.4° · 59 %); the lamp turns
      the plugs off, then all on (three plugs now, the fourth is unavailable in Home Assistant); Left/Right moves the Sonos by 2, and since
      the fix of 2026-11-10 (`d304163`) the number shown and the next press no longer lag one press behind. Still to see: play and pause
      (sound in the room; from the speaker bar, Right changes the volume, so the play button is hard to reach with the arrows), the server
      off.
- [ ] Films & séries (branch `feat/films-series`, the owner's TV, `docs/films-series.md`): seen working on 2026-10-29: Resume row → title
      starts in Jellyfin where left; series → next episode; replacing a playing title; Library, Discover and Search screens. Still to see:
      Jellyfin cold start (the app closed), the TV keyboard in Search, a real request (film, and a series' seasons), Quick Connect sign-in
      from the Settings rows, a server switched off (home as fast, no row), frame rate on a long poster row.
- [ ] Player (branch `feat/films-series`, the owner's TV, `docs/plans/player.md`): seen 2026-10-29 by camera: plays in Lumen with picture
      (an episode; a 4K Dolby Vision TrueHD film earlier), English subtitles, bar, +20 s, fallback to Jellyfin on a broken stream, next-episode card and
      autoplay. Still to see: the owner's feel (bar, pill, card), the remote's media keys, "Still there?", Play in = Jellyfin. The media
      keys sent by Home Assistant (`webostv.button` PAUSE and PLAY, 2026-11-10) did nothing in the player, but the real remote's Pause and
      Play do work (seen the same evening: paused, then playing again). So the media keys are seen; only Home Assistant's do not reach Lumen. The subtitle
      menu was seen on 2026-11-10 (Timing ‹ › In sync, Off, English - SUBRIP - External ✓); it mixes English and French labels.
      Fixed 2026-10-30: in the light look the track and focused button were near-black on the shade (seen on the TV, fixed and installed);
      subtitles ran under the next-episode card (now centred to its left; seen with a test card, not yet on a real one).

- [ ] The Live TV row with the sport channels (2026-11-10, the `liveChannels` setting, set over DevTools): the row shows Ligue+ 1,
      Canal+, Canal+ Sport, Canal+ Foot, beIN Sports 1 to 3, RMC Sport Live 1, Eurosport 1 and L'Équipe with their programmes. Still to see:
      one of them playing from the row. Tried 2026-11-10: Canal+ plays; **Ligue+ 1 does not** (« Cette chaîne ne passe pas », media error 4:
      the TV refuses its stream's format). Swap it for another sport channel, or find which of Ligue+'s streams the TV plays.
- [ ] Prepared copies (`dev`, `1b8fbe7` and `4cd3f74`): the « Prêt, sans bruit » mark seen again on The Last of Us in Resume on
      2026-11-10. Seen the same evening: a copy (Parks and Recreation S6E16, opened with the `play` launch parameter) plays from the NVMe,
      and its resume point is copied back on the original. 2026-11-11, with the plugin build: The Last of Us S01E06 started from Lumen
      plays the copy (the video's item is the copy's id; Jellyfin's only open media file is under the copies' folder), and Jellyfin reads
      nothing on the hard disk. The hard disk still wakes every 30 to 40 s, from `dockerd` (about 11 KB, the NAS's roadmap), not from the
      play. Still to see: the original's resume point and watched mark after the episode ends.
- [ ] Lumen's Guide has the overlay's rail in place of the switch at the top right (branch `live-tv-preview`, on the TV). Left from
      Now and Next opens it, and Left past the earliest programme in the Full guide. Up/Down and OK pick a view, Right goes back. Up at
      the top of the list no longer leaves the list. The rail is 340px open and each item is as wide as its name (tried live; the
      build with it is not installed yet).
- [ ] Placeholder blocks while guide data loads (branch `live-tv-preview`, on the TV). In Lumen's Guide, a channel still waiting for
      its programmes shows blocks for the title, times, progress and Next, and the text fades in over them. In the Full guide (Lumen's
      and the overlay's) each row shows three blocks while the schedule loads, and the details at the top show blocks, not "No guide data".
- [ ] Lumen Guide: the (verify) items at the end of `docs/plans/guide-overlay.md` (Status).
- [ ] Lumen Quick Settings, the gear button's overlay (dev build, 2026-11-10): the (verify) items in `docs/plans/quick-settings.md`
      (Status). In Lumen the gear opens Control Center; in other apps it opens Quick Settings over the picture.
- [ ] The overlay guide survives GUIDE then LIST after the reboot (branch `live-tv-preview`). The keep list took effect at the
      2026-11-08 reboot; before it the memory manager closed the hidden guide (docs/plans/guide-overlay.md).
- [ ] Home over Lumen no longer goes black (branch `live-tv-preview`, `tools/tv/home-setup.sh` stand-in, already on the TV). Press Home
      on the remote from Lumen's screensaver and from Lumen's home screen: Lumen comes back after a short black flash at most.
- [ ] Stadia pairing popup (`tools/tv/stadia.sh`, rewritten 2026-11-08, on the TV). Each time Moonlight comes to the front, a popup asks
      to pair. OK starts it, Back skips it. Hold Stadia + Y at any time after OK; it retries for 5 minutes and restarts the TV's Bluetooth
      service after 3 failed tries. "Controller paired." shows once a button press arrives. To try again: Home, then Moonlight. First run
      paired on try 7, right after a Bluetooth restart. The bridge and its files are gone from the TV. The script also copies the
      controller's hidraw node into Moonlight's jail. Sam saw it work on 2026-11-08 (paired on try 1). Still to see: the Bluetooth
      restart after 3 failed tries, and Back on the popup. Added 2026-11-13, on the TV: the popup also shows when the controller drops
      and reconnects on its own while Moonlight is in front (the input device's instance number changes). Seen working the same night.
      Then parked: the controller now pairs to the PC instead (docs/research/spikes.md, "Way round it"), and the script is off.

- main, 2.1.3: switch-on follows Settings > Home and Power > When the TV turns on. With Lumen, a switch-on from standby still opens
  Lumen. With Last input, it leaves Live TV (or the last app) in front. Update the TV scripts from Settings first (issue 6).

- [ ] Preload guard in `watch.sh` (`docs/keep-alive.md`, item 4). After a reboot, `/var/preferences/webos-preload-manager-conf.json`
      still has `false` for Netflix, AirPlay and LG Channels, and `/tmp/homehook.log` shows a "preload: set back to off" line whenever
      the TV had flipped one back on. YouTube is left preloading on purpose.

- [ ] TV scripts, Home and Power, and Privacy in Settings (branch `ccr-dba88192-ygl4fc`; `docs/home-and-power-on.md`, `docs/privacy.md`).
      Live first over DevTools where it can be: the rows' text and layout. The root calls need a build with the scripts in it.
      1. Settings > System > TV scripts says Install or Update; OK installs them. Check `/tmp/homehook.log` and that `watch.sh` restarted.
         Also `sh /var/lib/homehook/home-setup.sh check` over SSH once, for the fullest report.
      Tested remotely 2026-11-01: step 1 works (Install, then Up to date, watchers restarted). Power-on works: after a restart from
      Live TV, bootd opened Lumen first and Live TV never showed. Home button opens: setDefaultApp did nothing for Exit, so it is now
      the Home takeover (`docs/home-and-power-on.md`); Exit and Back out of YouTube open Lumen after about 1 s, and the guard mounts it
      again after a restart. Still for Sam: how the 1 s hand-over looks, the real remote's Home and Exit, and Wake-on-LAN and remote
      power-on from standby.
      4. Privacy, one row at a time, with an app or two in daily use between each (Plex, iPlayer, YouTube): agreements, Limit ad
         tracking, Live Plus, Block LG ad servers, Stop LG tracking services. Note the values after a restart. Block TV software updates
         last.
         Tested remotely 2026-11-01: the agreements were already withdrawn and Live Plus already off. Limit ad tracking, Block LG ad
         servers (178 lines) and Stop LG tracking services are on; iPlayer and YouTube still open. The services row reports 2 still
         running (`service-logger` and `nudge` sat in "deactivating"). Plex not tried.
      5. Power-on works, so remove the TV input added on 2026-10-24 (`eim/deleteDevice`, appId `com.samrenfrew.lumen`) and the item
         "Cold start after a reboot" below.
- [ ] Screensaver without Immich (`design/system-cleanup`): Settings > Screensaver offers Enabled or Disabled, with no Off; Disabled hides the other rows. Enabled with
      Show set to Wallpaper pictures, LG's screensaver timer opens this app's, which crossfades the pictures ticked in Choose wallpaper.
      Immich photos still work. Check that `/var/lib/homehook/no-screensaver` is gone after a launch.
- [ ] Switch-on leaves Live TV alone (`design/system-cleanup`, `tools/tv/watch.sh`, on the TV 2026-10-31): the watcher opens Lumen at switch-on only
      if Lumen was the last app in front, or the TV came up on LG Home. Check: watch Live TV, switch off, switch on, and Live TV stays with no
      Lumen. Then switch off from Lumen and on again, and Lumen opens. `/var/lib/homehook/last-front` should name the app you were in.
- [ ] Home soon after switch-on is warm (`tools/tv/watch.sh`, on the TV 2026-10-31): switching off closes Lumen, so the watcher starts it
      hidden 10 s into standby. Seen: it loads in standby and survives the TV's deeper sleep (Lumen up 1 s after LG Home, 26 s after a
      switch-on). Not yet seen: Home pressed within 5 s of switching on into Live TV, after at least a minute in standby.
- [ ] Settings > Brightness (2026-11-02; `lib/brightness.ts`, `tools/tv/watch.sh`). Needs the TV scripts updated. Turn off Home
      Assistant's brightness and Eye Comfort automations first. Check: `/var/lib/homehook/backlight-schedule` holds three lines; within a
      minute `/tmp/homehook.log` shows a "brightness:" line and the backlight matches. Set a start time a minute or two ahead and watch it
      change. A change by hand stays until the next part of the day. With Lumen's screensaver up across a start time, the screensaver stays
      dim, and a key press brings back the new level, not the old one. Eye Comfort follows the schedule unless set to As the TV is set.
      Change set to Over 30 minutes or more: from each start time the backlight moves from the last part's level to the new one, a
      little each minute, with a "brightness:" line per change in the log. Check that a 1-point step each minute is not visible.
      Each input keeps its own backlight (2026-11-06: the night level reached apps but Live TV stayed at the day's 80). Switch from an
      app to Live TV and back: within about 3 s the log shows "backlight <level> on <input>" for Live TV's input, and it matches.
      Seen remotely 2026-11-06: "backlight 80 on dtv" 3 s after Live TV opened. It was already 80, so a real change at 18:00 is still to see.
- [ ] Live preview in the Guide (2026-11-06, dev builds; `components/LivePreview.tsx`, branch `live-tv-preview`). The spike is
      done (`docs/research/live-tv.md`): it plays in 115 to 335 ms, under the page with no hole needed. Then with Settings > System > Live preview on: stop on a channel and the picture shows in about half a second;
      flick through and nothing tunes until you stop; Live TV's last channel is unchanged after; leaving the Guide lets the tuner go.
      Round 2 (2026-11-06, not yet on the TV): Settings > Live TV (dev builds) has Preview in the Guide, Preview on the Live TV row and
      Sound. Check: the logo holds until the picture shows, with no black gap;
      with Sound on, the preview plays the channel's sound; on Home, the focused channel tile on the Live TV row fills with the picture,
      and the lift animation does not misplace it; with Live TV in front, Lumen holds no preview. Also: the Guide button from Live TV
      opens the Guide on the channel being watched (`root.ts` `currentChannel`). Seen 2026-11-06: it does not, because
      `apiadapter/tv/getCurrentChannel` gives the last channel Lumen opened, not one changed to inside Live TV.
      `legacybroadcast.broadcast/getCurrentChannel` needs a `broadcastId` that only Live TV holds. Still to find: a source for Live
      TV's real channel. The Guide button now reopens the Guide afresh each press. The Guide's first preview waits for two frames and
      800 ms (`previewTiming.first`), so it does not slow the Guide's opening.
      Round 3 (2026-11-06): the dwell before tuning is 600 ms, after a 250 ms try made scrolling lag (`docs/research/frame-rate.md`). Sam saw a long black gap after the logo went: the TV keeps the
      picture muted about 2.5 s past `playing` (`docs/research/live-tv.md`). Installed 2026-11-06: the logo holds until the TV's
      `listMuteStatus` says the picture is unmuted (4 s fallback), then fades after 200 ms (Sam's pick, live). A spinner sits where the
      Live tag goes (20 px in on the row tiles) until the picture shows. All seen right live; check the build matches: no black between
      the logo and the picture, the spinner goes as the picture comes, and scrolling the Guide does not lag. `lumen.preview` on DevTools shows
      the waits (change them live) and `last` gives the newest tune's ms to `playing` and to first frames.
      Idea (Sam, 2026-11-06), spike first: when the Guide opens, start Live TV hidden (`applicationManager/launch` with
      `"preload":"full"`, as `watch.sh` does for Lumen) so OK on a channel opens it faster. Check it does not take the preview's tuner,
      play sound, or come to the front, and time OK to picture with and without it. Live TV is often still running already.
- [ ] Screensaver goes back to the app (2026-11-02; `watch.sh` passes `from`, `leaveAmbient` in `app.tsx`). Pause a film in Plex and in
      YouTube, let the screensaver start, press OK: the paused film comes back where it was, not Lumen's home screen. Home over the
      screensaver still goes to Lumen's home screen. If an app restarts instead of resuming, note which (codefarm-eu moved to an overlay
      for this, which hints that some apps lose their place).
- [ ] Wallpaper fade without the stall (2026-11-02, from quangtdev's fork): night dimming is now a black sheet (`#wpimage::before`), not
      opacity, and a new picture is drawn 150 ms before its fade starts. Check at night: a wallpaper change fades smoothly, and the
      dimming looks the same as before.
- [ ] App names drop a store tagline (2026-11-02, from juanrusch's fork): "Spotify - Music and Podcasts" reads "Spotify", and a long name
      in the dock ends in "…" inside the focused glass.
- [ ] Requests from the TV (2026-11-15, branch `fix/ux-requests`, with the Ciné Pierro plugin of cine-pierro `fix/ux-tv-requests`,
      contract revision 12) **(verify)**. Request on a film opens « Quelle qualité ? » (`components/QualityPanel.tsx`): 4K, 1080p, 720p and
      Meilleure dispo, each with its sources once the server has looked (a few seconds), the focus on the sharpest that comes; OK on one asks
      in that picture (Seerr shows the profile, HD-1080p for 1080p); « Tout de suite » is a row ticked with OK when Ciné Pierro's `/me` says
      `now`. A series: its seasons first, the focus on the first season (never on a row that sends), « Toutes les saisons manquantes » ticks
      them all, « Demander (n) » then the pictures. Lumen without a plugin: a film's Request asks « Le demander ? » first. A series partly
      here has « + Saisons manquantes » beside Play. The New season tile asks through the plugin (the person's own request) when it is on.
      Badges: « Refusée », « À approuver », « 37 % » on the home row and the posters. OK on a request of the home row opens Films & series on
      it (« Tes demandes »). « Noter » starts from the score shown. A film finished from Films & series asks its score over that screen
      (check the panel is above it, and that Films & series takes no keys meanwhile).

---

## Open on the TV

- [ ] Cold start after a reboot: the TV showed Live TV for 10 to 15 s before Lumen (2026-10-24). Lumen is now a TV input (`eim/addDevice`,
      id `MVPD_IP-com.samrenfrew.lumen`, done over SSH), picked once as the last input; the next restart drew at 8.3 s (one sample). Next:
      more samples, check that Live TV no longer shows first, and why `/tmp/homehook.log` was missing after that boot. Removing the input
      is `eim/deleteDevice` with the same appId (untested).
      Idea from Hearth 2.0 (`docs/research/prior-art.md`, "Opening an app when the TV is switched on"): a copy of
      `/etc/palm/bootd.json` at `/var/luna/preferences/bootd.json` with `remoteKey`, `localKey` and `micomPower` set to Lumen makes
      the TV open Lumen first, behind LG's start-up cover. Check first, read-only: does `/usr/sbin/bootd` name that path, and what is in
      this TV's `firstAppByPowerOnReason` table.
- [ ] Keep apps alive (`docs/keep-alive.md`): Lumen, iPlayer, YouTube, Plex, Channel 4 and Channel 5 stay open in the background. Lumen's
      home screen lags for a moment on return. Next and untried: "Not tried yet" in that doc. Check Plex and iPlayer go quiet in the
      background and carry on from the same point.
- [ ] Control Center timings (Sam, 2026-10-26): Control Center opened much faster than Inputs, because its first frame takes 100 to
      200 ms and about half of the 260 ms grow had gone before it showed. Its grow is now 460 ms (Inputs stays 260); Sam liked it live on
      2026-10-27. Next: build it and confirm on the TV.
- [ ] Sound and Picture lists feel slower to open and close than Theme and Clock (Sam, 2026-10-27). Not a speed problem: 50 and 100 ms
      faster did not help. Their lists grow only downward, so the tile's "Sound" or "Picture" text is seen to slide and fade, while Theme
      and Clock grow both ways and their text barely moves. Next: Sam to come back with a direction.
- [ ] Draw the lower rows one row at a time, not all at once 3.5 s after launch (`docs/research/startup-perf.md`, Still open).
- [ ] Up and Down between the home screen's lower rows lag (the owner, 2026-11-11). **Fixed 2026-11-12** (branch
      `claude/rows-updown-lag`, installed on the TV with the plugin): `--lower-shift` was inherited by every tile and the glass bar, so each
      press repainted them all; it is now registered as not inherited (`theme/home.css`). GPU raster per press 497/477 → 188/137 ms (Down/Up),
      the slide at 28 to 32 frames instead of 5 to 7 (`docs/research/frame-rate.md` > Found 2026-11-12). The owner felt it smoother, live.
      The goal (a row change at most 10 % more raster than a move along the row): met in one run (Down 188 against Right 179), not in the
      warm one (239 against 203). Left: Down still repaints the two rows' tiles for the focus change; worth a look only if it is felt.
- [ ] Settings > Home Screen > Resume picture (the owner's idea, 2026-11-12; branch `claude/rows-updown-lag`) **(verify)**: Off, Quick
      (0.3 s) or Normal (0.7 s, the default and the old behaviour). Seen in the browser preview: the row, its three choices, the choice
      kept. On the TV: Off leaves the wallpaper on the Resume row; Quick shows the picture sooner, and may bring back the stall when moving
      along the row (`docs/research/frame-rate.md` > The Resume row).

### Spikes (yes/no answers, noted in `docs/research/spikes.md`)
- [ ] The MR24's buttons with no code yet (123, the microphone, and a Recents or colour key if it has one): press each once, then
      `tools/tv/remote.py history` names the new codes. Fill the table in `docs/remote.md`. (Colour buttons and Recents were spikes for
      the older remote; the MR24 sent none of them in the 2026-11-29 history.)
- [ ] `https://sylvan.apple.com/` videos play directly (then the plain HTTP fallback in `lib/wallpaperVideo.ts` goes).
- [ ] `hosts-extra`: capture what this TV calls (LG ads and tracking) and fill it in. It is empty now.

---

## Next: ideas from other launchers (2026-10-24)

From `docs/research/prior-art.md` and upstream (ammar027/lumen-webos). Build without the TV; try each one on the TV later.

- [ ] Frigate front door card: over the home screen or the screensaver, a card with the door camera's live view when Frigate sees a person or
      motion. Lumen listens to Home Assistant over its WebSocket API. Test which stream the TV plays (HLS, or JPEG frames from go2rtc).
- [ ] Home Assistant buttons in Control Center: a short row of chosen entities (for example the lounge lights).

## Later

- **The plugin's code after the first frame** (looked at 2026-11-12, not done): the plugin adds about 25 KB of script (the 34 KB contract
  is already left out by the build, only its revision is kept), read before the first frame (+48 ms measured 2026-11-11). Deferring it
  needs a second script built apart (esbuild), `lumen-plugin-api` given to it through `window`, registration after its load, and the home
  screen's reads waiting for it: not simple. Measuring it again needs cold launches, which the Home takeover and `watch.sh` now prevent
  (they reopen Lumen at once after `closeByAppId`).
- **Releases from this fork (2026-11-09).** A push to `main` of `Pierregvx/lumen-webos` publishes nothing: its release workflow has
  never run there (0 runs, no release), and the Homebrew Channel's builds come from `samrenfrew/lumen-webos`, which this account cannot push
  to. For now the TV runs dev builds (`npm run deploy:home`), and work is merged into `dev`; `main` waits for a real release. Decided with
  the owner on 2026-11-10: keep to dev builds; the workflow stays off in this fork; `main` is what the TV runs (pushed after each install,
  publishing nothing); the owner never updates Lumen from the Homebrew Channel (its build has no `app/private/`). Fixes from
  `samrenfrew/lumen-webos` (the `origin` remote) are merged in when wanted.
  Found 2026-11-11: the release workflow is active on the fork after all (7 runs that day, dev builds from branch pushes), so a push
  to `main` would publish a v2.2.x GitHub release on the fork and an `hbc-repo` branch. Turned off by the owner the same day
  (`gh workflow disable release --repo Pierregvx/lumen-webos`; `enable` puts it back), then upstream 2.2.0 went to `main`. The older branches `nas-split`, `feat/films-series`, `films-series` and
  `fix/speaker-volume` hold nothing that is not on `main` in a newer form (checked file by file 2026-11-11).
- **Ciné Pierro as the TV's back end**: under way as a plugin, see « Plugins, and Ciné Pierro par tv/v1 » above; what is left is play through the server (step
  3, for a TV with no Jellyfin sign-in), the library through the server (step 4; pairing is built, see Verify on the TV), and the TV screens for the contract's other parts.

In rough order of value:

1. Picture and sound mode per app (root; `watch.sh` already knows which app is in front).
2. YouTube subscriptions row (YouTube Data API, TV sign-in with a code), opening videos in youtube-webos with its `contentTarget` launch
   parameter (`{"contentTarget":"v=<id>"}` is documented; `target` is not).
3. Remote buttons (`docs/remote.md`, ideas of 2026-11-29; each is one line in `tools/tv/remote-binds.json` plus what it opens).
   Free now: Prime Video (a copy of the gear) and Disney+ (nothing).
   - "Soirée ciné" on Prime Video: one press dims the living-room lights, sets the Sonos and the picture mode, and opens Films & séries.
     Needs a scene route in `lumen-recos` (the HA token stays on the server), so its server part goes in Ciné Pierro's roadmap once
     chosen. It acts in the house: try it at home. Medium cost.
   - Bedtime on a long-unused key: lower backlight, Eye Comfort and sleep timer together (all three work as root).
   - A button that means something else per app, as `watch.sh` already does for GUIDE (for example Prime Video = Skip intro in Lumen's
     player, Control Center elsewhere). Medium cost, the binds rewritten as the app in front changes.
   - Long press: Input Hook has none (only Input held down has its own code). A root daemon timing presses on `/dev/input` would add it,
     at the cost of a delay on every press of that button. High cost; only if a short press runs out.
   - Not touched: the microphone (LG's and YouTube's voice search), Back, OK, the arrows and Power (`remote.py` refuses them).
4. Settings > Remote in Lumen: an action per button, written through `lib/root.ts`, once the binds above have settled.
5. Auto-switch to an HDMI input when its device turns on; power off when idle.
6. One language on screen: French everywhere but names (the subtitle menu mixes English and French, seen 2026-11-10).

## Parked

- Set aside with the owner on 2026-11-10, kept in case: Plex Continue Watching row from the Plex server's On Deck. Tiles open PlxNative. Opening a specific episode needs a launch parameter that
  PlxNative does not have; that is a request to its author, not something this repo can add.
- Same day: Profiles, and a kids mode with a PIN and allowed hours.
- Native (GPU) version of Lumen. Reference: PlxNative (Rust, SDL2, OpenGL ES, webosbrew native NDK; GPL-3.0-or-later, so read for approach
  only). The pilot, a native screensaver, started 2026-11-24: `docs/plans/native-saver.md`.
  The home screen's test app: `docs/plans/native-home.md`. The spec for the full rewrite: `docs/plans/native-rewrite.md`.
- `content-visibility: auto` on off-screen rows: the lower rows are kept painted at opacity 0 on purpose, so showing them is a fade, not a
  first paint. Revisit only with a trace.

## Not doing

- Live blur over large areas or full screen (too expensive on this GPU). Full-screen backdrops are a blurred copy of the wallpaper.
- Google Photos (since March 2025 third-party apps can only read photos they created or ones picked by hand).
- iPlayer, Channel 4 and Channel 5 content rows (no public APIs).
- Splitting the bundle: the app loads from `file://`, where ES module chunks do not load.
- Contributing any of this upstream.
