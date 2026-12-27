Cargo archives can omit the repository licence. These are the exceptions used by
`xtask notices`. Check them when updating the corresponding packages.

- Rune and procwatch share the Rune root LICENSE at 3a5ca6152c.
- Oxc uses the root LICENSE at d9483516f8.
- objc2's LICENSE.md at d7d2fa23ce describes the choices. Include the MIT terms
  with attribution from the crate manifests.
- alloc-stdlib is part of dropbox/rust-alloc-no-stdlib. The sibling alloc-no-stdlib
  ships its BSD licence.
- Apache-2.0 is the standard text distributed with Rust. Use it for packages
  offering that licence without a copy in the archive.
