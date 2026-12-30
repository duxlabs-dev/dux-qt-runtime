# Linux archive

```sh
cargo fetch --locked
rustup component add llvm-tools
cargo xtask archive ./dist --pgo
```

Run from a clean checkout with rootless Podman. The build uses the committed
tree and links against Debian 12 for glibc 2.36 compatibility. It produces
`dux-rune-<revision>-x86_64.tar.xz` with the library, launcher, license texts
and [setup instructions](../packaging/archive/README.txt).

The archive excludes source. For distribution, provide the matching revision,
including vendored dependencies, lockfile and build scripts.

## Library selection

`dux-rune-use` sets `LD_LIBRARY_PATH` for the user's `dms.service` and checks
the result with `dms qs --version`. An embedded library or a copy beside
the host takes precedence. Use `dux-rune-use status` to inspect the current
selection.
