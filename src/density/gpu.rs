use super::{Grid, HEIGHT, Layer, WIDTH};
use glam::{Vec2, Vec3};
use std::sync::{Arc, Weak};

pub struct Map {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    camera: wgpu::Buffer,
    counts: wgpu::Texture,
    uploaded: Weak<Grid>,
}

// Four vec4s, matching View in map.wgsl.
fn view(layer: &Layer) -> [[f32; 4]; 4] {
    let camera = &layer.camera;
    let (s, c) = camera.yaw.sin_cos();
    let (p, q) = camera.pitch.sin_cos();
    let forward = -Vec3::new(s * q, p, c * q);
    let right = Vec3::new(c, 0., -s);
    let eye = Vec3::from(camera.target) - forward * camera.distance;
    let half = Vec2::new(layer.width as f32, layer.height as f32) * 0.5;
    [
        eye.extend(layer.grid.total as f32).to_array(),
        right.extend(half.x).to_array(),
        right.cross(forward).extend(half.y).to_array(),
        forward.extend(half.min_element() * 2.45).to_array(),
    ]
}

impl Map {
    pub fn new(device: &wgpu::Device) -> Self {
        let label = Some("density map");
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label,
            source: wgpu::ShaderSource::Wgsl(include_str!("map.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label,
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("screen"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 4,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("heat"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let camera = device.create_buffer(&wgpu::BufferDescriptor {
            label,
            size: size_of::<[[f32; 4]; 4]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let counts = device.create_texture(&wgpu::TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width: WIDTH as u32,
                height: HEIGHT as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: HEIGHT.ilog2() + 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &counts.create_view(&Default::default()),
                    ),
                },
            ],
        });
        Self {
            pipeline,
            group,
            camera,
            counts,
            uploaded: Weak::new(),
        }
    }

    pub fn prepare(&mut self, _device: &wgpu::Device, queue: &wgpu::Queue, layer: &Layer) {
        queue.write_buffer(&self.camera, 0, bytemuck::bytes_of(&view(layer)));
        let grid = Arc::downgrade(&layer.grid);
        if self.uploaded.ptr_eq(&grid) {
            return;
        }
        for (level, cells) in layer.grid.levels.iter().enumerate() {
            let width = (WIDTH >> level) as u32;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    mip_level: level as u32,
                    ..self.counts.as_image_copy()
                },
                bytemuck::cast_slice(cells),
                wgpu::TexelCopyBufferLayout {
                    bytes_per_row: Some(width * 4),
                    ..Default::default()
                },
                wgpu::Extent3d {
                    width,
                    height: (HEIGHT >> level) as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.uploaded = grid;
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..3, 0..1);
    }
}
