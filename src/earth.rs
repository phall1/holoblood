//! Perspective Earth underlay. See earth/README.md for imagery and reuse terms.
use crate::{model::Camera, scene::Scene};
use glam::Vec3;
use std::sync::{Arc, Mutex, Weak};

mod atlas;

pub const GUIDE: &str = "Earth uses NASA Earth Observatory's July 2004 Blue Marble: Next Generation composite with shaded terrain and bathymetry. It is a static reference map. Aim at the globe center and set yaw to east longitude and pitch to north latitude, both in radians. Try distance 3.2 times the radius for orbit or 1.2 times for regional detail. Set data.land=false for a plain sphere.";

#[derive(Clone, Copy, Debug)]
pub struct Globe {
    eye: Vec3,
    forward: Vec3,
    right: Vec3,
    land: bool,
}

impl Globe {
    pub fn new(camera: &Camera, center: [f32; 3], radius: f32, land: bool) -> Self {
        // Inverse of scene::Frame::project, in units of globe radii.
        let (s, c) = camera.yaw.sin_cos();
        let (p, q) = camera.pitch.sin_cos();
        let forward = -Vec3::new(s * q, p, c * q);
        let eye = Vec3::from(camera.target) - forward * camera.distance;
        Self {
            eye: (eye - Vec3::from(center)) / radius,
            forward,
            right: Vec3::new(c, 0., -s),
            land,
        }
    }

    fn uniforms(self, width: u32, height: u32, paper: bool) -> [[f32; 4]; 4] {
        let half = [width as f32 * 0.5, height as f32 * 0.5];
        [
            self.eye.extend(u8::from(self.land) as f32).to_array(),
            self.forward.extend(half[0].min(half[1]) * 2.45).to_array(),
            self.right.extend(u8::from(paper) as f32).to_array(),
            [half[0], half[1], 0., 0.],
        ]
    }
}

pub(crate) struct Painter {
    format: wgpu::TextureFormat,
    view: Option<View>,
    visible: bool,
}

struct View {
    shared: Arc<Shared>,
    uniforms: wgpu::Buffer,
    inputs: wgpu::BindGroup,
}

struct Shared {
    device: wgpu::Device,
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    map: wgpu::TextureView,
    sampler: wgpu::Sampler,
}

impl Painter {
    pub(crate) fn new(_: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        Self {
            format,
            view: None,
            visible: false,
        }
    }

    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        width: u32,
        height: u32,
    ) {
        self.visible = false;
        let Some(globe) = scene.earth else { return };
        if !globe.eye.is_finite() || globe.eye.length_squared() <= 1. {
            return;
        }
        let view = self
            .view
            .get_or_insert_with(|| View::new(device, queue, self.format));
        let data = globe.uniforms(width, height, scene.style.paper);
        queue.write_buffer(&view.uniforms, 0, bytemuck::bytes_of(&data));
        self.visible = true;
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(view) = &self.view
            && self.visible
        {
            pass.set_pipeline(&view.shared.pipeline);
            pass.set_bind_group(0, &view.inputs, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

impl View {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shared = Shared::acquire(device, queue, format);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Earth camera"),
            size: size_of::<[[f32; 4]; 4]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let inputs = bind(
            device,
            &shared.pipeline,
            &shared.map,
            &shared.sampler,
            Some(&uniforms),
        );
        Self {
            shared,
            uniforms,
            inputs,
        }
    }
}

impl Shared {
    fn acquire(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Arc<Self> {
        // Multiple panels may prepare different cameras before the same submission.
        // Only the views own the texture; never retain a closed window's device.
        static CACHE: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|entry| entry.strong_count() > 0);
        if let Some(shared) = cache
            .iter()
            .filter_map(Weak::upgrade)
            .find(|s| &s.device == device && s.format == format)
        {
            return shared;
        }
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Earth"),
            source: wgpu::ShaderSource::Wgsl(include_str!("earth/globe.wgsl").into()),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });
        let shared = Arc::new(Self {
            device: device.clone(),
            format,
            pipeline: pipeline(device, &shader, "earth", format, 4),
            map: atlas::upload(device, queue, &shader, &sampler),
            sampler,
        });
        cache.push(Arc::downgrade(&shared));
        shared
    }
}

fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    entry: &'static str,
    format: wgpu::TextureFormat,
    samples: u32,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("screen"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    map: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    uniforms: Option<&wgpu::Buffer>,
) -> wgpu::BindGroup {
    let mut entries = vec![
        wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(map),
        },
        wgpu::BindGroupEntry {
            binding: 1,
            resource: wgpu::BindingResource::Sampler(sampler),
        },
    ];
    if let Some(buffer) = uniforms {
        entries.push(wgpu::BindGroupEntry {
            binding: 2,
            resource: buffer.as_entire_binding(),
        });
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Earth inputs"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translated_globe_matches_camera_and_short_axis_focal_length() {
        let camera = Camera {
            yaw: std::f32::consts::FRAC_PI_2,
            pitch: std::f32::consts::FRAC_PI_6,
            target: [3., 2., -1.],
            distance: 8.,
        };
        let globe = Globe::new(&camera, [3., 2., 1.], 2., true);
        assert!(
            globe
                .eye
                .abs_diff_eq(Vec3::new(12f32.sqrt(), 2., -1.), 1e-5)
        );
        assert!(globe.right.abs_diff_eq(-Vec3::Z, 1e-5));
        for (width, height) in [(800, 600), (600, 800)] {
            let data = globe.uniforms(width, height, false);
            assert!((data[1][3] - 735.).abs() < 0.001);
        }
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn satellite_landmarks_at_orbit_and_close_up() -> anyhow::Result<()> {
        let mut renderer = crate::gpu::Headless::new()?;
        let mut scene = Scene::default();
        scene.style.background = [0.; 3];
        let center = 4 * (64 * 129 + 64);
        for (lon, lat, distance, desert) in [
            (15_f32, 24_f32, 3.2, true), // Sahara
            (135., -25., 1.2, true),     // central Australia
            (180., 0., 3.2, false),      // Pacific, across the seam
            (-135., -25., 1.2, false),
        ] {
            let camera = Camera {
                yaw: lon.to_radians(),
                pitch: lat.to_radians(),
                distance,
                ..Default::default()
            };
            scene.earth = Some(Globe::new(&camera, [0.; 3], 1., true));
            let pixels = renderer.render(&scene, 129, 129)?;
            let [r, _, b, _] = pixels[center..center + 4] else {
                unreachable!()
            };
            assert_eq!(
                r > b,
                desert,
                "longitude {lon}, latitude {lat}: R={r}, B={b}"
            );
            assert_eq!(pixels[..3] == [0; 3], distance > 3.);
        }
        scene.earth = None;
        assert!(
            renderer
                .render(&scene, 129, 129)?
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [0, 0, 0, 255])
        );
        Ok(())
    }
}
