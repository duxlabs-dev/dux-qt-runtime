#!/bin/bash
# inside.sh SOCKET_GLOB DAEMON SETUP CMD... : starts the buses, the daemon and the app
set -eu
socket=$1 daemon=$2 setup=$3
shift 3
config=${@: -1}
run=$XDG_RUNTIME_DIR
sed "s|RUN|$run|" $RIG/bus.conf >$run/bus.conf
sed "s|/bus<|/system-bus<|" $run/bus.conf >$run/system-bus.conf
LD_PRELOAD="$WALK/bin/libwalkfixture.so" dbus-daemon --config-file=$run/bus.conf --fork
LD_PRELOAD="$WALK/bin/libwalkfixture.so" dbus-daemon --config-file=$run/system-bus.conf --fork
[[ -S "$run/bus" && -S "$run/system-bus" ]] || exit 1
export DBUS_SESSION_BUS_ADDRESS=unix:path=$run/bus DBUS_SYSTEM_BUS_ADDRESS=unix:path=$run/system-bus
[ -z "$setup" ] || bash -c "$setup" >$run/setup.log 2>&1
if [[ -n ${LONG_RESTART:-} ]]; then
    [[ "$daemon" == "$WALK/bin/dms debug-srv" ]] || exit 1
    mkfifo "$run/restart.in" "$run/restart.out"
    (
      set -eu
      child=
      while true; do
        if [ -n "$child" ];then
          read -r line < "$run/restart.in"
          [[ "$line" == restart ]] || exit 1
          kill "$child"
          wait "$child" || :
        fi
        "$WALK/bin/dms" debug-srv >>"$run/daemon.log" 2>&1 &
        child=$!
        file="$run/dms-$child.sock"
        for _ in $(seq 200); do [[ -S "$file" ]] && break; sleep .05; done
        [[ -S "$file" ]] || exit 1
        ln -sfn "$file" "$run/current.sock"
        echo ok > "$run/restart.out"
      done
    ) &
    read -r ok < "$run/restart.out"
    found=$run/current.sock
elif [ -n "$daemon" ]; then
if [[ -n ${LONG_SELECTION:-} ]]; then
    mkfifo "$run/entry.in" "$run/entry.out"
    (exec 3<>"$run/entry.in" 4<>"$run/entry.out"
     exec "$WALK/bin/walkselection" <&3 >&4) &
    for _ in $(seq 200); do [[ -S "$run/selection" ]] && break; sleep .05; done
    [[ -S "$run/selection" ]] || exit 1
    WAYLAND_DISPLAY=selection bash -c "exec $daemon" >"$run/daemon.log" 2>&1 &
else
bash -c "exec $daemon" >$run/daemon.log 2>&1 &
fi
for _ in $(seq 200); do compgen -G "$socket" >/dev/null && break; sleep 0.05; done
found=$(compgen -G "$socket" | head -1)
[ -n "$found" ] || { echo "no $socket" >>$run/program.log; exit 1; }
sleep 0.5
fi
export found=${found:-}
export DANKCAL_SOCKET=$found DFILES_SOCKET=$found DMS_SOCKET=$found
export SWAYSOCK=$(compgen -G "$run/sway-ipc.*" | head -1)
mkfifo $run/ipc.in $run/ipc.out
(while true; do while read -r line; do { LD_LIBRARY_PATH=$WALK/lib-${WALK_IPC:-qt} "$WALK/bin/${WALK_IPC:-qt}" ipc --any-display --newest -p "$config" call $line 2>&1 | tail -n 3 | tr '\n' ' '; echo; } >$run/ipc.out; done <$run/ipc.in; done) &
if [[ -n ${LONG_SWAYMSG:-} ]];then export PATH="$HOME/bin:$PATH";fi
if [[ -n ${LONG_ALLOC:-} ]]; then export LD_PRELOAD="$WALK/bin/wearheap.so"; fi
exec "$@" >>$run/program.log 2>&1
