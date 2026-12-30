prefix := '/usr/local'
version := `sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1`
lib := 'libdux-qt-runtime.so'
soname := lib + '.0'

release:
	cargo build --release --locked -p dux-qt-runtime

run *ARGS='': release
	target/release/dux-qt-runtime {{ARGS}}

clean:
	cargo clean

# The link in bin is for loaders that don't search /usr/local/lib: apps look beside their own binary first.

# Run `just release` first, then this with sudo.
install:
	install -Dm755 target/release/libdux_qt_runtime.so "{{prefix}}/lib/{{lib}}.{{version}}"
	ln -sfn {{lib}}.{{version}} "{{prefix}}/lib/{{soname}}"
	ln -sfn {{soname}} "{{prefix}}/lib/{{lib}}"
	mkdir -p "{{prefix}}/bin"
	ln -sfn ../lib/{{soname}} "{{prefix}}/bin/{{soname}}"
	install -Dm644 include/dux-qt-runtime/dux_qt_runtime.h "{{prefix}}/include/dux-qt-runtime/dux_qt_runtime.h"
	mkdir -p "{{prefix}}/lib/pkgconfig"
	sed 's|@LIBDIR@|lib|; s|@VERSION@|{{version}}|' dux-qt-runtime.pc.in > "{{prefix}}/lib/pkgconfig/dux-qt-runtime.pc"
