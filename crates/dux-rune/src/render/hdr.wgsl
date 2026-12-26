// After `quad.wgsl`: videos in HDR, brought to what a screen without it shows. By ITU-R BT.2100 (the curves), BT.2390
// (the shoulder) and BT.2408 (which light is white).

// In candela per square metre, as all light here.
const WHITE: f32 = 203.0;

// From R'G'B' in PQ to light, and back for one channel.
fn pq_light(e: vec3<f32>) -> vec3<f32> {
    let p = pow(e, vec3<f32>(1.0 / 78.84375));
    let q = max(p - 0.8359375, vec3<f32>(0.0)) / (18.8515625 - 18.6875 * p);
    return 10000.0 * pow(q, vec3<f32>(1.0 / 0.1593017578125));
}

fn pq(light: f32) -> f32 {
    let p = pow(light / 10000.0, 0.1593017578125);
    return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 78.84375);
}

// From R'G'B' in HLG to the light of a screen that can do 1000.
fn hlg_light(e: vec3<f32>, luminance: vec3<f32>) -> vec3<f32> {
    let high = (exp((e - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
    let scene = select(high, e * e / 3.0, e <= vec3<f32>(0.5));
    return 1000.0 * scene * pow(dot(scene, luminance), 0.2);
}

// What `light` becomes where `peak` is to be white. The dark half stays as it is.
fn shoulder(light: f32, peak: f32) -> f32 {
    let top = pq(peak);
    let most = pq(WHITE) / top;
    let e = min(pq(light) / top, 1.0);
    let knee = 1.5 * most - 0.5;
    if e <= knee { return min(light, peak); }
    let t = (e - knee) / (1.0 - knee);
    let t2 = t * t;
    let t3 = t2 * t;
    let to = (2.0 * t3 - 3.0 * t2 + 1.0) * knee + (t3 - 2.0 * t2 + t) * (1.0 - knee) + (3.0 * t2 - 2.0 * t3) * most;
    return pq_light(vec3<f32>(to * top)).x;
}

@fragment
fn fs_hdr(in: Out) -> @location(0) vec4<f32> {
    let dev = in.pos.xy;
    if dev.x < in.clip.x || dev.y < in.clip.y || dev.x >= in.clip.z || dev.y >= in.clip.w { return vec4<f32>(0.0); }
    // As `Quad::set_planes` has it.
    let how = in.refs.x >> 4u;
    let y = (textureSampleLevel(image, image_sampler, in.uv, 0.0).r - in.params.z) * in.params.w;
    let grey = select(128.0 / 255.0, 32768.0 / 65535.0, (how & 1u) != 0u);
    let c = textureSampleLevel(chroma, image_sampler, in.uv, 0.0).rg - grey;
    let yuv = y + vec3<f32>(in.border.x * c.y, in.border.y * c.x + in.border.z * c.y, in.border.w * c.x);
    let coded = clamp(yuv, vec3<f32>(0.0), vec3<f32>(1.0));

    let primaries = (how >> 2u) & 3u;
    // Each row is what goes into a channel of BT.709, and how much light the channels are.
    var to = mat3x3<f32>(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0);
    var luminance = vec3<f32>(0.2126, 0.7152, 0.0722);
    if primaries == 1u {
        to = mat3x3<f32>(1.224940, -0.224940, 0.0, -0.042057, 1.042057, 0.0, -0.019638, -0.078636, 1.098274);
        luminance = vec3<f32>(0.2290, 0.6917, 0.0793);
    } else if primaries == 2u {
        to = mat3x3<f32>(
            1.660491, -0.587641, -0.072850, -0.124550, 1.132900, -0.008349, -0.018151, -0.100579, 1.118730
        );
        luminance = vec3<f32>(0.2627, 0.6780, 0.0593);
    }
    var light: vec3<f32>;
    if (how & 2u) == 0u { light = pq_light(coded); } else { light = hlg_light(coded, luminance); }
    // The shoulder goes by the brightest channel, not by the luminance.
    let by = max(light.r, max(light.g, light.b));
    if by > 0.0 { light *= shoulder(by, f32(how >> 4u)) / (by * WHITE); }
    light = clamp(light * to, vec3<f32>(0.0), vec3<f32>(1.0));
    let rgb = select(1.055 * pow(light, vec3<f32>(1.0 / 2.4)) - 0.055, 12.92 * light, light <= vec3<f32>(0.0031308));
    let left = cover(in.local, in.rect, in.radii, in.inv, in.refs.w != 0u) * clipped(dev, in.refs.z);
    return vec4<f32>(rgb, 1.0) * in.fill * left;
}
