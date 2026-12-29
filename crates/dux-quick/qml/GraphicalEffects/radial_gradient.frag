#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    bool masked;
    vec2 extent;
    vec2 offset;
    vec2 radii;
    float radians;
};
layout(binding = 1) uniform sampler2D source;
layout(binding = 2) uniform sampler2D colors;

void main() {
    vec2 p = qt_TexCoord0 - 0.5 - offset / extent;
    float c = cos(radians);
    float s = sin(radians);
    vec2 local = mat2(c, -s, s, c) * p;
    float position = length(local * extent / max(abs(radii), vec2(0.0001)));
    float alpha = masked ? texture(source, qt_TexCoord0).a : 1.0;
    fragColor = texture(colors, vec2(0.5, position)) * (alpha * qt_Opacity);
}
