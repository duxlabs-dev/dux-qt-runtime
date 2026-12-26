#version 440
layout(location=0) in vec2 qt_TexCoord0;
layout(location=0) out vec4 color;
layout(std140,binding=0) uniform buf {mat4 qt_Matrix; float qt_Opacity; bool enabled; float weights[2]; ivec2 offset; mat3 basis;} ubuf;
layout(binding=1) uniform sampler2D source;
void main(){color=texture(source,qt_TexCoord0)*(ubuf.enabled?ubuf.qt_Opacity:ubuf.weights[1]);}
