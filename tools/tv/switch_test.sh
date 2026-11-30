#!/bin/sh
# Tests for the Lumen switch in the TV scripts (home-switch.sh, the home-mount reads in watch.sh and resume.sh, home-setup.sh's ME), against
# fake folders and a fake luna-send, on any Linux with sh (busybox sh, like the TV's, when it is there) and python3. Nothing touches a TV.
#   sh tools/tv/switch_test.sh
HERE=$(cd "$(dirname "$0")" && pwd)
SH="sh"; command -v busybox >/dev/null 2>&1 && SH="busybox sh"
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fails=0
ok () { echo "ok   $1"; }
no () { echo "FAIL $1"; fails=$((fails + 1)); }
check () { if eval "$2"; then ok "$1"; else no "$1"; fi; }

WEB=com.samrenfrew.lumen
NATIVE=com.samrenfrew.lumen.native
mkdir -p "$T/bin" "$T/hh" "$T/apps/$WEB" "$T/apps/$NATIVE" "$T/apps/$WEB.guide" "$T/fake"
for id in $WEB $NATIVE $WEB.guide; do echo '{}' > "$T/apps/$id/appinfo.json"; done
# luna-send: logs each call, answers from files in $T/fake
cat > "$T/bin/luna-send" <<EOF
#!/bin/sh
echo "\$*" >> "$T/fake/luna.log"
for a in "\$@"; do case "\$a" in luna://*) uri=\$a ;; esac; done
case "\$uri" in
  */getForegroundAppInfo) cat "$T/fake/front" 2>/dev/null ;;
  */getPowerState) if [ "\$1" = -i ]; then cat "$T/fake/power-lines" 2>/dev/null; else cat "$T/fake/power" 2>/dev/null; fi ;;
  */running) cat "$T/fake/running" 2>/dev/null ;;
  *) echo '{"returnValue":true}' ;;
esac
EOF
printf '#!/bin/sh\nexit 1\n' > "$T/bin/systemctl"
chmod +x "$T/bin/luna-send" "$T/bin/systemctl"
export PATH="$T/bin:$PATH" HH="$T/hh" APPS="$T/apps" LOG="$T/fake/homehook.log" KEYBINDS="$T/keybinds.json"
cp "$HERE/watch.sh" "$HERE/resume.sh" "$HERE/home-switch.sh" "$T/hh/"

echo "== home-setup.sh"
setup () { LUNA="$T/bin/luna-send" STOCK="$T/none" OVERRIDE="$T/none2" BOOTD_BIN="$T/none3" LGHOME_DIR="$T/none4" LOADED="$T/fake/loaded" $SH "$HERE/home-setup.sh" "$@"; }
out=$(setup native-home on $NATIVE)
check "takes Lumen Native's id (refused later, for the TV's own reasons)" 'case "$out" in *"no Lumen build"*) false ;; *) true ;; esac'
out=$(setup native-home on com.example.app)
check "refuses an id that is not a Lumen" 'case "$out" in *"no Lumen build installed as com.example.app"*) true ;; *) false ;; esac'
rm -rf "$T/apps/$WEB.x"; out=$(setup state)
check "state: a Lumen is installed" 'echo "$out" | grep -qx "native=no-block\|native=ok"'

echo "== watch.sh"
# the TV's binds on 2026-11-29
cat > "$KEYBINDS" <<'EOF'
{"773": {"action": "launch", "id": "com.samrenfrew.lumen"}, "139": {"action": "launch", "id": "com.samrenfrew.lumen", "params": {"view": "controls"}}, "362": {"action": "exec", "command": "luna-send -n 1 luna://com.webos.applicationManager/launch '{\"id\":\"com.samrenfrew.lumen\",\"params\":{\"view\":\"guide\"}}'"}, "1037": {"action": "launch", "id": "youtube.leanback.v4"}, "1038": {"action": "launch", "id": "com.samrenfrew.lumen", "params": {"view": "controls"}}, "1042": {"action": "launch", "id": "com.samrenfrew.lumen", "params": {"view": "tonight"}}, "1043": {"action": "launch", "id": "com.samrenfrew.lumen", "params": {"view": "guide"}}, "241": {"action": "launch", "id": "com.samrenfrew.lumen", "params": {"view": "inputs"}}}
EOF
cp "$KEYBINDS" "$T/keybinds.tv.json"
bind () { python3 -c 'import json,sys; b=json.load(open(sys.argv[1])); print(json.dumps(b.get(sys.argv[2])))' "$KEYBINDS" "$1"; }
echo "$NATIVE" > "$T/hh/home-mount"
echo '{"state": "Active"}' > "$T/fake/power"
echo '{"appId":"com.webos.app.livetv"}' > "$T/fake/front"
: > "$T/fake/luna.log"
( cd "$T/hh" && exec $SH ./watch.sh ) & pid=$!
sleep 2
check "Live TV: LIST opens the guide overlay" '[ "$(bind 787)" = "{\"action\": \"launch\", \"id\": \"com.samrenfrew.lumen.guide\"}" ]'
echo '{"appId":"youtube.leanback.v4"}' > "$T/fake/front"
sleep 2
guide_cmd () { python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["362"].get("command", ""))' "$KEYBINDS"; }
want_guide="luna-send -n 1 luna://com.webos.applicationManager/launch '{\"id\":\"$WEB\",\"params\":{\"view\":\"guide\"}}'"
check "away from Live TV: GUIDE opens the web Lumen's Guide while Home is Lumen Native" '[ "$(guide_cmd)" = "$want_guide" ]'
check "away from Live TV: LIST unbound" '[ "$(bind 787)" = null ]'
echo '{"appId":"com.samrenfrew.lumen.native"}' > "$T/fake/front"
sleep 2
check "recent: YouTube in, Lumen Native left out" '[ "$(head -n 1 "$T/hh/recent")" = youtube.leanback.v4 ] && ! grep -q lumen "$T/hh/recent"'
# the screensaver over the web Lumen (a film): Lumen's ambient screen opens in the Lumen of home-mount, not the last one in front
echo '{"appId":"com.samrenfrew.lumen"}' > "$T/fake/front"
sleep 2
touch "$T/hh/ambient-screensaver"; echo '{"state": "Screen Saver"}' > "$T/fake/power"
sleep 3
check "screensaver: ambient opens in Lumen Native (home-mount), not the web Lumen last in front" 'grep -q "launch {\"id\":\"$NATIVE\",\"params\":{\"view\":\"ambient\"" "$T/fake/luna.log"'
kill $pid 2>/dev/null; wait $pid 2>/dev/null
rm -f "$T/hh/ambient-screensaver"

echo "== resume.sh"
touch "$T/hh/bootd-override.md5"
echo '{"state": "Prepare Resume"}' > "$T/fake/power-lines"
resume () { : > "$T/fake/luna.log"; ( cd "$T/hh" && exec $SH ./resume.sh ) & p=$!; sleep 1; kill $p 2>/dev/null; wait $p 2>/dev/null; }
resume
check "a resume opens the Lumen of home-mount (Lumen Native)" 'grep -q "launch {\"id\":\"$NATIVE\",\"noSplash\":true}" "$T/fake/luna.log"'
rm -f "$T/hh/home-mount"; resume
check "no home-mount: the web Lumen, as before" 'grep -q "launch {\"id\":\"$WEB\",\"noSplash\":true}" "$T/fake/luna.log"'
echo com.samrenfrew.lumen.dev > "$T/hh/home-mount"; resume
check "home-mount names a Lumen not installed: the first installed one" 'grep -q "launch {\"id\":\"$WEB\",\"noSplash\":true}" "$T/fake/luna.log"'

echo "== home-switch.sh"
# home-setup.sh stand-in: what the real one does to home-mount and the power-on copy, without mounting anything
cat > "$T/hh/home-setup.sh" <<EOF
case "\$1 \$2" in
  "native-home on") echo "\$3" > "$T/hh/home-mount"; echo "native-home on (\$3)" ;;
  "power-on on") echo "\$3" > "$T/fake/poweron"; echo "power-on on (\$3)" ;;
  "state "*) echo "home=\$(cat "$T/hh/home-mount" 2>/dev/null)"; echo "poweron=\$(cat "$T/fake/poweron")"; echo "poweron_loaded=$WEB" ;;
esac
EOF
printf '#!/bin/sh\necho "$1" >> %s\n' "$T/fake/hook.log" > "$T/fake/60-homehook"; chmod +x "$T/fake/60-homehook"
export HOOK="$T/fake/60-homehook"
cp "$T/keybinds.tv.json" "$KEYBINDS"; echo "$WEB" > "$T/hh/home-mount"; echo "$WEB" > "$T/fake/poweron"
out=$($SH "$T/hh/home-switch.sh" native)
echo "$out" | sed 's/^/     /'
check "native: home-mount is Lumen Native" '[ "$(cat "$T/hh/home-mount")" = $NATIVE ]'
check "native: power-on follows" '[ "$(cat "$T/fake/poweron")" = $NATIVE ]'
check "native: Home, gear, Prime and Source open Lumen Native" 'for c in 773 139 1038 241; do bind $c | grep -q "\"$NATIVE\"" || exit 1; done'
check "native: LG Channels (guide) and Disney+ (tonight) stay on the web Lumen" 'for c in 1042 1043; do bind $c | grep -q "\"$WEB\"" || exit 1; done'
check "native: GUIDE left to watch.sh" '[ "$(bind 362)" = "$(KEYBINDS=$T/keybinds.tv.json bind 362)" ]'
check "native: the old file kept as keybinds.json.bak-avant-native" 'cmp -s "$T/keybinds.tv.json" "$KEYBINDS.bak-avant-native"'
check "native: watch.sh restarted" 'grep -qx restart "$T/fake/hook.log"'
check "native: says power-on waits for a restart" 'echo "$out" | grep -q "next full restart"'
out=$($SH "$T/hh/home-switch.sh" native)
check "native again: no change to the keys, no second copy" 'echo "$out" | grep -q "keys: no change" && [ "$(ls "$T" | grep -c bak-avant-native)" = 1 ]'
st=$($SH "$T/hh/home-switch.sh" status)
echo "$st" | sed 's/^/     /'
check "status names Lumen Native for Home" 'echo "$st" | grep -q "key 773: Lumen Native"'
out=$($SH "$T/hh/home-switch.sh" web)
check "web: every key back as the TV had it" 'python3 -c "import json,sys; sys.exit(json.load(open(sys.argv[1])) != json.load(open(sys.argv[2])))" "$KEYBINDS" "$T/keybinds.tv.json"'
check "web: home-mount and power-on back" '[ "$(cat "$T/hh/home-mount")" = $WEB ] && [ "$(cat "$T/fake/poweron")" = $WEB ]'
$SH "$T/hh/home-switch.sh" native >/dev/null
check "native a second time: a new copy with the time, the first one kept" '[ "$(ls "$T" | grep -c "bak-avant-native")" = 2 ] && cmp -s "$T/keybinds.tv.json" "$KEYBINDS.bak-avant-native"'
echo off > "$T/fake/poweron"; $SH "$T/hh/home-switch.sh" web >/dev/null
check "power-on off stays off" '[ "$(cat "$T/fake/poweron")" = off ]'
rm -rf "$T/apps/$NATIVE"; echo "$WEB" > "$T/hh/home-mount"
out=$($SH "$T/hh/home-switch.sh" native)
check "Lumen Native not installed: nothing changed" 'echo "$out" | grep -q "not installed" && [ "$(cat "$T/hh/home-mount")" = $WEB ]'
check "never uninstalls" '! grep -q "appInstallService\|remove" "$T/fake/luna.log"'

echo
[ "$fails" -eq 0 ] && echo "all passed" || { echo "$fails failed"; exit 1; }
