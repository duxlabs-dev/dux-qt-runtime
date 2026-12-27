#!/bin/bash
# setup.sh: fills WALK_DIR with copies of the apps, both runtimes and the daemons. Again after a build, for the new runtime.
set -eu
cd "$(dirname "$0")"
root=${DUX_ROOT:-$HOME/dux-rune}
walk=${WALK_DIR:-/tmp/dux-walk}
apps=${WALK_APPS:-$root/ref}
daemons=${WALK_DAEMONS:-$root/ref/services-oracle/go}
qt=${APP_QT:-$root/ref/plugins-oracle/build/src/dux-qt-runtime}
qt_lib=${APP_QT_LIB:-$(dirname "$qt")/libdux-qt-runtime.so.0}
ours=${WALK_OURS:-../../target/release/dux-qt-runtime}
mkdir -p "$walk"/{bin/quiet,lib-qt,lib-ours,runs,out,src,shelldata}

put() { cp -L "$1" "$2.new" && mv "$2.new" "$2"; }
if [ "${1:-}" != --ours-only ]; then
  put "$qt" "$walk/bin/qt"
  put "$qt_lib" "$walk/lib-qt/libdux-qt-runtime.so.0"
fi
put "$ours" "$walk/bin/ours"
for d in dfiles dcal dms; do put "$daemons/$d" "$walk/bin/$d"; done

for tool in systemctl loginctl shutdown poweroff reboot halt pkill killall; do
  printf '#!/bin/sh\necho "not run: %s $*" >&2\nexit 1\n' $tool >"$walk/bin/quiet/$tool"
  chmod +x "$walk/bin/quiet/$tool"
done
# Would start a program of this machine.
for tool in xdg-open gio firefox google-chrome chromium; do
  printf '#!/bin/sh\necho "not opened: %s $*" >&2\n' $tool >"$walk/bin/quiet/$tool"
  chmod +x "$walk/bin/quiet/$tool"
done
# All shared data but the desktop entries of this machine.
for d in egl fonts glib-2.0 glvnd icons mime vulkan; do ln -sfn /usr/share/$d "$walk/shelldata/$d"; done

copy() {
  [ ! -e "$walk/src/$1" ] || return 0
  cp -r "$2/quickshell" "$walk/src/$1"
  if [ ! -d "$walk/src/$1/DCommon/Common" ]; then
    # A link that leads nowhere from the copy.
    [ ! -L "$walk/src/$1/DCommon" ] || unlink "$walk/src/$1/DCommon"
    cp -rT "$apps/dux-qml-common/DCommon" "$walk/src/$1/DCommon"
  fi
  python3 inject.py "$walk/src/$1"
}
copy files "${WALK_FILES:-$apps/dux-files-recursive}"
copy calendar "${WALK_CALENDAR:-$apps/dux-calendar}"
copy shell "${WALK_SHELL:-$apps/dux-shell}"
# Qt lists the apps in another order each time.
sed -i 's/= DesktopEntries.applications.values;/= Array.from(DesktopEntries.applications.values).sort((a, b) => a.name < b.name ? -1 : 1);/' "$walk/src/shell/Services/AppSearchService.qml"

PATH=$PATH:$HOME/.cargo/bin nice -n 10 cargo build --release -j4 --locked --manifest-path driver/Cargo.toml --target-dir "$walk/driver"
for tool in walkdrive walktouch walkselection walkguard libwalkfixture.so; do put "$walk/driver/release/$tool" "$walk/bin/$tool"; done

# The heap probe is loaded only by the two runtimes in scripted runs.
PATH=$PATH:$HOME/.cargo/bin rustc --edition 2024 --crate-type cdylib -O driver/heap.rs -o "$walk/bin/wearheap.so.new"
mv "$walk/bin/wearheap.so.new" "$walk/bin/wearheap.so"
put ../soak/services.py "$walk/bin/services.py"
put ../../crates/dux-services/tests/fixtures/pam-password.sh "$walk/bin/pam-password.sh"

# A dedicated walk copy can have a private login service, as in wire/prepare.rs.
if [[ ${WALK_TEST_LOGIN:-} == 1 ]]; then
    pam=$walk/src/shell/assets/pam
    [[ $(realpath "$pam") == "$(realpath "$walk")/src/shell/assets/pam" ]] || exit 1
    for service in "$pam"/*; do
        [[ -f "$service" && ! -L "$service" ]] || exit 1
        printf 'auth required pam_deny.so\n' >"$service"
    done
    printf 'auth required pam_exec.so quiet expose_authtok %s\n' "$walk/bin/pam-password.sh" >"$pam/login"
fi
