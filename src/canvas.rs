//! Embed HoloRune in a Rune app. Put [`viewport`] in the view tree and
//! install [`Canvas`] with `App::compositor` (see `examples/embed.rs`).
//! The app owns its worlds, clock, input handlers and Rune text overlays.
//! For isolated layers (e.g. opacity transitions), use Rune's default
//! sRGB blending: Painter writes display-encoded color to float targets.

use crate::{gpu::Painter, scene::Scene};
use rune::{Compositor, El, Frame, render::EffectHook};
use std::collections::HashMap;

/// A rectangular effect slot. Size and attach handlers like any Rune element.
/// Give each simultaneously visible slot (including exits) a distinct mark.
pub fn viewport(mark: u32) -> El {
    rune::effect(mark).role("img").label("HoloRune viewport")
}

struct Slot {
    format: wgpu::TextureFormat,
    painter: Painter,
    seen: bool,
}

/// Builds one scene per visible mark from the current app state and the
/// laid-out device-pixel size. Return `None` for unrelated Rune effects.
pub struct Canvas<F> {
    scene: F,
    slots: HashMap<u32, Slot>,
}

impl<F> Canvas<F> {
    pub fn new<S>(scene: F) -> Self
    where
        F: FnMut(&S, u32, [u32; 2]) -> Option<Scene>,
    {
        Self {
            scene,
            slots: HashMap::new(),
        }
    }

    /// For apps with other GPU effects: call from your own `Compositor::render`.
    /// The fallback receives unclaimed slots in Rune's normal painter order.
    pub fn render_with<S: 'static>(
        &mut self,
        frame: &mut Frame<'_, S>,
        fallback: &mut EffectHook<'_>,
    ) where
        F: FnMut(&S, u32, [u32; 2]) -> Option<Scene>,
    {
        let clear = frame.rt.clear_color();
        let (device, queue) = (frame.device, frame.queue);
        frame.ui.prepare(
            device,
            queue,
            &mut frame.rt.text.atlas,
            &frame.rt.instances,
            frame.size,
        );

        // Rune resolves the actual pass format and layer origin at draw time,
        // while its render pass is open. Record all offscreen passes separately
        // and submit them together before Rune submits the consuming frame.
        let mut preparation = None;
        let limit = device.limits().max_texture_dimension_2d;
        frame
            .ui
            .draw_with(frame.encoder, frame.target, clear, &mut |pass, site| {
                let [x, y, w, h] = site.instance.rect;
                let Some([width, height]) = resolution(w, h, limit) else {
                    return;
                };
                let Some(scene) = (self.scene)(&frame.rt.state, site.mark, [width, height]) else {
                    return fallback(pass, site);
                };
                let slot = self
                    .slots
                    .entry(site.mark)
                    .and_modify(|slot| {
                        if slot.format != site.format {
                            slot.painter = Painter::new(device, site.format);
                            slot.format = site.format;
                        }
                    })
                    .or_insert_with(|| Slot {
                        format: site.format,
                        painter: Painter::new(device, site.format),
                        seen: false,
                    });
                assert!(!slot.seen, "duplicate HoloRune viewport mark {}", site.mark);
                slot.seen = true;
                let encoder = preparation
                    .get_or_insert_with(|| device.create_command_encoder(&Default::default()));
                slot.painter
                    .prepare(device, queue, encoder, &scene, width, height);
                slot.painter.draw(
                    pass,
                    [x - site.origin[0], y - site.origin[1], w, h],
                    site.size,
                );
            });
        if let Some(encoder) = preparation {
            queue.submit([encoder.finish()]);
        }
        self.slots.retain(|_, slot| std::mem::take(&mut slot.seen));
    }
}

impl<S: 'static, F> Compositor<S> for Canvas<F>
where
    F: FnMut(&S, u32, [u32; 2]) -> Option<Scene> + 'static,
{
    fn render(&mut self, frame: &mut Frame<'_, S>) {
        self.render_with(frame, &mut |_, _| {});
    }
}

fn resolution(w: f32, h: f32, limit: u32) -> Option<[u32; 2]> {
    if !(w > 0. && h > 0. && w.is_finite() && h.is_finite()) {
        return None;
    }
    let scale = (limit as f32 / w.max(h)).min(1.);
    Some([w, h].map(|side| (side * scale).round().max(1.) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Vertex;
    use rune::{
        App, AppSpec, Env,
        render::{Gpu, Offscreen, Renderer},
        row,
    };

    #[test]
    fn resolution_preserves_aspect_at_device_limit() {
        assert_eq!(resolution(800., 400., 512), Some([512, 256]));
        assert_eq!(resolution(0.1, 23.7, 512), Some([1, 24]));
        assert_eq!(resolution(10., 0., 512), None);
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn two_slots_including_an_isolated_layer_render_independently() {
        let size = (128., 64.);
        let spec = AppSpec::new(
            "embed",
            size,
            || (),
            |_, _| {
                row()
                    .size(128., 64.)
                    .child(viewport(1).size(64., 64.))
                    .child(viewport(2).size(64., 64.).opacity(0.9))
            },
        );
        let mut rt = App::new(spec).headless_runtime(size, Env::new(false, 1.));
        rt.track_marks = true;
        rt.frame(0.);
        let gpu = Gpu::headless();
        let device = &gpu.device;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut ui = Renderer::new(device, format);
        ui.set_srgb_blend(true);
        let target = Offscreen::with_format(device, 128, 64, format);
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut canvas = Canvas::new(|_: &(), mark, size| {
            assert_eq!(size, [64, 64]);
            let color = if mark == 1 {
                [1., 0., 0., 1.]
            } else {
                [0., 1., 0., 1.]
            };
            Some(Scene {
                vertices: [[-1., -1., 0.5], [1., -1., 0.5], [0., 1., 0.5]]
                    .map(|pos| Vertex { pos, color })
                    .to_vec(),
                ..Scene::default()
            })
        });
        canvas.render(&mut Frame {
            device,
            queue: &gpu.queue,
            encoder: &mut encoder,
            target: &target.view,
            format,
            size: (128, 64),
            dt: 0.,
            update_ms: 0.,
            rt: &mut rt,
            ui: &mut ui,
        });
        target.copy(&mut encoder);
        ui.submit(&gpu.queue, encoder);
        let pixels = target.read(device);
        let left = (32 * 128 + 32) * 4;
        let right = left + 64 * 4;
        assert!(pixels[left] > 180 && pixels[left + 1] < 100);
        assert!(pixels[right + 1] > 180 && pixels[right] < 100);
    }
}
