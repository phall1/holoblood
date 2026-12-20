//! Screen-space annotations for opaque sRGB exports.
use crate::{model::World, scene::Scene};
use font8x8::{BASIC_FONTS, UnicodeFonts};
use std::collections::HashMap;

type Ink = [u8; 3];
const ICE: Ink = [214, 241, 249];
const CYAN: Ink = [99, 214, 232];
const GOLD: Ink = [255, 202, 116];
const NAVY: Ink = [4, 15, 28];

struct Canvas<'a> {
    pixels: &'a mut [u8],
    w: i32,
    h: i32,
    scale: i32,
}

impl Canvas<'_> {
    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, ink: Ink, opacity: u16) {
        for row in y.max(0)..(y + h).min(self.h) {
            for col in x.max(0)..(x + w).min(self.w) {
                let i = (row as usize * self.w as usize + col as usize) * 4;
                for (channel, value) in self.pixels[i..i + 3].iter_mut().zip(ink) {
                    *channel =
                        ((u16::from(*channel) * (255 - opacity) + u16::from(value) * opacity + 127)
                            / 255) as u8;
                }
            }
        }
    }

    fn text(&mut self, mut x: i32, y: i32, text: &str, color: Ink) {
        let s = self.scale;
        for ch in text.chars() {
            let glyph = BASIC_FONTS
                .get(ch)
                .unwrap_or_else(|| BASIC_FONTS.get('?').unwrap());
            for (row, bits) in glyph.into_iter().enumerate() {
                for col in 0..8 {
                    if bits & (1 << col) != 0 {
                        self.fill(x + col * s, y + row as i32 * s, s, s, color, 255);
                    }
                }
            }
            x += 9 * s;
        }
    }

    // Reserve the entire top strip so a callout never runs through the readout.
    fn header(&mut self, world: &World) -> i32 {
        let s = self.scale;
        if self.w < 320 * s || self.h < 160 * s {
            return 0;
        }
        let view = match world.view.as_str() {
            "graph" => "GRAPH",
            "field" => "FIELD",
            _ => "ATLAS",
        };
        let time = format!("T{:+08.2} S", world.time);
        let right = self.w - 16 * s - time.len() as i32 * 9 * s;
        self.fill(14 * s, 14 * s, 2 * s, 8 * s, CYAN, 255);
        self.text(22 * s, 14 * s, "HOLORUNE", ICE);
        self.text(100 * s, 14 * s, "/", CYAN);
        self.text(116 * s, 14 * s, view, CYAN);
        if right > 174 * s {
            self.text(right, 14 * s, &time, ICE);
        }
        self.fill(14 * s, 30 * s, self.w - 28 * s, 1, CYAN, 64);
        self.fill(14 * s, 30 * s, 32 * s, 1, CYAN, 220);
        36 * s
    }
}

#[derive(Clone, Copy)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Rect {
    fn overlaps(self, other: Self, gap: i32) -> bool {
        self.x < other.x + other.w + gap
            && other.x < self.x + self.w + gap
            && self.y < other.y + other.h + gap
            && other.y < self.y + self.h + gap
    }

    fn fits(self, canvas: &Canvas, top: i32) -> bool {
        let margin = 3 * canvas.scale;
        self.x >= margin
            && self.y >= top + margin
            && self.x + self.w <= canvas.w - margin
            && self.y + self.h <= canvas.h - margin
    }
}

struct Callout {
    plate: Rect,
    leader: Rect,
    side: i32,
    rise: i32,
}

impl Callout {
    fn new(x: i32, y: i32, width: i32, side: i32, rise: i32, s: i32) -> Self {
        let reach = rise.abs() + 9 * s;
        let end = x + side * reach;
        Self {
            plate: Rect {
                x: if side > 0 { end } else { end - width },
                y: y + rise - 8 * s,
                w: width,
                h: 16 * s,
            },
            leader: Rect {
                x: x.min(end),
                y: y.min(y + rise),
                w: reach + 1,
                h: rise.abs() + 1,
            },
            side,
            rise,
        }
    }

    fn clear(&self, placed: &[Self], s: i32) -> bool {
        placed.iter().all(|other| {
            !self.plate.overlaps(other.plate, 3 * s)
                && !self.plate.overlaps(other.leader, 2 * s)
                && !self.leader.overlaps(other.plate, 2 * s)
        })
    }

    fn draw(&self, canvas: &mut Canvas, x: i32, y: i32, text: &str, selected: bool) {
        let s = canvas.scale;
        let accent = if selected { GOLD } else { CYAN };
        let p = self.plate;
        for i in 4 * s..self.leader.w - 1 {
            let dy = i.min(self.rise.abs()) * self.rise.signum();
            canvas.fill(x + i * self.side, y + dy, 1, 1, accent, 186);
        }
        canvas.fill(p.x, p.y, p.w, p.h, NAVY, 203);
        let edge = if self.side > 0 { p.x } else { p.x + p.w - 1 };
        canvas.fill(edge, p.y, 1, p.h, accent, 240);
        canvas.text(
            p.x + 5 * s,
            p.y + 4 * s,
            text,
            if selected { GOLD } else { ICE },
        );
    }
}

fn caption(text: &str, limit: usize) -> String {
    let mut chars: Vec<_> = text
        .trim()
        .chars()
        .take(limit + 1)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.len() > limit {
        chars.truncate(limit - 3);
        chars.extend(['.'; 3]);
    }
    chars.into_iter().collect()
}

fn place(
    canvas: &Canvas,
    top: i32,
    placed: &[Callout],
    x: i32,
    y: i32,
    text: &str,
) -> Option<Callout> {
    let scale = canvas.scale;
    let w = (9 * text.chars().count() as i32 + 9) * scale;
    [-12, 12, 0, -26, 26]
        .into_iter()
        .flat_map(|dy| {
            [1, -1]
                .into_iter()
                .map(move |side| Callout::new(x, y, w, side, dy * scale, scale))
        })
        .find(|c| c.plate.fits(canvas, top) && c.clear(placed, scale))
}

pub fn paint(pixels: &mut [u8], width: u32, height: u32, world: &World, scene: &Scene) {
    if !(80..=i32::MAX as u32 / 2).contains(&width)
        || !(32..=i32::MAX as u32 / 2).contains(&height)
        || u64::from(width) * u64::from(height) > (pixels.len() / 4) as u64
    {
        return;
    }
    let scale = (width / 640).min(height / 360).clamp(1, 4) as i32;
    let mut canvas = Canvas {
        pixels,
        w: width as i32,
        h: height as i32,
        scale,
    };
    let top = canvas.header(world);
    let mut placed = Vec::new();
    let anchors: HashMap<_, _> = scene
        .points
        .iter()
        .map(|(id, x, y)| (id, (*x, *y)))
        .collect();
    let selected = |id: &str| world.selected.as_deref() == Some(id);
    for focus in [true, false] {
        for label in scene.labels.iter().filter(|l| selected(&l.id) == focus) {
            let (px, py) = anchors
                .get(&label.id)
                .copied()
                .unwrap_or((label.x, label.y));
            if !(0.0..width as f32).contains(&px) || !(top as f32..height as f32).contains(&py) {
                continue;
            }
            let (x, y) = (px.round() as i32, py.round() as i32);
            // Leave room on the wider side for the margin, leader and plate padding.
            let available = x.max(canvas.w - x) / scale;
            let limit = ((available - 3 - 9 - 9) / 9).clamp(3, 32);
            let text = caption(&label.text, limit as usize);
            if text.is_empty() {
                continue;
            }
            if let Some(callout) = place(&canvas, top, &placed, x, y, &text) {
                callout.draw(&mut canvas, x, y, &text, focus);
                placed.push(callout);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Label;

    fn scene(names: &[&str]) -> Scene {
        Scene {
            labels: names
                .iter()
                .map(|name| Label {
                    id: name.to_string(),
                    text: name.to_string(),
                    x: 10.,
                    y: 16.,
                })
                .collect(),
            ..Scene::default()
        }
    }

    #[test]
    fn narrow_frame_uses_the_projected_anchor_and_preserves_alpha() {
        let name = "A long station name that needs truncation";
        let mut scene = scene(&[name]);
        scene.points.push((name.into(), 160., 100.));
        let world = World {
            selected: Some(name.into()),
            ..World::default()
        };
        let mut pixels = vec![255; 320 * 160 * 4];
        paint(&mut pixels, 320, 160, &world, &scene);
        assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[..3] == GOLD));
        assert_eq!(&pixels[(14 * 320 + 14) * 4..][..3], &CYAN);
    }

    #[test]
    fn dense_labels_keep_plates_and_leaders_separate() {
        let canvas = Canvas {
            pixels: &mut [],
            w: 640,
            h: 360,
            scale: 1,
        };
        let mut placed = vec![];
        for x in (100..500).step_by(5) {
            if let Some(c) = place(&canvas, 36, &placed, x, 180, "STATION") {
                for other in &placed {
                    assert!(!c.plate.overlaps(other.plate, 0));
                    assert!(!c.plate.overlaps(other.leader, 0));
                    assert!(!other.plate.overlaps(c.leader, 0));
                }
                placed.push(c);
            }
        }
        assert!(placed.len() >= 4);
    }

    #[test]
    fn selection_wins_the_only_slot() {
        let world = World {
            selected: Some("B".into()),
            ..World::default()
        };
        let mut expected = vec![0; 80 * 32 * 4];
        let mut actual = expected.clone();
        paint(&mut expected, 80, 32, &world, &scene(&["B"]));
        paint(&mut actual, 80, 32, &world, &scene(&["A", "B"]));
        assert!(expected.as_chunks::<4>().0.iter().any(|p| p[..3] == GOLD));
        assert_eq!(actual, expected);
    }

    #[test]
    fn tiny_or_incomplete_frames_stay_untouched() {
        let mut pixels = [7; 64];
        for (w, h) in [(0, 0), (2, 8), (800, 600), (u32::MAX, u32::MAX)] {
            paint(&mut pixels, w, h, &World::default(), &scene(&["A"]));
            assert_eq!(pixels, [7; 64]);
        }
    }

    #[test]
    fn truncation_respects_character_boundaries() {
        assert_eq!(caption("  αβγδεζη  ", 5), "αβ...");
    }
}
