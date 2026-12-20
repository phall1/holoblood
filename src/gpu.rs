//! Shared offscreen scene, bloom pyramid and final Rune/PNG composite.
use crate::scene::{Scene, Vertex};
use anyhow::{Context, Result, ensure};
use wgpu::{TextureFormat, TextureView};

const HDR: TextureFormat = TextureFormat::Rgba16Float;
const OUTPUT: TextureFormat = TextureFormat::Rgba8UnormSrgb;
const LEVELS: usize = 4;

pub struct Painter {
    density: Option<crate::density::gpu::Map>,
    simulation: Option<crate::compute::Simulation>,
    geometry: wgpu::RenderPipeline,
    reduce: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    frame: Option<Frame>,
    vertices: Option<wgpu::Buffer>,
}

struct Frame {
    size: [u32; 2],
    samples: TextureView,
    scene: TextureView,
    pyramid: Vec<(TextureView, wgpu::BindGroup)>,
    composite: wgpu::BindGroup,
}

fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    fragment: &'static str,
    format: TextureFormat,
) -> wgpu::RenderPipeline {
    let geometry = fragment == "ink";
    let layout = Some(wgpu::VertexBufferLayout {
        array_stride: size_of::<Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if geometry { "geometry" } else { "screen" }),
            buffers: if geometry {
                std::slice::from_ref(&layout)
            } else {
                &[]
            },
            compilation_options: Default::default(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: if geometry { 4 } else { 1 },
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: geometry.then_some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

fn hdr_view(device: &wgpu::Device, size: wgpu::Extent3d, samples: u32) -> TextureView {
    let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    if samples == 1 {
        usage |= wgpu::TextureUsages::TEXTURE_BINDING;
    }
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("holorune HDR"),
            size,
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: HDR,
            usage,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    sampler: &wgpu::Sampler,
    views: &[&TextureView],
) -> wgpu::BindGroup {
    let mut entries = vec![wgpu::BindGroupEntry {
        binding: 0,
        resource: wgpu::BindingResource::Sampler(sampler),
    }];
    entries.extend(
        views
            .iter()
            .enumerate()
            .map(|(i, view)| wgpu::BindGroupEntry {
                binding: i as u32 + 1,
                resource: wgpu::BindingResource::TextureView(view),
            }),
    );
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("holorune inputs"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

fn begin<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &TextureView,
    resolve_target: Option<&TextureView>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("holorune"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: if resolve_target.is_some() {
                    wgpu::StoreOp::Discard
                } else {
                    wgpu::StoreOp::Store
                },
            },
        })],
        ..Default::default()
    })
}

impl Painter {
    pub fn new(device: &wgpu::Device, format: TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("holorune"),
            source: wgpu::ShaderSource::Wgsl(include_str!("gpu/paint.wgsl").into()),
        });
        let output = if format.is_srgb() {
            "linear_output"
        } else {
            "encoded_output"
        };
        Self {
            geometry: pipeline(device, &shader, "ink", HDR),
            reduce: pipeline(device, &shader, "reduce", HDR),
            composite: pipeline(device, &shader, output, format),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            frame: None,
            vertices: None,
            simulation: None,
            density: None,
        }
    }

    fn allocate(&self, device: &wgpu::Device, width: u32, height: u32) -> Frame {
        let mut size = extent(width, height);
        let samples = hdr_view(device, size, 4);
        let scene = hdr_view(device, size, 1);
        let mut pyramid = Vec::with_capacity(LEVELS);
        for _ in 0..LEVELS {
            size.width = size.width.div_ceil(2);
            size.height = size.height.div_ceil(2);
            let input = pyramid.last().map_or(&scene, |(view, _)| view);
            let group = bind(device, &self.reduce, &self.sampler, &[input]);
            pyramid.push((hdr_view(device, size, 1), group));
        }
        let mut views = vec![&scene];
        views.extend(pyramid.iter().map(|(view, _)| view));
        let composite = bind(device, &self.composite, &self.sampler, &views);
        Frame {
            size: [width, height],
            samples,
            scene,
            pyramid,
            composite,
        }
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        width: u32,
        height: u32,
    ) {
        if width == 0 || height == 0 {
            self.frame = None;
            return;
        }
        if self
            .frame
            .as_ref()
            .is_none_or(|f| f.size != [width, height])
        {
            self.frame = Some(self.allocate(device, width, height));
        }
        self.prepare_layers(device, queue, encoder, scene);
        let frame = self.frame.as_ref().unwrap();
        {
            let mut pass = begin(encoder, &frame.samples, Some(&frame.scene));
            if let Some(map) = &self.density {
                map.draw(&mut pass);
            }
            pass.set_pipeline(&self.geometry);
            if !scene.clouds.is_empty() {
                self.simulation.as_ref().unwrap().draw(&mut pass);
            }
            if !scene.vertices.is_empty() {
                let bytes = bytemuck::cast_slice(&scene.vertices);
                let size = bytes.len() as u64;
                if self.vertices.as_ref().is_none_or(|b| b.size() < size) {
                    self.vertices = Some(
                        device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("holorune vertices"),
                            size: size
                                .next_power_of_two()
                                .min(device.limits().max_buffer_size),
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        }),
                    );
                }
                let buffer = self.vertices.as_ref().unwrap();
                queue.write_buffer(buffer, 0, bytes);
                pass.set_vertex_buffer(0, buffer.slice(..size));
                pass.draw(0..scene.vertices.len() as u32, 0..1);
            }
        }
        Self::bloom(frame, encoder, &self.reduce);
    }

    fn prepare_layers(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
    ) {
        if let Some(layer) = &scene.density {
            self.density
                .get_or_insert_with(|| crate::density::gpu::Map::new(device))
                .prepare(device, queue, layer);
        } else {
            self.density = None;
        }
        if !scene.clouds.is_empty() {
            self.simulation
                .get_or_insert_with(|| crate::compute::Simulation::new(device))
                .prepare(device, queue, encoder, &scene.clouds);
        }
    }

    fn bloom(frame: &Frame, encoder: &mut wgpu::CommandEncoder, reduce: &wgpu::RenderPipeline) {
        for (view, group) in &frame.pyramid {
            let mut pass = begin(encoder, view, None);
            pass.set_pipeline(reduce);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, rect: [f32; 4], target: [u32; 2]) {
        let Some(frame) = &self.frame else { return };
        let [x, y, w, h] = rect;
        if w <= 0. || h <= 0. || target.contains(&0) {
            return;
        }
        pass.set_viewport(x, y, w, h, 0., 1.);
        pass.set_pipeline(&self.composite);
        pass.set_bind_group(0, &frame.composite, &[]);
        pass.draw(0..3, 0..1);
        pass.set_viewport(0., 0., target[0] as f32, target[1] as f32, 0., 1.);
    }
}

/// Opaque, tightly packed, top-down sRGB RGBA8.
pub fn render(scene: &Scene, width: u32, height: u32) -> Result<Vec<u8>> {
    ensure!(width > 0 && height > 0, "empty render target");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
        .context("request headless GPU")?;
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))
        .context("create headless device")?;
    let limits = device.limits();
    ensure!(
        width.max(height) <= limits.max_texture_dimension_2d,
        "render exceeds GPU texture limit"
    );
    let stride = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let bytes = u64::from(stride) * u64::from(height);
    ensure!(
        bytes <= limits.max_buffer_size
            && size_of_val(scene.vertices.as_slice()) as u64 <= limits.max_buffer_size,
        "render exceeds GPU buffer limit"
    );
    let size = extent(width, height);
    let output = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("holorune output"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OUTPUT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("holorune readback"),
        size: bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut painter = Painter::new(&device, OUTPUT);
    let mut encoder = device.create_command_encoder(&Default::default());
    painter.prepare(&device, &queue, &mut encoder, scene, width, height);
    {
        let view = output.create_view(&Default::default());
        let mut pass = begin(&mut encoder, &view, None);
        painter.draw(
            &mut pass,
            [0., 0., width as f32, height as f32],
            [width, height],
        );
    }
    encoder.copy_texture_to_buffer(
        output.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: None,
            },
        },
        size,
    );
    queue.submit([encoder.finish()]);
    let (send, recv) = std::sync::mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = send.send(r);
    });
    device.poll(wgpu::PollType::wait_indefinitely())?;
    recv.recv()??;
    let mapped = readback.slice(..).get_mapped_range()?;
    let mut rgba = Vec::with_capacity((4 * width * height) as usize);
    for row in mapped.chunks_exact(stride as usize) {
        rgba.extend_from_slice(&row[..(4 * width) as usize]);
    }
    drop(mapped);
    readback.unmap();
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_extent_is_rejected_before_gpu_initialization() {
        let scene = Scene::default();
        assert!(render(&scene, 0, 128).is_err());
        assert!(render(&scene, 128, 0).is_err());
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn odd_width_readback_has_top_down_geometry_and_glow() -> Result<()> {
        let scene = Scene {
            vertices: [[-0.25, 0.25, 0.5], [0.25, 0.25, 0.5], [0., 0.75, 0.5]]
                .map(|pos| Vertex {
                    pos,
                    color: [1., 0., 0., 1.],
                })
                .to_vec(),
            ..Scene::default()
        };
        let pixels = render(&scene, 129, 128)?;
        assert_eq!(pixels.len(), 129 * 128 * 4);
        assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        let red = |x: usize, y: usize| pixels[(y * 129 + x) * 4];
        assert!(red(64, 32) > 210);
        assert!(red(64, 50) > red(64, 96) + 25);
        Ok(())
    }
}
