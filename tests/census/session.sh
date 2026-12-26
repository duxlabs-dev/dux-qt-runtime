#!/usr/bin/env bash
# Called inside a private dbus-run-session, with a fresh directory as $1.
set -eu
export XDG_RUNTIME_DIR="$1" HOME="$1/home"
export XDG_CONFIG_HOME="$HOME/.config" XDG_CACHE_HOME="$HOME/.cache" XDG_DATA_HOME="$HOME/.local/share"
export DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" PIPEWIRE_RUNTIME_DIR="$1"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK I3SOCK NIRI_SOCKET HYPRLAND_INSTANCE_SIGNATURE SSH_AUTH_SOCK
mkdir -p "$HOME/bin" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_DATA_HOME"
here=$(dirname "$0")
if [[ $2 == shell ]]; then
    mkdir -p "$XDG_CONFIG_HOME/dms"
    touch "$XDG_CONFIG_HOME/dms/.firstlaunch"
    cp "$here/settings.json" "$XDG_CONFIG_HOME/dms/"
fi
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1
export QT_QPA_PLATFORM=wayland LIBGL_ALWAYS_SOFTWARE=1 QT_WAYLAND_DISABLE_WINDOWDECORATION=1
export QSG_RHI_BACKEND=opengl LP_NUM_THREADS=4 DANKCAL_NO_TRAY=1
unset QT_QUICK_BACKEND
ulimit -c 0
pipewire >"$1/pipewire.log" 2>&1 &
pw=$!
sway --unsupported-gpu -c "$here/sway.conf" >"$1/sway.log" 2>&1 &
wm=$!
trap 'kill "$wm" "$pw" 2>/dev/null || true; wait "$wm" "$pw" || true' EXIT
for i in {1..100}; do
    if compgen -G "$1/wayland-*" >/dev/null; then
        for socket in "$1"/wayland-*; do
            if [[ -S $socket ]]; then export WAYLAND_DISPLAY="${socket##*/}"; break 2; fi
        done
    fi
    sleep .05
done
: "${WAYLAND_DISPLAY:?Sway did not start}"
export SWAYSOCK=$(echo "$1"/sway-ipc.*.sock)
python3 "$here/run.py" capture "${@:2}"
