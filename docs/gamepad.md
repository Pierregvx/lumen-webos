# Game controller

A game controller paired with the TV (a PS5 DualSense, in Settings > Connection > Bluetooth) drives Lumen as the remote does.
The code is `app/src/lib/gamepad.ts`, its tests are `app/test/gamepad.test.mjs`, and `app.tsx` starts it.

| Pad | Remote key | In Lumen |
|---|---|---|
| Cross pad, left stick | Arrows (37 to 40) | Move; a held direction repeats after 400 ms, then every 110 ms |
| Cross (✕) | OK (13) | OK; held, it is a long OK press (re-order mode) |
| Circle (○) | Back (461) | Back |
| L1, R1 | Page Up, Page Down (33, 34) | The previous or next tab in Films & series (or a page's All, Films and Series), a page of the channel list, the previous or next channel in Live TV |
| Options | none | Opens or closes Control Center |

The PS button and the others are left alone. webOS uses the PS button to go to LG Home.

## How it works

- Chromium 120 on webOS 25 has the Gamepad API. A pad shows up at its first button press (`gamepadconnected`). From then on, a
  `requestAnimationFrame` loop reads it. The loop stops when no pad is left, and does nothing while Lumen is in the background.
- Only a pad with Chromium's `standard` mapping is read (the DualSense has it on Linux). Any other pad is logged and ignored, because its
  button numbers mean nothing.
- The keys go out as `keydown` and `keyup` events on `window`, the same way the Magic Remote's wheel does in `app.tsx`, so every
  screen sees them like remote keys.
- The stick has a dead zone. It counts as pushed past 0.6 and as let go under 0.35, and only the stronger axis counts, so a diagonal
  push moves one way.

## webOS may already do it

Since a 2024 firmware, LG TVs seem to turn a Bluetooth pad into remote keys by themselves, through a virtual "Smart Remote"
(moonlight-tv issue 356, user reports; LG does not document it). If Lumen also sent keys, every press would count twice. So each
button is first watched. If a real key with the same code arrives within 60 ms before the press or 120 ms after it, the button is
webOS's, and Lumen leaves it alone from then on. If no real key arrives, Lumen sends the key itself, and later presses of that button
go out at once. If webOS's key comes later still (up to 400 ms), the press counts twice once, and then the button is handed to webOS.
The answers are kept in `localStorage` (`lumen-gamepad-v1`). Clear that entry to watch every button again.

`/var/lib/homehook/lumen.log` gets a `gamepad connected …` line (the pad's name, its mapping, its button count) and one line for each
button's answer (`gamepad cross sent by Lumen`, `gamepad pad-up sent by webOS`).

## Limits

- Films play in Lumen's own player or in the Jellyfin app. In the Jellyfin app, and in every other app, the pad only works as far as
  webOS drives it.
- If webOS acts on Options by itself (some reports say a pad's Start opens a TV menu), both menus would open. Remove the `options`
  line in `BUTTONS` if that happens.
- A remote key pressed at the same moment as a first pad press can be taken for webOS's. That button is then left to webOS
  until its `localStorage` entry is cleared.
