//! Stateless timeline sampling: one GPU invocation writes one triangle.
#[cfg(test)]
use crate::model::World;
use crate::{model::Entity, scene::Vertex};
use glam::Vec3;
use wgpu::BufferUsages;

pub const GUIDE: &str = r##"GPU particles in atlas view:
world.put("swirl", {kind:"particles", size:1, color:"#54eaff",
  data:{compute:true, mode:"vortex", count:32768, speed:1, seed:7, pixels:1.5}});
Modes: vortex (default), attractor (looping figure eight), shell, helix, lattice.
Set morph_to to another mode with start and duration in seconds; pingpong:true
reverses at each endpoint. Persistent particle IDs follow the transition.
Size is world scale;
pixels is triangle radius (0.5..6). Speed is radians/sec (-100..100); zero freezes.
Seek with world.timeline({time:2,speed:1}). Seed defaults to an entity ID hash.
Up to 64 clouds and 131072 particles total, selected first then ID order; count defaults to 8192.
Only the cloud anchor is pickable. See demo/vortex.js."##;

const MAX_CLOUDS: usize = 64;
const MAX_PARTICLES: u32 = 131_072;
const _: () = assert!(size_of::<Vertex>() == 7 * size_of::<f32>());

// Each row matches a 16-byte WGSL vector. The first two integers become
// [start, end) when batching, even if the caller rearranges the clouds.
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Cloud {
    start: u32,
    end: u32,
    seed: u32,
    mode: u32,
    center_scale: [f32; 4],
    color_phase: [f32; 4],
    right_focal: [f32; 4],
    up_pixels: [f32; 4],
    forward: [f32; 4],
    half: [f32; 4],
    morph: [f32; 4],
}

const MODES: [&str; 5] = ["vortex", "attractor", "shell", "helix", "lattice"];

fn mode(value: &serde_json::Value) -> u32 {
    MODES.iter().position(|m| value == *m).unwrap_or(0) as u32
}

pub(crate) fn validate(e: &Entity) -> anyhow::Result<()> {
    use anyhow::ensure;
    for key in ["mode", "morph_to"] {
        if let Some(value) = e.data.get(key) {
            ensure!(MODES.iter().any(|m| value == *m), "unknown particle {key}");
        }
    }
    if let Some(d) = e.data.get("duration") {
        ensure!(
            d.as_f64().is_some_and(|v| v >= 0.001),
            "duration must be at least 0.001 seconds"
        );
    }
    Ok(())
}

fn morph(d: &serde_json::Value, time: f64) -> [f32; 4] {
    let Some(target) = d.get("morph_to") else {
        return [0.; 4];
    };
    let start = d["start"].as_f64().unwrap_or(0.);
    let t = ((time - start) / d["duration"].as_f64().unwrap_or(3.).max(0.001)).max(0.);
    let u = if d["pingpong"] == true {
        1. - (t.rem_euclid(2.) - 1.).abs()
    } else {
        t.min(1.)
    };
    [mode(target) as f32, (u * u * (3. - 2. * u)) as f32, 0., 0.]
}

impl Cloud {
    pub fn count(&self) -> u32 {
        self.end - self.start
    }
}

pub(crate) fn enabled(e: &Entity) -> bool {
    e.kind == "particles" && e.data["compute"] == true
}

#[cfg(test)]
pub fn clouds(world: &World, width: u32, height: u32) -> Vec<Cloud> {
    crate::scene::build(world, width, height).clouds
}

pub(crate) fn append(
    result: &mut Vec<Cloud>,
    id: &str,
    e: &Entity,
    frame: &crate::scene::Frame,
) -> bool {
    let remaining = MAX_PARTICLES - result.iter().map(Cloud::count).sum::<u32>();
    if remaining == 0 || result.len() >= MAX_CLOUDS {
        return false;
    }
    let d = &e.data;
    let requested = d["count"].as_f64().unwrap_or(8192.).max(1.) as u32;
    let count = requested.min(remaining);
    let speed = d["speed"].as_f64().unwrap_or(1.).clamp(-100., 100.);
    let phase = (frame.time * speed).rem_euclid(std::f64::consts::TAU) as f32;
    let pixels = d["pixels"].as_f64().unwrap_or(1.5).clamp(0.5, 6.) as f32;
    let seed = d["seed"].as_f64().map(|n| n as u32).unwrap_or_else(|| {
        id.bytes().fold(2166136261u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(16777619)
        })
    });
    let scale = if e.size > 0. { e.size } else { 1. };
    result.push(Cloud {
        start: 0,
        end: count,
        seed,
        mode: mode(&d["mode"]),
        morph: morph(d, frame.time),
        center_scale: (Vec3::from(e.position) - frame.eye)
            .extend(scale)
            .to_array(),
        color_phase: crate::scene::color(e).extend(phase).to_array(),
        right_focal: frame.right.extend(frame.focal).to_array(),
        up_pixels: frame.up.extend(pixels).to_array(),
        forward: frame.forward.extend(0.).to_array(),
        half: [frame.half.x, frame.half.y, 0., 0.],
    });
    requested == count
}

pub struct Simulation {
    pipeline: wgpu::ComputePipeline,
    params: wgpu::Buffer,
    output: Option<wgpu::Buffer>,
    vertices: u32,
}

impl Simulation {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("compute/cloud.wgsl"));
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("particle projection"),
            layout: None,
            module: &module,
            entry_point: Some("simulate"),
            compilation_options: Default::default(),
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle clouds"),
            size: size_of::<[Cloud; MAX_CLOUDS]>() as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            params,
            output: None,
            vertices: 0,
        }
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        clouds: &[Cloud],
    ) {
        self.vertices = 0;
        if clouds.is_empty() {
            return;
        }
        let mut batch = Vec::with_capacity(clouds.len().min(MAX_CLOUDS));
        let mut total = 0;
        for mut cloud in clouds.iter().take(MAX_CLOUDS).copied() {
            cloud.start = total;
            total += cloud.end.min(MAX_PARTICLES - total);
            cloud.end = total;
            batch.push(cloud);
            if total == MAX_PARTICLES {
                break;
            }
        }
        self.vertices = total * 3;
        let bytes = u64::from(total.next_power_of_two()) * size_of::<[Vertex; 3]>() as u64;
        if self.output.as_ref().is_none_or(|b| b.size() < bytes) {
            self.output = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particle triangles"),
                size: bytes,
                usage: BufferUsages::STORAGE | BufferUsages::VERTEX,
                mapped_at_creation: false,
            }));
        }
        let data = bytemuck::cast_slice(&batch);
        queue.write_buffer(&self.params, 0, data);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle simulation"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.params,
                        offset: 0,
                        size: wgpu::BufferSize::new(data.len() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.output.as_ref().unwrap().as_entire_binding(),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(total.div_ceil(64), 1, 1);
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.vertices > 0 {
            pass.set_vertex_buffer(0, self.output.as_ref().unwrap().slice(..));
            pass.draw(0..self.vertices, 0..1);
        }
    }
}

#[cfg(test)]
mod tests;
