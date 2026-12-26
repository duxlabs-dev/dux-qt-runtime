# dux-qsb

Pass the bytes of each stage to `load(vertex, fragment)` and
`uniforms(vertex, fragment)`. Each argument accepts a Qt shader pack, Vulkan
GLSL 440/450, or `None`. The two calls share a process cache keyed by the
length-delimited inputs.

## Pipeline

Both WGSL entry points are `main`. Use group 0 for all resources.

| Slot | Value |
| --- | --- |
| Vertex input 0 | `qt_Vertex`, vec4, item coordinates |
| Vertex input 1 | `qt_MultiTexCoord0`, vec2 |
| Vertex output / fragment input 0 | `qt_TexCoord0`, vec2 |
| Fragment output 0 | Premultiplied RGBA, vec4 |
| Binding 0 | Shared std140 block, allocate `uniform_size` bytes |
| Binding n | Texture for the original combined sampler n, 1 through 499 |
| Binding n + 500 | Its sampler |

The standard SPIR-V variant avoids the extra ordering attribute used for Qt
batching. Custom shaders retain their declared locations and Vulkan clip
coordinates. For an omitted vertex, `program.vertex` is `None`. The renderer
multiplies the position by `qt_Matrix` and passes the UV through. The default
fragment samples `source` at binding 1 and multiplies by `qt_Opacity`.

Use `matrix_offset` and `opacity_offset` for those built-ins. Uniform offsets
and array strides are bytes. Write matrices by column with a 16-byte stride.
Qt's SPIR-V represents block booleans as unsigned integers. This crate treats
those slots as booleans and expects 0 or 1. Supported arrays have one fixed
dimension. Nested structures, storage buffers, row-major matrices and sampler
arrays are outside this interface. The GLSL sampler conversion targets
ordinary sampler2D declarations and helper arguments with literal bindings.

## Format and tests

The reader takes [QShader](https://doc.qt.io/qt-6/qshader.html#SerializedFormatVersion-enum-class)
versions 6, 8 and 9: qCompress around one big-endian stream of version, stage,
binary reflection with UTF-16 strings and keyed shader entries. Names come from
the reflection, even when debug names were stripped, types and layout from the
SPIR-V. The [ShaderEffect documentation](https://doc.qt.io/qt-6/qml-qtquick-shadereffect.html)
describes the input interface.

Fixtures in `tests/data` were baked from the adjacent sources with qsb 6.4.2,
qsb 6.12.1 with `--qsbversion 65`, and qsb 6.12.1 defaults. Vertices use
`-b`. Tests need no Qt installation. Set `DUX_QSB_REF` to the parent of
the three reference repositories for the external corpus test. The wgpu
readback test skips when no fallback Vulkan adapter is available.
