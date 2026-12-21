use super::{OUTPUT, Painter, Scene, begin, extent};
use anyhow::{Context, Result, ensure};

/// Render a single frame. For a sequence, reuse a [`Headless`] instead.
pub fn render(scene: &Scene, width: u32, height: u32) -> Result<Vec<u8>> {
    ensure!(width > 0 && height > 0, "empty render target");
    Headless::new()?.render(scene, width, height)
}

/// Synchronous renderer retaining one frame size and no previous pixels on the CPU.
pub struct Headless {
    device: wgpu::Device,
    queue: wgpu::Queue,
    painter: Painter,
    target: Option<Target>,
}

struct Target {
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
}

impl Headless {
    pub fn new() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .context("request headless GPU")?;
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))
            .context("create headless device")?;
        Ok(Self {
            painter: Painter::new(&device, OUTPUT),
            device,
            queue,
            target: None,
        })
    }

    /// Opaque, tightly packed, top-down sRGB RGBA8.
    pub fn render(&mut self, scene: &Scene, width: u32, height: u32) -> Result<Vec<u8>> {
        ensure!(width > 0 && height > 0, "empty render target");
        let limits = self.device.limits();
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
        // Only return an unmapped buffer to the cache, even on poll or map failure.
        let target = self
            .target
            .take()
            .filter(|t| t.view.texture().size() == size)
            .unwrap_or_else(|| Target::new(&self.device, size, bytes));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.painter.prepare(
            &self.device,
            &self.queue,
            &mut encoder,
            scene,
            width,
            height,
        );
        {
            let mut pass = begin(&mut encoder, &target.view, None);
            self.painter.draw(
                &mut pass,
                [0., 0., width as f32, height as f32],
                [width, height],
            );
        }
        encoder.copy_texture_to_buffer(
            target.view.texture().as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &target.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    bytes_per_row: Some(stride),
                    ..Default::default()
                },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);
        let rgba = target.read(&self.device, stride)?;
        self.target = Some(target);
        Ok(rgba)
    }
}

impl Target {
    fn new(device: &wgpu::Device, size: wgpu::Extent3d, bytes: u64) -> Self {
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
        Self {
            view: output.create_view(&Default::default()),
            readback,
        }
    }

    fn read(&self, device: &wgpu::Device, stride: u32) -> Result<Vec<u8>> {
        let (send, recv) = std::sync::mpsc::channel();
        let slice = self.readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = send.send(r);
        });
        device.poll(wgpu::PollType::wait_indefinitely())?;
        recv.recv()??;
        let mapped = slice.get_mapped_range()?;
        let size = self.view.texture().size();
        let row_bytes = size.width as usize * 4;
        let mut rgba = Vec::with_capacity(row_bytes * size.height as usize);
        for row in mapped.chunks_exact(stride as usize) {
            rgba.extend_from_slice(&row[..row_bytes]);
        }
        drop(mapped);
        self.readback.unmap();
        Ok(rgba)
    }
}
