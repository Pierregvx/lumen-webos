#!/bin/sh
# Moves the TV from one Lumen to the other in one command. Runs on the TV as root, from /var/lib/homehook/.
#
#   sh home-switch.sh native   Home, Exit, Back out of an app, the wake from standby and the remote's Lumen buttons open Lumen Native
#                              (com.samrenfrew.lumen.native). Power-on follows from the next full restart.
#   sh home-switch.sh web      all of it back to the web Lumen (com.samrenfrew.lumen).
#   sh home-switch.sh status   read only: which Lumen each of them opens now.
#
# In order: home-setup.sh native-home on <id> (it writes home-mount, which watch.sh and resume.sh read), then power-on on <id> if power-on
# opens a Lumen now (left alone when it is off or someone else's), then the remote's binds in keybinds.json, then 60-homehook restart so
# watch.sh and resume.sh start again. If Home does not move, nothing else is changed.
# The binds: each "launch" of one Lumen becomes the other, in one rename, after a copy keybinds.json.bak-avant-<native|web> (a new name with
# the time if that copy is already there). Buttons on a view only the web Lumen has (WEB_VIEWS: its IPTV Guide, Ciné Pierro's « Ce soir ? »,
# Films & series, the player) stay on the web Lumen, as tools/tv/remote-binds.json says with web:<view>. GUIDE (362) and LIST (787) are
# watch.sh's, which points GUIDE at the web Lumen's Guide while it is installed.
# Nothing is ever uninstalled. Back by hand, without this script:
#   python3 tools/tv/remote.py restore keybinds.json.bak-avant-native --yes        (from the Mac)
#   sh /var/lib/homehook/home-setup.sh native-home on com.samrenfrew.lumen
#   sh /var/lib/homehook/home-setup.sh power-on on com.samrenfrew.lumen
# HH, APPS, KEYBINDS, HOOK and LOG can be set from outside, for a test against fake folders.
export PATH="/bin:/sbin:/usr/bin:/usr/sbin:$PATH"

HH="${HH:-/var/lib/homehook}"
APPS="${APPS:-/media/developer/apps/usr/palm/applications}"
KEYBINDS="${KEYBINDS:-/home/root/.config/lginputhook/keybinds.json}"
HOOK="${HOOK:-/var/lib/webosbrew/init.d/60-homehook}"
LOG="${LOG:-/tmp/homehook.log}"
WEB=com.samrenfrew.lumen
NATIVE=com.samrenfrew.lumen.native
WEB_VIEWS="guide tonight films play live"

log () { echo "$(date +%T) home-switch: $*" >> "$LOG"; }
say () { echo "$*"; log "$*"; }
installed () { [ -f "$APPS/$1/appinfo.json" ]; }
state () { sh "$HH/home-setup.sh" state 2>/dev/null | sed -n "s/^$1=//p"; }

# the binds: $1 = native or web. Prints one line per button changed.
keys () {
  python3 - "$KEYBINDS" "$1" "$WEB" "$NATIVE" "$WEB_VIEWS" "$(date +%Y%m%d-%H%M%S)" <<'PY'
import json, os, shutil, sys
path, to, web, native, views, stamp = sys.argv[1:7]
views = views.split()
watch_owned = {'362', '787'}
try:
    with open(path) as f: binds = json.load(f)
except FileNotFoundError:
    print('keys: no keybinds.json, nothing to change'); sys.exit(0)
except ValueError:
    print('keys: keybinds.json is not valid JSON, left alone'); sys.exit(1)
new, lines = {}, []
for code, action in binds.items():
    if code not in watch_owned and isinstance(action, dict) and action.get('action') == 'launch' and action.get('id') in (web, native):
        view = (action.get('params') or {}).get('view')
        want = web if to == 'web' or view in views else native
        if action['id'] != want:
            lines.append('keys: %s%s -> %s' % (code, ' (%s)' % view if view else '', want))
            action = dict(action, id=want)
    new[code] = action
if not lines:
    print('keys: no change'); sys.exit(0)
backup = path + '.bak-avant-' + to
if os.path.exists(backup): backup += '-' + stamp
shutil.copy2(path, backup)
with open(path + '.tmp', 'w') as f: json.dump(new, f)
os.rename(path + '.tmp', path)
print('\n'.join(lines))
print('keys: the old file is ' + os.path.basename(backup))
PY
}

switch_to () {
  case "$1" in native) id=$NATIVE ;; web) id=$WEB ;; esac
  installed "$id" || { say "$id is not installed; nothing changed"; return 1; }
  [ -f "$HH/home-setup.sh" ] || { say "no $HH/home-setup.sh: install the TV scripts first (Settings > System > TV scripts); nothing changed"; return 1; }
  # Home, Exit, Back: the stand-in opens $id, and home-mount names it for watch.sh and resume.sh
  sh "$HH/home-setup.sh" native-home on "$id"
  [ "$(cat "$HH/home-mount" 2>/dev/null)" = "$id" ] || { say "Home did not move to $id; nothing else changed"; return 1; }
  # power-on follows only if it opens a Lumen now
  p=$(state poweron)
  case "$p" in
    "$id") say "power-on: already $id" ;;
    off|'') say "power-on: off (the TV opens its last input), left as it is" ;;
    foreign) say "power-on: another tool's start-up file, left alone" ;;
    *) sh "$HH/home-setup.sh" power-on on "$id" ;;
  esac
  keys "$1" || say "keys: not changed"
  if [ -x "$HOOK" ]; then "$HOOK" restart; say "watch.sh and resume.sh restarted"; else say "no $HOOK: watch.sh and resume.sh not restarted"; fi
  [ "$(state poweron)" = "$id" ] && [ "$(state poweron_loaded)" != "$id" ] && say "power-on: from the next full restart (reboot)"
  say "switched to $id"
}

do_status () {
  echo "home-mount: $(cat "$HH/home-mount" 2>/dev/null || echo none)"
  for k in home poweron poweron_loaded; do echo "$k: $(state $k)"; done
  python3 - "$KEYBINDS" "$WEB" "$NATIVE" <<'PY'
import json, sys
path, web, native = sys.argv[1:4]
try:
    with open(path) as f: binds = json.load(f)
except (OSError, ValueError):
    print('keys: no keybinds.json'); sys.exit(0)
for code in sorted(binds, key=lambda c: int(c) if c.isdigit() else 0):
    a = binds[code]
    if not isinstance(a, dict): continue
    text = a.get('command', '') if a.get('action') == 'exec' else ''
    who = a.get('id') if a.get('action') == 'launch' else (native if native in text else web if web in text else None)
    if who not in (web, native): continue
    view = (a.get('params') or {}).get('view') or ('guide' if 'guide' in text else '')
    print('key %s%s: %s%s' % (code, ' (%s)' % view if view else '', 'Lumen Native' if who == native else 'web Lumen', ' (watch.sh)' if code in ('362', '787') else ''))
PY
}

case "$1" in
  native|web) switch_to "$1" ;;
  status) do_status ;;
  *) sed -n '2,8p' "$0"; exit 2 ;;
esac
