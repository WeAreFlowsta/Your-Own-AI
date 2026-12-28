#!/usr/bin/env bash
# A true first launch by hand: the e2e build of the app in an EMPTY scratch
# home, so the welcome wizard shows (no model installed) and nothing in the
# person's own profile, models or identity is touched. Downloads are REAL
# here (no block switch). Keep the scratch home between relaunches while a
# download is in flight; check for finished files before deleting it.
#   npm run walkthrough                # scratch home: e2e/walkthrough-home
#   WALK_HOME=/some/dir npm run walkthrough
#   WALK_FRESH=1 npm run walkthrough   # empty the scratch home first, so the
#       wizard shows again (a model downloaded in an earlier walk skips it);
#       this deletes what that walk downloaded
#   YOAI_TEST_PRETEND_RAM_GB=16 YOAI_TEST_PRETEND_VRAM_GB=8 YOAI_TEST_PRETEND_FREE_GB=100 npm run walkthrough
#       recommends as on a computer with 16 GB of memory and an 8 GB
#       graphics card (the welcome step then offers a second model, for
#       agent work, when the models drive has room, which FREE pretends);
#       models still load on the real hardware and downloads still need
#       real room
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
APP="$HERE/../src-tauri/target/debug/your-own-ai"
[ -x "$APP" ] || { echo "no e2e build at $APP - run: npm run e2e:build"; exit 1; }
pgrep -x your-own-ai >/dev/null && { echo "an app instance is already running (pgrep -x your-own-ai) - close it first"; exit 1; }
# The desktop's dark or light setting lives in the person's own settings
# store, which the scratch home does not have: read it first and hand it to
# the app, so the wizard shows as it would on this desktop.
DARK=""
case "$(gsettings get org.gnome.desktop.interface color-scheme 2>/dev/null || true)" in *prefer-dark*) DARK=1;; esac
THEME="$(gsettings get org.gnome.desktop.interface gtk-theme 2>/dev/null | tr -d "'" || true)"
case "$THEME" in *-dark*|*-Dark*) DARK=1;; *) THEME="Adwaita:dark";; esac
export HOME="${WALK_HOME:-$HERE/walkthrough-home}"
export XDG_CONFIG_HOME="$HOME/.config" XDG_DATA_HOME="$HOME/.local/share" XDG_CACHE_HOME="$HOME/.cache"
if [ -n "${WALK_FRESH:-}" ] && [ -d "$HOME" ]; then
  # Only ever a scratch home this script made: it carries the marker below.
  [ -f "$HOME/.yoai-walkthrough-home" ] || { echo "not emptying $HOME: it was not made by this script"; exit 1; }
  rm -rf "$HOME"
fi
mkdir -p "$HOME"
: > "$HOME/.yoai-walkthrough-home"
if [ -n "$(find "$HOME" -name '*.gguf' -print -quit 2>/dev/null)" ]; then
  echo "this scratch home already holds a model, so the wizard will not show: start with WALK_FRESH=1 to empty it first"
fi
if [ -n "$DARK" ]; then
  mkdir -p "$XDG_CONFIG_HOME/gtk-3.0"
  printf '[Settings]\ngtk-application-prefer-dark-theme=1\n' > "$XDG_CONFIG_HOME/gtk-3.0/settings.ini"
  export GTK_THEME="${GTK_THEME:-$THEME}"
fi
echo "scratch home: $HOME (downloads land here, for real)"
exec "$APP"
