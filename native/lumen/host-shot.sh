#!/bin/sh
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 1 ] || { echo "usage: [LUMEN_LANG=fr-FR] [LUMEN_PRIVATE=1] [LUMEN_HOME=1] [LUMEN_IPTV=1] [LUMEN_FILMS_TILE=1] host-shot.sh <out.png> [--as lumen-guide|lumen-quick] [--at <ms>] [--against <kept.png, from native/lumen>] [left|right|up|down|back ...]" >&2; exit 2; }
OUT=$1
shift
PROGRAM=lumen
if [ "$1" = --as ]; then PROGRAM=$2; shift 2; fi
mkdir -p "$(dirname "$OUT")"
export LUMEN_SHOTS="$(cd "$(dirname "$OUT")" && pwd)"
HOST=$HERE/build/host
rm -rf "$HOST" && mkdir -p "$HOST/store"
LUMEN_PRIVATE=${LUMEN_PRIVATE:-0} sh "$HERE/assets.sh" "$HOST"
cp "$HERE/fixtures/lumen-config.json" "$HERE/fixtures/weather-Leeds.json" "$HERE/fixtures/livetv.json" "$HERE/fixtures/resume.json" "$HOST/store/"
cp -R "$HERE/fixtures/resume" "$HOST/store/resume"
# LUMEN_IPTV=1: a TV without aerial channels, whose Live TV row has the IPTV channels the web Lumen shared (fixtures/livetv-row.json)
if [ "${LUMEN_IPTV:-0}" = 1 ]; then rm -f "$HOST/store/livetv.json"; cp "$HERE/fixtures/livetv-row.json" "$HOST/store/"; cp -R "$HERE/fixtures/iptv-logos" "$HOST/store/iptv-logos"; fi
# LUMEN_HOME=1: the web Lumen has shared a picks server, so Control Center has its Home row (fixtures/home.json is the fake server)
if [ "${LUMEN_HOME:-0}" = 1 ]; then cp "$HERE/fixtures/recos-server.json" "$HOST/store/"; fi
# LUMEN_FILMS_TILE=1: the Films & series tile is on the home screen, last (lot I1's shot: `natively down down down right right ok`)
if [ "${LUMEN_FILMS_TILE:-0}" = 1 ]; then python3 -I -c 'import json,sys; p=sys.argv[1]; c=json.load(open(p)); (c.get("config") or c)["appIds"].append("lumen:media"); json.dump(c, open(p, "w"))' "$HOST/store/lumen-config.json"; fi
export LUMEN_CLOCK="${LUMEN_CLOCK-21:17|Tuesday November 24}"
sh "$HERE/host.sh" "cargo build --release --locked >&2 && cp build/host-target/release/lumen build/host/$PROGRAM && LUMEN_FIXTURES=fixtures LUMEN_STORE=build/host/store LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a -s '-screen 0 1920x1080x24' build/host/$PROGRAM --shot /shots/$(basename "$OUT") $*; code=\$?; tail -4 /tmp/lumen-native-*/log >&2; exit \$code"
