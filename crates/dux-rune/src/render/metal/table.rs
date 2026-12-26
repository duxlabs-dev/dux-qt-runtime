// Written by precompile.py: the hashes of the shaders' WGSL, and what is in the library for each pipeline.
pub const SOURCES: &[&str] = &[
    "41ae3bbe77d1ea0c7fb8890bac2059b3",
    "79147f988c72afb4dcbc0e49de2872ba",
    "9c3e3f68641c3f25bbaea964847e4954",
    "a121658aa3dc70a4e5e8f034633c4a06",
    "a5a6437a639898af611a8010b59a304e",
    "c1aac765d9d72fffb0d1d07829982b87",
    "e521989529e574bbf03bf9faf9df978f",
];

#[rustfmt::skip]
pub const FUNCTIONS: &[rune_gpu::BuiltinMetalFunction] = &[
    ("k0034505e92f881d38a1bae623ae214cf", "ma8be62a8d48294b8ed7257fbd2437931::vs", &[], [1, 1, 1], &[]),
    ("k07c4547e3d019c712c3d7a9e7b96f1ce", "m177ec01a15c32c9611bc0801d9dbd612::fs", &[], [1, 1, 1], &[]),
    ("k0a7046084371b4c1c53a356a23d01d4e", "m5c6383b1bdb08ec6563246f4289e61ff::vs_down", &[(0, 2)], [1, 1, 1], &[]),
    ("k1a901b4cbe48c2531c9f3117fd228f82", "m257fa80e1550bcf3662b7d33cae2facf::fs_down", &[(0, 2)], [1, 1, 1], &[]),
    ("k1fa42f5dd77b06d93b6695060e8036ce", "me78cc11ff04790072fc9599a02f5e503::grey", &[(0, 1), (0, 2)], [1, 1, 1], &[]),
    ("k2b7bc51642158133b24b11a4e0b77cd9", "m6051239ebfdd65803688ef878a642a72::vs", &[], [1, 1, 1], &[]),
    ("k2c016cc809fe1bf1a88f416537d08e70", "md9457c0844987ddd19a5f482a5077a1c::stroke", &[], [1, 1, 1], &[]),
    ("k435f21a0ffcceedf5a35c817f48818f0", "mf2160e4c024fa1efc0f382efd17f4a1a::clipped", &[], [1, 1, 1], &[]),
    ("k4e93c60121aa57ef5cd472f419d9655e", "m879df5e3544ecfac40a5e32d6a551368::fs", &[], [1, 1, 1], &[]),
    ("k5850eb86aa7cce1e9afc0e9d5826af93", "m4f148db9e37054cc52188c6d2387bea2::glyph", &[], [1, 1, 1], &[]),
    ("k5928e63461b2298265f9d5bef3ca0488", "m49dcc57d114253aa2b82b0bebb20dbcd::fringed", &[(0, 1), (0, 2)], [1, 1, 1], &[]),
    ("k729c6287a5483d0bc4783ad1e9d0dcc1", "m5a0bd101626ebd2b4accd48cf3489975::shadow", &[], [1, 1, 1], &[]),
    ("k741dc1e1cf4e27521f9190b6106152a1", "m8cefb1786a2a4be67dad94eadb7d217f::fs", &[(0, 1), (0, 2)], [1, 1, 1], &[]),
    ("k75efcf18b15aa266136f6a221ef60a85", "mc1d85983d6321cfd0fc17e363e5604ee::vs", &[(0, 2)], [1, 1, 1], &[]),
    ("k7a23db6d8507b01aae250604e6e5ff10", "md09fe7a10a48115b32b8e76dfddcd5d7::vs", &[], [1, 1, 1], &[]),
    ("k9491b8579f68c75cc16412c099e06567", "m9fcbdeb034285b3d05a57f3bdb936929::fs", &[(0, 1), (0, 2)], [1, 1, 1], &[]),
    ("ka9749fd0c8c84ca71ab9d7a68e01c817", "me99fb298d2a33fdb847851f8a17857ce::picture", &[], [1, 1, 1], &[]),
    ("kc55388e9bf041b49f2682a75b4fda4a0", "m455fd1150a04dbb799b16cf28abea73e::vs", &[], [1, 1, 1], &[]),
    ("kd17081b3202148c614d9ab34f3d33173", "m6d7b364e6a0aaa2a61ec83cdc04ee555::glyph", &[], [1, 1, 1], &[]),
    ("kdd909ddc39b62fa0684b3cb122f899a2", "m3e651c2a564a416bec302e15da90588c::glyph", &[], [1, 1, 1], &[]),
    ("ke831e97c92cd20320c849b411a13bf1b", "m2524b27905960297f0b1584ff98a10f2::fs_plain", &[], [1, 1, 1], &[]),
];
