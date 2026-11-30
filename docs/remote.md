# The remote's buttons

How each button of the owner's remote is caught and what it does. Read on the TV over SSH on 2026-11-29 (webOS TV 10.3.2), nothing
pressed or changed. The binds are kept by name in `tools/tv/remote-binds.json` and written with `tools/tv/remote.py`.

## What the TV has

- The remote is an **LG Magic Remote MR24** (`LGE MR24N` in `luna://com.webos.service.mrcu/getButtonHistory`, which lists the last 30
  presses by name, with `ssh -tt`).
- LG's own key table is on the TV: `/etc/webos-profile/common/profile_keymap.json` ("WebOS24 Key code map table V5.14"). Its
  `im_keycodes` are the codes LG Input Hook binds. `remote.py` carries the ones that matter.
- LG Input Hook 1.5.1 (`org.webosbrew.inputhook`, started at boot by `/var/lib/webosbrew/init.d/inputhook`) hooks `lginput2` (the
  remote) and `micomservice` (Power). It logs every press with its code in `/tmp/lginput-hook-lginput2.log` (Power in
  `-micomservice.log`). `remote.py history` reads both lists, so the code of a button with no name here is found by pressing it once.
- Its actions: `launch` (an app, with `params`), `exec` (a root shell command), `replace` (send another code) and `ignore`. A bound
  button does not reach the app in front. There is no long press, except where LG sends its own code (Input held down is 1023).
- `watch.sh` rewrites GUIDE (362) and LIST (787) as Live TV comes and goes (`docs/plans/guide-overlay.md`). `remote.py` never writes
  those two.

## The buttons (2026-11-29)

| Button | Code | Now | Notes |
|---|---|---|---|
| Home | 773 | Lumen | |
| Settings (gear) | 139 | Lumen's Control Center | |
| Guide | 362 | Lumen's Guide, the guide overlay in Live TV | watch.sh |
| Input / Source | 241 | Lumen's Inputs panel (since 2026-11-29) | was LG's input list |
| Input held down | 1023 | LG's Input Hub | kept as LG's, the way back to LG's list |
| Netflix | 1037 | YouTube | Netflix was removed from the TV on 2026-11-27 |
| Prime Video | 1038 | Lumen's Control Center | the same as the gear: free for something else |
| LG Channels | 1043 | Lumen's Guide | |
| Disney+ and the other app keys | 1039-1047, 1088-1097 | nothing | |
| Back, OK, arrows, Power | | LG's | `remote.py` refuses to bind them |
| Volume, Mute, Channel | 113-115, 402-403 | LG's | reach the app in front when not bound |
| Microphone | 428 | LG's voice search | goes through the remote's own service; not tried |
| 123 | ? | LG's number pad | code not seen yet: press it, then `remote.py history` |

## Changing a bind

```sh
export LUMEN_TV_HOST=root@<the TV> LUMEN_TV_KEY=<ssh key>   # as in the gitignored .env
python3 tools/tv/remote.py plan                  # what would change, nothing written
python3 tools/tv/remote.py apply --yes --label source-inputs
python3 tools/tv/remote.py restore keybinds.json.bak-avant-source-inputs --yes   # undo
```

`remote-binds.json` names the Lumen with `"_lumen"`: an app id, or `home`, the one the TV's `/var/lib/homehook/home-mount` names (the
web Lumen when there is none), so it agrees with `home-switch.sh` (`docs/home-and-power-on.md`). `lumen:<view>` opens that Lumen;
`web:<view>` always opens the web Lumen, for the views only it has: LG Channels opens its IPTV Guide (`web:guide`) and Disney+ « Ce soir ? »
(`web:tonight`).

`apply` copies the old file to `keybinds.json.bak-avant-<label>` first (never over an existing copy) and replaces the file in one
rename. Input Hook reloads it at once: the remote changes as soon as the file is written, so only with the owner's agreement.
Tests against a fake TV folder: `python3 tools/tv/remote_test.py`.
