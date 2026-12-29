#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 axis;
    float padding;
    int taps;
    float stride;
    float falloff;
    bool paired;
    bool shadow;
    vec4 tint;
    float threshold;
};
layout(binding = 1) uniform sampler2D source;

vec4 readPixel(vec2 uv) {
    vec4 pixel = texture(source, uv);
    if (padding == 0.0)
        return pixel;
    vec2 edge = min(uv, 1.0 - uv) / max(axis, vec2(0.000001));
    return pixel * clamp(min(edge.x, edge.y) + 0.5, 0.0, 1.0);
}

void main() {
    vec2 uv = qt_TexCoord0 + (2.0 * qt_TexCoord0 - 1.0) * padding * axis;
    vec4 sum = readPixel(uv);
    float total = 1.0;
    float weight = 1.0;
    float ratio = falloff;
    float decay = falloff * falloff;
    for (int i = 1; i <= taps; ++i) {
        weight *= ratio;
        ratio *= decay;
        if (weight == 0.0)
            break;
        float offset = float(i);
        float scale = weight;
        if (paired && i < taps) {
            weight *= ratio;
            ratio *= decay;
            scale += weight;
            offset += weight / scale;
            ++i;
        }
        vec2 delta = axis * stride * offset;
        sum += scale * (readPixel(uv - delta) + readPixel(uv + delta));
        total += 2.0 * scale;
    }
    vec4 pixel = sum / total;
    if (shadow)
        pixel = tint * min(1.0, pixel.a / threshold);
    fragColor = pixel * qt_Opacity;
}
