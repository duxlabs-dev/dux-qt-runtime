#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec4 color;
};
layout(binding = 1) uniform sampler2D source;

// Both the picture and the color come premultiplied.
void main() {
    vec4 picture = texture(source, qt_TexCoord0);
    fragColor = vec4(picture.rgb * (1.0 - color.a) + color.rgb * picture.a, picture.a) * qt_Opacity;
}
