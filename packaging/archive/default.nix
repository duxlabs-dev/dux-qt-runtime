# The shell of nixpkgs with the library of this folder. `runtime` is the library alone, for the shell's own flake.
{ pkgs ? import <nixpkgs> { }, shell ? pkgs.dux-shell }:
let
  libraries = pkgs.lib.makeLibraryPath [
    pkgs.stdenv.cc.cc.lib pkgs.vulkan-loader pkgs.wayland pkgs.libxcb pkgs.libxkbcommon pkgs.fontconfig pkgs.pam
    pkgs.gst_all_1.gstreamer pkgs.gst_all_1.gst-plugins-base
  ];
  tools = pkgs.lib.makeBinPath [ pkgs.coreutils pkgs.util-linux pkgs.dbus ];
  runtime = pkgs.runCommand "dux-qt-runtime" { nativeBuildInputs = [ pkgs.makeWrapper pkgs.patchelf ]; } ''
    install -Dm755 -t "$out/bin" ${../bin}/dux-qt-runtime ${../bin}/dux-rune-try
    install -Dm644 -t "$out/lib" ${../lib/dux-qt-runtime}/libdux-qt-runtime.so.0
    cp -r ${../share} "$out/share"
    patchelf --set-interpreter "$(cat ${pkgs.stdenv.cc}/nix-support/dynamic-linker)" "$out/bin/dux-qt-runtime"
    patchelf --set-rpath "${libraries}" "$out/bin/dux-qt-runtime" "$out/lib/libdux-qt-runtime.so.0"
    patchShebangs "$out/bin"
    wrapProgram "$out/bin/dux-rune-try" --prefix PATH : "${tools}"
  '';
in
pkgs.runCommand "dux-shell-with-rune" { meta.mainProgram = "dms"; passthru = { inherit runtime; }; } ''
  cp -r ${shell} "$out"
  chmod -R u+w "$out"
  grep -rlIZF ${shell} "$out" | xargs -0 --no-run-if-empty sed -i "s|${shell}|$out|g"
  test -L "$out/libexec/libdux-qt-runtime.so.0"
  ln -sf ${runtime}/lib/libdux-qt-runtime.so.0 "$out/libexec/libdux-qt-runtime.so.0"
''
