#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float desaturation;
};
layout(binding = 1) uniform sampler2D source;

void main() {
    vec4 pixel = texture(source, qt_TexCoord0);
    float gray = (pixel.r + pixel.g + pixel.b) / 3.0;
    fragColor = vec4(mix(pixel.rgb, vec3(gray), desaturation), pixel.a) * qt_Opacity;
}
