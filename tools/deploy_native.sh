#!/bin/sh
# Builds Lumen Native (native/lumen/) with tools/build_native.sh and installs it on the TV over SSH.
# It is a separate app, so Lumen is left as it is. LUMEN_LAUNCH=1 also opens it. npm run deploy:native.
# This fork keeps the web Lumen beside it (Films & series, the player and the plugins live there), so nothing is uninstalled, unlike
# upstream's script. LUMEN_TV_SSH_KEY (optional) is the key file ssh uses for the TV.
# LUMEN_OVERLAY=1 also installs Lumen Overlay (com.samrenfrew.lumen.native.overlay, docs/plans/one-overlay.md): the Guide, Quick Settings,
# the screensaver and the Dock in one app. The TV scripts' guard then uninstalls the old Guide, Quick Settings and Screensaver apps.
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/tools/env.sh"
SSH="ssh -o BatchMode=yes -o LogLevel=ERROR${LUMEN_TV_SSH_KEY:+ -i $LUMEN_TV_SSH_KEY -o IdentitiesOnly=yes}"
[ -n "$LUMEN_TV_HOST" ] || { echo "LUMEN_TV_HOST is not set. Copy .env.example to .env and set it." >&2; exit 1; }
OUT=${LUMEN_BUILD_DIR:-$ROOT/build}
BUILT=$(LUMEN_BUILD_DIR="$OUT" sh "$ROOT/tools/build_native.sh")
IPKS=$(echo "$BUILT" | head -1)
[ "$LUMEN_OVERLAY" = 1 ] && IPKS="$IPKS $(echo "$BUILT" | sed -n 2p)"

for IPK in $IPKS; do
  REMOTE_IPK="/tmp/$(basename "$IPK")"
  echo "Copying $(basename "$IPK") to $LUMEN_TV_HOST..."
  $SSH "$LUMEN_TV_HOST" "cat > $REMOTE_IPK" < "$IPK"
  echo "Installing $(basename "$IPK" | cut -d_ -f1)..."
  $SSH -tt "$LUMEN_TV_HOST" "luna-send -w 60000 -i luna://com.webos.appInstallService/dev/install '{\"id\":\"com.ares.defaultName\",\"ipkUrl\":\"$REMOTE_IPK\",\"subscribe\":true}' | grep -oE '\"state\":\"[^\"]*\"|\"errorText\":\"[^\"]*\"' | uniq; rm -f '$REMOTE_IPK'" | tr -d '\r'
done
if [ -n "$LUMEN_LAUNCH" ]; then $SSH -tt "$LUMEN_TV_HOST" "luna-send -n 1 luna://com.webos.applicationManager/launch '{\"id\":\"com.samrenfrew.lumen.native\"}'" | tr -d '\r'; fi
