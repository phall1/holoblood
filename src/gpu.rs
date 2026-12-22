//! Shared offscreen scene, optional bloom pyramid and final Rune/PNG composite.
use crate::scene::{Scene, Vertex};
use wgpu::{TextureFormat, TextureView};

mod headless;
pub use headless::{Headless, render};

const HDR: TextureFormat = TextureFormat::Rgba16Float;
const DEPTH: TextureFormat = TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const OUTPUT: TextureFormat = TextureFormat::Rgba8UnormSrgb;
const LEVELS: usize = 4;

pub struct Painter {
    earth: crate::earth::Painter,
    density: Option<crate::density::gpu::Map>,
    simulation: Option<crate::compute::Simulation>,
    opaque: wgpu::RenderPipeline,
    transparent: wgpu::RenderPipeline,
    style: wgpu::Buffer,
    reduce: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    frame: Option<Frame>,
    vertices: Option<wgpu::Buffer>,
}

struct Frame {
    size: [u32; 2],
    samples: TextureView,
    depth: TextureView,
    scene: TextureView,
    pyramid: Vec<(TextureView, wgpu::BindGroup)>,
    composite: wgpu::BindGroup,
}

fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    fragment: &'static str,
    format: TextureFormat,
    depth_write: Option<bool>,
) -> wgpu::RenderPipeline {
    let geometry = depth_write.is_some();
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
        depth_stencil: depth_write.map(|write| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(write),
            // Frame::project and cloud.wgsl both emit z/(1+z), near to far.
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: if geometry { SAMPLES } else { 1 },
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: (depth_write == Some(false)).then_some(wgpu::BlendState::ALPHA_BLENDING),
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

fn attachment(
    device: &wgpu::Device,
    size: wgpu::Extent3d,
    samples: u32,
    format: TextureFormat,
) -> TextureView {
    let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    if samples == 1 {
        usage |= wgpu::TextureUsages::TEXTURE_BINDING;
    }
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("holorune attachment"),
            size,
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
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
    style: Option<&wgpu::Buffer>,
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
    if let Some(style) = style {
        entries.push(wgpu::BindGroupEntry {
            binding: 6,
            resource: style.as_entire_binding(),
        });
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("holorune inputs"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

fn begin<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &TextureView,
    geometry: Option<&Frame>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("holorune"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: geometry.map(|f| &f.scene),
            ops: wgpu::Operations {
                load: if geometry.is_some() {
                    wgpu::LoadOp::Load
                } else {
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                },
                store: if geometry.is_some() {
                    wgpu::StoreOp::Discard
                } else {
                    wgpu::StoreOp::Store
                },
            },
        })],
        depth_stencil_attachment: geometry.map(|f| wgpu::RenderPassDepthStencilAttachment {
            view: &f.depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.),
                store: wgpu::StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

// Keep the scene's back-to-front order within the transparent batch, including
// triangles whose opacity varies across the face. Pure batches need no copy.
fn batches(vertices: &[Vertex]) -> (std::borrow::Cow<'_, [Vertex]>, u32) {
    let triangles = vertices.as_chunks::<3>().0;
    let opaque = |t: &&[Vertex; 3]| t.iter().all(|v| v.color[3] == 1.);
    let count = triangles.iter().filter(opaque).count();
    let split = (3 * count) as u32;
    if count == 0 || count == triangles.len() {
        return (vertices.into(), split);
    }
    let mut ordered = Vec::with_capacity(vertices.len());
    ordered.extend(triangles.iter().filter(opaque).flatten().copied());
    ordered.extend(triangles.iter().filter(|t| !opaque(t)).flatten().copied());
    (ordered.into(), split)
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
            earth: crate::earth::Painter::new(device, HDR),
            opaque: pipeline(device, &shader, "ink", HDR, Some(true)),
            transparent: pipeline(device, &shader, "ink", HDR, Some(false)),
            reduce: pipeline(device, &shader, "reduce", HDR, None),
            composite: pipeline(device, &shader, output, format, None),
            style: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("holorune composite style"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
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

    fn allocate(&self, device: &wgpu::Device, width: u32, height: u32, levels: usize) -> Frame {
        let mut size = extent(width, height);
        let samples = attachment(device, size, SAMPLES, HDR);
        let depth = attachment(device, size, SAMPLES, DEPTH);
        let scene = attachment(device, size, 1, HDR);
        let mut pyramid = Vec::with_capacity(levels);
        for _ in 0..levels {
            size.width = size.width.div_ceil(2);
            size.height = size.height.div_ceil(2);
            let input = pyramid.last().map_or(&scene, |(view, _)| view);
            let group = bind(device, &self.reduce, &self.sampler, &[input], None);
            pyramid.push((attachment(device, size, 1, HDR), group));
        }
        let mut views = vec![&scene];
        views.extend(pyramid.iter().map(|(view, _)| view));
        // Bind the scene to unused slots when the shader skips bloom.
        views.resize(1 + LEVELS, &scene);
        let composite = bind(
            device,
            &self.composite,
            &self.sampler,
            &views,
            Some(&self.style),
        );
        Frame {
            size: [width, height],
            samples,
            depth,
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
        let bloom = scene.style.bloom.max(0.);
        let levels = if bloom > 0. { LEVELS } else { 0 };
        if self
            .frame
            .as_ref()
            .is_none_or(|f| f.size != [width, height] || f.pyramid.len() != levels)
        {
            // Release the old MSAA and bloom textures before allocating the new size.
            self.frame = None;
            self.frame = Some(self.allocate(device, width, height, levels));
        }
        let [r, g, b] = scene.style.background;
        queue.write_buffer(&self.style, 0, bytemuck::bytes_of(&[r, g, b, bloom]));
        self.earth.prepare(device, queue, scene, width, height);
        self.prepare_layers(device, queue, encoder, scene);
        let split = self.upload(device, queue, &scene.vertices);
        let frame = self.frame.as_ref().unwrap();
        {
            let mut pass = begin(encoder, &frame.samples, None);
            self.earth.draw(&mut pass);
            if let Some(map) = &self.density {
                map.draw(&mut pass);
            }
        }
        {
            let mut pass = begin(encoder, &frame.samples, Some(frame));
            let end = scene.vertices.len() as u32;
            if split > 0 {
                pass.set_vertex_buffer(0, self.vertices.as_ref().unwrap().slice(..));
                pass.set_pipeline(&self.opaque);
                pass.draw(0..split, 0..1);
            }
            pass.set_pipeline(&self.transparent);
            if !scene.clouds.is_empty() {
                self.simulation.as_ref().unwrap().draw(&mut pass);
            }
            if split < end {
                pass.set_vertex_buffer(0, self.vertices.as_ref().unwrap().slice(..));
                pass.draw(split..end, 0..1);
            }
        }
        Self::bloom(frame, encoder, &self.reduce);
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, vertices: &[Vertex]) -> u32 {
        if vertices.is_empty() {
            return 0;
        }
        let (ordered, split) = batches(vertices);
        let bytes = bytemuck::cast_slice(&ordered);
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
        split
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

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;

    #[test]
    fn empty_extent_is_rejected_before_gpu_initialization() {
        let scene = Scene::default();
        assert!(render(&scene, 0, 128).is_err());
        assert!(render(&scene, 128, 0).is_err());
    }

    fn triangle() -> Scene {
        Scene {
            vertices: [[-0.25, 0.25, 0.5], [0.25, 0.25, 0.5], [0., 0.75, 0.5]]
                .map(|pos| Vertex {
                    pos,
                    color: [1., 0., 0., 1.],
                })
                .to_vec(),
            ..Scene::default()
        }
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn odd_width_readback_has_top_down_geometry_and_glow() -> Result<()> {
        let mut scene = triangle();
        scene.style.bloom = 1.;
        let pixels = render(&scene, 129, 128)?;
        assert_eq!(pixels.len(), 129 * 128 * 4);
        assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        let red = |x: usize, y: usize| pixels[(y * 129 + x) * 4];
        assert!(red(64, 32) > 210);
        assert!(red(64, 50) > red(64, 96) + 25);
        Ok(())
    }

    #[test]
    fn mixed_alpha_faces_keep_transparent_submission_order() {
        let mut vertices = triangle().vertices.repeat(3);
        vertices[1].color[3] = 0.;
        vertices[6].color[3] = 0.5;
        let (ordered, split) = batches(&vertices);
        assert_eq!(split, 3);
        assert_eq!(ordered[4].color[3], 0.);
        assert_eq!(ordered[6].color[3], 0.5);
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn flat_default_and_linear_background_survive_bloom_toggle() -> Result<()> {
        let mut renderer = Headless::new()?;
        let mut scene = triangle();
        assert_eq!(scene.style.bloom, 0.);
        let flat = renderer.render(&scene, 129, 128)?;
        let background = &flat[..4];
        assert!(
            flat[49 * 129 * 4..]
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p == background)
        );
        scene.style.bloom = 1.;
        assert_ne!(
            renderer.render(&scene, 129, 128)?[50 * 129 * 4],
            background[0]
        );
        scene.style.bloom = 0.;
        scene.style.background = [0., 0.5, 1.];
        let custom = renderer.render(&scene, 129, 128)?;
        assert!(
            custom[49 * 129 * 4..]
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| { p[0] == 0 && p[1].abs_diff(188) <= 1 && p[2] == 255 && p[3] == 255 })
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn crossing_faces_test_depth_per_pixel_before_transparency() -> Result<()> {
        let mut scene = Scene::default();
        let mut face = |depth: [f32; 3], color| {
            for (mut vertex, z) in triangle().vertices.into_iter().zip(depth) {
                vertex.pos[2] = z;
                vertex.color = color;
                scene.vertices.push(vertex);
            }
        };
        // Both overlays must blend even though submitted before both solids.
        // The closer green face must not write depth and hide the black tint.
        face([0.1; 3], [0., 1., 0., 0.5]);
        face([0.15; 3], [0., 0., 0., 0.5]);
        face([0.2, 0.8, 0.5], [1., 0., 0., 1.]);
        face([0.5; 3], [0., 0., 1., 1.]);
        face([0.9; 3], [1., 1., 1., 0.5]);
        let pixels = render(&scene, 128, 128)?;
        // Two half-opacity layers leave 0.25 linear (137 sRGB) in each lit channel.
        for (x, expected) in [(56, [137, 137, 0, 255]), (72, [0, 137, 137, 255])] {
            let offset = (40 * 128 + x) * 4;
            let pixel = &pixels[offset..offset + 4];
            assert!(
                pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                "{x}: {pixel:?}"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn reused_renderer_matches_fresh_frames_after_clear_resize_and_error() -> Result<()> {
        let scene = triangle();
        let mut renderer = Headless::new()?;
        assert!(renderer.render(&scene, u32::MAX, 128).is_err());
        let empty = Scene::default();
        for (frame, width, height) in [
            (&scene, 129, 128),
            (&empty, 129, 128),
            (&scene, 128, 129),
            (&empty, 1, 1),
            (&scene, 129, 128),
        ] {
            let actual = renderer.render(frame, width, height)?;
            assert!(actual == render(frame, width, height)?, "{width}x{height}");
            assert!(renderer.render(frame, 0, height).is_err());
        }
        Ok(())
    }
}
