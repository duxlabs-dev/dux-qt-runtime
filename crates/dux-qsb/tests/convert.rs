use dux_qsb::*;
const PACK: &[u8] = include_bytes!("data/612.frag.qsb");
const VERT: &[u8] = include_bytes!("data/612.vert.qsb");
const FRAG: &[u8] = include_bytes!("data/sample.frag");

/// Miri takes seconds for each.
const EVERY: usize = if cfg!(miri) { 211 } else { 1 };

#[test]
fn qt_versions_and_glsl() {
    let fields = uniforms(None, Some(FRAG)).unwrap();
    assert_eq!(fields[2].ty, UniformType::Bool);
    assert_eq!(
        fields[3],
        Uniform { name: "weights".into(), ty: UniformType::Float, offset: 80, array_len: Some(2), array_stride: 16 }
    );
    assert_eq!(fields[4].ty, UniformType::IVec2);
    assert_eq!(fields[5].ty, UniformType::Mat3);
    for (v, f) in [
        (VERT, PACK),
        (include_bytes!("data/64.vert.qsb"), include_bytes!("data/64.frag.qsb")),
        (include_bytes!("data/65.vert.qsb"), include_bytes!("data/65.frag.qsb")),
        (include_bytes!("data/basic.vert"), FRAG),
    ]
    .into_iter()
    .step_by(if cfg!(miri) { 3 } else { 1 })
    {
        let p = load(Some(v), Some(f)).unwrap();
        assert_eq!(uniforms(Some(v), Some(f)).unwrap(), fields);
        assert_eq!((p.matrix_offset, p.opacity_offset, p.uniform_size), (Some(0), Some(64), 176));
        assert!(!p.vertex.unwrap().contains("@location(7)"));
        assert_eq!(p.samplers[0].name, "source");
        assert!(p.fragment.contains("textureSample"));
    }
}
#[test]
fn the_hash_is_of_both_stages() {
    assert_ne!(load(None, None).unwrap().hash, load(Some(VERT), None).unwrap().hash);
}
#[test]
fn damaged() {
    for i in (0..PACK.len()).step_by(EVERY) {
        assert!(load(None, Some(&PACK[..i])).is_err(), "prefix {i}");
    }
    // The first two are of the size: Miri would need gigabytes to track what they ask for.
    for i in [0, 1, 3, 4, 7, 80, 200, PACK.len() - 1].into_iter().skip(if cfg!(miri) { 2 } else { 0 }) {
        let mut data = PACK.to_vec();
        data[i] ^= 128;
        assert!(load(None, Some(&data)).is_err(), "byte {i}");
    }
}
#[test]
fn source_line() {
    let e = load(None, Some(b"#version 450\nvoid main(){\n unknown_call();\n}")).unwrap_err();
    assert!(e.0.contains(":3:"), "{e}");
    let e = load(None, Some(b"#version 440\nlayout(location=0) uniform\nsampler2D s;\nvoid main(){}")).unwrap_err();
    assert!(e.0.contains("line 3: expected sampler binding"), "{e}");
}
#[test]
fn every_bool_of_a_declaration_is_a_condition() {
    let src = b"#version 440
    layout(location=0) out vec4 color;
    layout(std140,binding=0) uniform buf{mat4 qt_Matrix;float qt_Opacity;bool a, b;bool c[2], d;} u;
    void main(){float b=1.0; color=u.a?vec4(b):u.b?vec4(0.5):u.c[1]&&u.d?vec4(0.2):vec4(0);}";
    load(None, Some(src)).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn malformed_payload_with_valid_compression() {
    use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
    use std::io::{Read, Write};
    let mut payload = Vec::new();
    ZlibDecoder::new(&PACK[4..]).read_to_end(&mut payload).unwrap();
    let spv = payload.windows(4).position(|w| w == [3, 2, 35, 7]).unwrap();
    for (pos, value) in
        [(0, 99), (4, 0), (8, u32::MAX), (12, u32::MAX - 1), (spv - 4, u32::MAX - 4), (spv, 0), (spv + 20, 0)]
    {
        let mut data = payload.clone();
        data[pos..pos + 4].copy_from_slice(&value.to_be_bytes());
        let mut encoder = ZlibEncoder::new(PACK[..4].to_vec(), Compression::fast());
        encoder.write_all(&data).unwrap();
        let bad = encoder.finish().unwrap();
        assert!(load(None, Some(&bad)).is_err(), "offset {pos}");
    }
}

#[test]
fn property_types_and_sampler_arguments() {
    use UniformType::*;
    let src = b"#version 450
    layout(std140, binding=0) uniform buf {
        mat4 qt_Matrix; float qt_Opacity; int i; vec2 xy; vec3 xyz;
        vec4 rgba; ivec2 a; ivec3 b; ivec4 c; mat3 m; vec2 points[4];
    } u;
    layout(binding=2) uniform sampler2D imageA;
    layout(binding=3) uniform sampler2D imageB;
    layout(location=0) out vec4 color;
    vec4 readPixel(sampler2D tex,vec2 uv){return texture(tex,uv);}
    void main(){color=readPixel(imageA,u.points[u.i])+readPixel(imageB,u.xy);}";
    let fields = uniforms(None, Some(src)).unwrap();
    assert_eq!(
        fields.iter().map(|f| f.ty.clone()).collect::<Vec<_>>(),
        [Mat4, Float, Int, Vec2, Vec3, Vec4, IVec2, IVec3, IVec4, Mat3, Vec2]
    );
    assert_eq!(fields[10].array_stride, 16);
    let p = load(None, Some(src)).unwrap();
    assert_eq!(
        p.samplers.iter().map(|s| (s.name.as_str(), s.texture, s.sampler)).collect::<Vec<_>>(),
        [("imageA", 2, 502), ("imageB", 3, 503)]
    );
}

fn fragment(body: &str) -> String {
    let src = format!(
        "#version 440
    layout(location=0) in vec2 qt_TexCoord0;
    layout(location=0) out vec4 color;
    layout(std140,binding=0) uniform buf{{mat4 qt_Matrix;float qt_Opacity;float source;}} ubuf;
    layout(binding=1) uniform sampler2D source;
    {body}"
    );
    load(None, Some(src.as_bytes())).unwrap_or_else(|e| panic!("{e}\n{src}")).fragment
}

#[test]
fn a_sampler_is_only_what_its_name_means_there() {
    const BLUR: &str = "vec4 blur(sampler2D tex,vec2 uv);
    vec4 blur(sampler2D tex,vec2 uv){return texture(tex,uv);}";
    let named = |local: &str| {
        fragment(&format!("{BLUR} void main(){{vec4 {local}=blur(source,qt_TexCoord0); color={local};}}"))
            .lines()
            .count()
    };
    assert_eq!(named("tex"), named("other"));
    let hidden = |local: &str| {
        let inner = format!("if(ubuf.qt_Opacity>0.5){{float {local}=0.5; color*={local};}}");
        fragment(&format!("void main(){{color=vec4(1); {inner} color*=texture(source,qt_TexCoord0);}}")).lines().count()
    };
    assert_eq!(hidden("source"), hidden("other"));
    fragment("void main(){color=texture(source,qt_TexCoord0)*ubuf.source;}");
}

#[test]
fn a_function_named_like_a_builtin_takes_a_sampler() {
    fragment(
        "vec4 textureBlur(sampler2D tex,vec2 uv){return texture(tex,uv);}
    void main(){color=textureBlur(source,qt_TexCoord0)+textureLod(source,qt_TexCoord0,0.);}",
    );
}
