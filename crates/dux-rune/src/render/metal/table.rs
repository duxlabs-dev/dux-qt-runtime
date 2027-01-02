// Written by precompile.py: the hashes of the shaders' WGSL, and what is in the library for each pipeline.
pub const SOURCES: &[&str] = &[
    "259156ff0fbeea4fbbe0bf43700822d6",
    "4cadff5f18955f2cc0e6b6766eb40320",
    "6fe478f9d878123cfa78b0ce193bdee5",
    "79147f988c72afb4dcbc0e49de2872ba",
    "a121658aa3dc70a4e5e8f034633c4a06",
    "a5a6437a639898af611a8010b59a304e",
    "e521989529e574bbf03bf9faf9df978f",
];

#[rustfmt::skip]
pub const FUNCTIONS: &[rune_gpu::BuiltinMetalFunction] = &[
    ("k0034505e92f881d38a1bae623ae214cf", "ma8be62a8d48294b8ed7257fbd2437931::vs", &[], [1, 1, 1], &[]),
    ("k07c4547e3d019c712c3d7a9e7b96f1ce", "m177ec01a15c32c9611bc0801d9dbd612::fs", &[], [1, 1, 1], &[]),
    ("k0a7046084371b4c1c53a356a23d01d4e", "m5c6383b1bdb08ec6563246f4289e61ff::vs_down", &[(0, 2)], [1, 1, 1], &[]),
    ("k1a901b4cbe48c2531c9f3117fd228f82", "m257fa80e1550bcf3662b7d33cae2facf::fs_down", &[(0, 2)], [1, 1, 1], &[]),
    ("k1b6b0493b608e29a94fa17bf1554b969", "m50af6b27846e8aa247bf17786a32d38b::fs", &[(0, 1), (0, 2)], [1, 1, 1], &[]),
    ("k21402dfc0fc56d83dd60b7958b874e32", "m4a9a0849a79ab74d37ecad41486fde3d::fringed", &[(0, 1), (0, 2)], [1, 1, 1], &[]),
    ("k2473f7c572dbebe53fc63d4bd037a585", "me3f8e43799c3abfbf0e7ec06c3bd4bcc::glyph", &[], [1, 1, 1], &[]),
    ("k2b7bc51642158133b24b11a4e0b77cd9", "m6051239ebfdd65803688ef878a642a72::vs", &[], [1, 1, 1], &[]),
    ("k2c016cc809fe1bf1a88f416537d08e70", "md9457c0844987ddd19a5f482a5077a1c::stroke", &[], [1, 1, 1], &[]),
    ("k435f21a0ffcceedf5a35c817f48818f0", "mf2160e4c024fa1efc0f382efd17f4a1a::clipped", &[], [1, 1, 1], &[]),
    ("k4bfbcee1027c182fd2a93a16913b0a31", "md435e9d18046efc8c03d652319ce08c5::fs_plain", &[], [1, 1, 1], &[]),
    ("k4e93c60121aa57ef5cd472f419d9655e", "m879df5e3544ecfac40a5e32d6a551368::fs", &[], [1, 1, 1], &[]),
    ("k729c6287a5483d0bc4783ad1e9d0dcc1", "m5a0bd101626ebd2b4accd48cf3489975::shadow", &[], [1, 1, 1], &[]),
    ("k741dc1e1cf4e27521f9190b6106152a1", "m8cefb1786a2a4be67dad94eadb7d217f::fs", &[(0, 1), (0, 2)], [1, 1, 1], &[]),
    ("k75efcf18b15aa266136f6a221ef60a85", "mc1d85983d6321cfd0fc17e363e5604ee::vs", &[(0, 2)], [1, 1, 1], &[]),
    ("k7ed21da7640fcb6c646a09f844f9b6f6", "ma335dc6b1b1e09f0bdf46f4f41beffcc::grey", &[(0, 1), (0, 2)], [1, 1, 1], &[]),
    ("k89dd469467c2a1df0dc5fd82138258fc", "m07a614f1b6155b833581b31fa825a9d1::glyph", &[], [1, 1, 1], &[]),
    ("ka9749fd0c8c84ca71ab9d7a68e01c817", "me99fb298d2a33fdb847851f8a17857ce::picture", &[], [1, 1, 1], &[]),
    ("kc55388e9bf041b49f2682a75b4fda4a0", "m455fd1150a04dbb799b16cf28abea73e::vs", &[], [1, 1, 1], &[]),
    ("kcb0af3c117013ef197f6c3ac9b351155", "md1e338e9bc8edd17ecc80abe141815a1::vs", &[], [1, 1, 1], &[]),
    ("kdd909ddc39b62fa0684b3cb122f899a2", "m3e651c2a564a416bec302e15da90588c::glyph", &[], [1, 1, 1], &[]),
];
