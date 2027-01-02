{
  description = "Qt-less runtime for Quickshell configs";
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # The apps make `nixpkgs` follow theirs, whose Rust can be too old for this workspace.
    rust.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs, rust }:
    let
      systems = [ "aarch64-linux" "x86_64-linux" ];
      rustPlatformFor = pkgs: pkgs.makeRustPlatform {
        inherit (rust.legacyPackages.${pkgs.stdenv.hostPlatform.system}) cargo rustc;
      };
      runtime = pkgs: (rustPlatformFor pkgs).buildRustPackage {
        pname = "dux-qt-runtime";
        version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
        DUX_GIT_REVISION = self.rev or "dirty";
        src = self;
        cargoLock = {
          lockFile = ./Cargo.lock;
          # Of rev beb8cb3be6710e271507efa19dd111f0c9cb636f. A test in xtask compares it with Cargo.lock.
          outputHashes."rune-core-0.0.1" = "sha256-vC9r/vsCHLmiv+F2eLW0iqDJ8v8OO/zZJb7SYoXbbJA=";
        };
        cargoBuildFlags = [ "-p" "dux-qt-runtime" ];
        nativeBuildInputs = [ pkgs.makeWrapper pkgs.patchelf ];
        # The workspace tests use a private compositor and test services.
        doCheck = false;
        installPhase = ''
          runHook preInstall
          build=target/${pkgs.stdenv.hostPlatform.rust.rustcTarget}/release
          install -Dm755 "$build/dux-qt-runtime" "$out/bin/dux-qt-runtime"
          install -Dm755 packaging/dux-rune-try "$out/bin/dux-rune-try"
          install -Dm644 "$build/libdux_qt_runtime.so" "$out/lib/libdux-qt-runtime.so.0"
          ln -s libdux-qt-runtime.so.0 "$out/lib/libdux-qt-runtime.so"
          mkdir -p "$out/lib/pkgconfig"
          substitute dux-qt-runtime.pc.in "$out/lib/pkgconfig/dux-qt-runtime.pc" \
            --replace-fail @LIBDIR@ lib \
            --replace-fail @VERSION@ "$version"
          install -Dm644 include/dux-qt-runtime/dux_qt_runtime.h "$out/include/dux-qt-runtime/dux_qt_runtime.h"
          install -Dm644 -t "$out/share/dux-qt-runtime" LICENSE LICENSE-GPL docs/INSTALL.md
          cargo run --locked --offline -p xtask -- notices "$out/share/dux-qt-runtime"
          install -Dm644 -t "$out/share/dux-qt-runtime/rune-a11y" vendor/rune-a11y/{LICENSE,THIRD_PARTY_NOTICES.md}
          runHook postInstall
        '';
        postFixup = ''
          for file in "$out/lib/libdux-qt-runtime.so.0" "$out/bin/dux-qt-runtime"; do
            patchelf --add-rpath "${pkgs.lib.makeLibraryPath [
              pkgs.vulkan-loader pkgs.wayland pkgs.libxcb pkgs.libxkbcommon pkgs.fontconfig
              pkgs.pam pkgs.gst_all_1.gstreamer pkgs.gst_all_1.gst-plugins-base
            ]}" "$file"
          done
          wrapProgram "$out/bin/dux-rune-try" --prefix PATH : "${pkgs.lib.makeBinPath [
            pkgs.coreutils pkgs.util-linux pkgs.dbus
          ]}"
        '';
        meta = {
          mainProgram = "dux-qt-runtime";
          platforms = systems;
          license = pkgs.lib.licenses.lgpl3Only;
        };
      };
      packagesFor = pkgs:
        let package = runtime pkgs;
        in {
          dux-qt-runtime = package;
          dux-qt-base = package;
        };
    in {
      packages = nixpkgs.lib.genAttrs systems (system:
        let packages = packagesFor nixpkgs.legacyPackages.${system};
        in packages // { default = packages.dux-qt-runtime; });
      # Pass the same package to compile the sources and to run the app.
      lib.compileQml = { pkgs, config, runtime ? self.packages.${pkgs.stdenv.hostPlatform.system}.dux-qt-runtime }:
        pkgs.runCommand "dux-qml-cache" {} ''
          "${runtime}/bin/dux-qt-runtime" --compile "${config}" -o "$out"
        '';
      overlays.default = final: _: packagesFor final;
    };
}
