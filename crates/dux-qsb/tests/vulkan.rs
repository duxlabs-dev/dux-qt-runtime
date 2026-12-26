#![cfg(target_os = "linux")]

use wgpu::{util::DeviceExt, *};

#[test]
#[cfg_attr(miri, ignore = "needs a GPU driver")]
fn software_render() {
    let mut desc = InstanceDescriptor::new_without_display_handle();
    desc.backends = Backends::VULKAN;
    let instance = Instance::new(desc);
    let Ok(adapter) = pollster::block_on(
        instance.request_adapter(&RequestAdapterOptions { force_fallback_adapter: true, ..Default::default() }),
    ) else {
        eprintln!("Skipping render test: no software Vulkan adapter");
        return;
    };
    eprintln!("Rendering with {:?}", adapter.get_info().name);
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    for (vertex, fragment) in [
        (include_bytes!("data/612.vert.qsb").as_slice(), include_bytes!("data/612.frag.qsb").as_slice()),
        (include_bytes!("data/basic.vert").as_slice(), include_bytes!("data/sample.frag").as_slice()),
    ] {
        let p = dux_qsb::load(Some(vertex), Some(fragment)).unwrap();
        let shader = |s: String| {
            device.create_shader_module(ShaderModuleDescriptor { label: None, source: ShaderSource::Wgsl(s.into()) })
        };
        let vs = shader(p.vertex.unwrap());
        let fs = shader(p.fragment);
        let format = TextureFormat::Rgba8Unorm;
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: VertexState {
                module: &vs,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: 24,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x2],
                })],
            },
            fragment: Some(FragmentState {
                module: &fs,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let extent = Extent3d { width: 1, height: 1, depth_or_array_layers: 1 };
        let texture = |usage| {
            device.create_texture(&TextureDescriptor {
                label: None,
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage,
                texture_binding_view_dimension: None,
                view_formats: &[],
            })
        };
        let src = texture(TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING);
        let dst = texture(TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC);
        queue.write_texture(src.as_image_copy(), &[200, 120, 80, 240], Default::default(), extent);
        let buffer = |size, usage| {
            device.create_buffer(&BufferDescriptor { size, usage, label: None, mapped_at_creation: false })
        };
        let readback = buffer(256, BufferUsages::COPY_DST | BufferUsages::MAP_READ);
        let ubo = buffer(p.uniform_size.into(), BufferUsages::UNIFORM | BufferUsages::COPY_DST);
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry { binding: 0, resource: ubo.as_entire_binding() },
                BindGroupEntry {
                    binding: p.samplers[0].texture,
                    resource: BindingResource::TextureView(&src.create_view(&Default::default())),
                },
                BindGroupEntry {
                    binding: p.samplers[0].sampler,
                    resource: BindingResource::Sampler(&device.create_sampler(&Default::default())),
                },
            ],
        });
        let vertices = [-1f32, -1., 0., 1., 0., 0., 3., -1., 0., 1., 2., 0., -1., 3., 0., 1., 0., 2.];
        let vb = device.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: &vertices.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>(),
            usage: BufferUsages::VERTEX,
        });
        for (enabled, expected) in [(1u32, [100, 60, 40, 120]), (0, [50, 30, 20, 60])] {
            let mut bytes = vec![0; p.uniform_size as usize];
            for i in [0, 20, 40, 60] {
                bytes[i..i + 4].copy_from_slice(&1f32.to_le_bytes());
            }
            bytes[64..68].copy_from_slice(&0.5f32.to_le_bytes());
            bytes[68..72].copy_from_slice(&enabled.to_le_bytes());
            bytes[96..100].copy_from_slice(&0.25f32.to_le_bytes());
            queue.write_buffer(&ubo, 0, &bytes);
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &dst.create_view(&Default::default()),
                        depth_slice: None,
                        resolve_target: None,
                        ops: Operations { load: LoadOp::Clear(Color::TRANSPARENT), store: StoreOp::Store },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..3, 0..1);
            }
            encoder.copy_texture_to_buffer(
                dst.as_image_copy(),
                TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: TexelCopyBufferLayout { bytes_per_row: Some(256), ..Default::default() },
                },
                extent,
            );
            queue.submit([encoder.finish()]);
            readback.slice(..).map_async(MapMode::Read, |r| r.unwrap());
            device.poll(PollType::wait_indefinitely()).unwrap();
            assert_eq!(&readback.slice(..).get_mapped_range().unwrap()[..4], &expected);
            readback.unmap();
        }
    }
}
