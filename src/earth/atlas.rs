//! NASA Earth Observatory, Blue Marble: Next Generation. See README.md.
const JPEG: &[u8] = include_bytes!("blue-marble.jpg");
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[test]
fn source_and_reduced_atlas_dimensions() {
    let mut decoder = jpeg_decoder::Decoder::new(JPEG);
    decoder.read_info().unwrap();
    let info = decoder.info().unwrap();
    assert_eq!((info.width, info.height), (5400, 2700));
    assert_eq!(info.pixel_format, jpeg_decoder::PixelFormat::RGB24);
    let (w, h, pixels) = decode(2048);
    assert_eq!((w, h), (1350, 675));
    assert_eq!(pixels.len(), 1350 * 675 * 3);
}

fn decode(limit: u32) -> (u32, u32, Vec<u8>) {
    let mut decoder = jpeg_decoder::Decoder::new(JPEG);
    // JPEG IDCT supports native 1/2, 1/4 and 1/8 reductions.
    let width = [5400, 2700, 1350]
        .into_iter()
        .find(|&w| w <= limit)
        .unwrap_or(675);
    let (w, h) = decoder
        .scale(width as u16, u16::MAX)
        .expect("Blue Marble dimensions");
    let pixels = decoder.decode().expect("embedded Blue Marble JPEG");
    (w.into(), h.into(), pixels)
}

fn upload_base(queue: &wgpu::Queue, texture: &wgpu::Texture, pixels: &[u8]) {
    // Expand RGB in strips, avoiding a second full-size host image.
    let width = texture.width() as usize;
    let mut strip = vec![255; 4 * width * 64];
    for (i, rows) in pixels.chunks(3 * width * 64).enumerate() {
        for (rgb, rgba) in rows
            .as_chunks::<3>()
            .0
            .iter()
            .zip(strip.as_chunks_mut::<4>().0)
        {
            rgba[..3].copy_from_slice(rgb);
        }
        let mut dst = texture.as_image_copy();
        dst.origin.y = i as u32 * 64;
        queue.write_texture(
            dst,
            &strip,
            wgpu::TexelCopyBufferLayout {
                bytes_per_row: Some(texture.width() * 4),
                ..Default::default()
            },
            wgpu::Extent3d {
                height: (rows.len() / (3 * width)) as u32,
                ..texture.size()
            },
        );
    }
}

pub(super) fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    shader: &wgpu::ShaderModule,
    sampler: &wgpu::Sampler,
) -> wgpu::TextureView {
    let (width, height, pixels) = decode(device.limits().max_texture_dimension_2d);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Blue Marble"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: width.ilog2() + 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    upload_base(queue, &texture, &pixels);
    drop(pixels);
    let pipeline = super::pipeline(device, shader, "reduce", FORMAT, 1);
    let mut encoder = device.create_command_encoder(&Default::default());
    let level = |base_mip_level| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level,
            mip_level_count: Some(1),
            ..Default::default()
        })
    };
    for mip in 1..texture.mip_level_count() {
        let inputs = super::bind(device, &pipeline, &level(mip - 1), sampler, None);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Earth mipmap"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &level(mip),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &inputs, &[]);
        pass.draw(0..3, 0..1);
    }
    queue.submit([encoder.finish()]);
    texture.create_view(&Default::default())
}
