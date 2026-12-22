//! Screen-space annotations for opaque sRGB exports.
mod text;

use crate::{
    model::{Entity, World},
    scene::Scene,
};
use std::collections::{HashMap, HashSet};
use text::Line;

type Ink = [u8; 3];
const GRAPHITE: Ink = [24, 26, 29];
const WHITE: Ink = [243, 241, 235];

fn srgb(linear: f32) -> u8 {
    let v = if linear <= 0.0031308 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1. / 2.4) - 0.055
    };
    (255. * v).round() as u8
}

struct Canvas<'a> {
    pixels: &'a mut [u8],
    w: i32,
    h: i32,
    em: i32,
    ink: Ink,
    halo: Ink,
    accent: Ink,
}

impl Canvas<'_> {
    fn blend(&mut self, x: i32, y: i32, ink: Ink, opacity: u8) {
        if !(0..self.w).contains(&x) || !(0..self.h).contains(&y) {
            return;
        }
        let i = (y as usize * self.w as usize + x as usize) * 4;
        let a = u16::from(opacity);
        for (channel, value) in self.pixels[i..i + 3].iter_mut().zip(ink) {
            *channel = ((u16::from(*channel) * (255 - a) + u16::from(value) * a + 127) / 255) as u8;
        }
    }

    // The script chooses the time origin. Never infer UTC from the size of a number.
    fn clock(&mut self, time: f64, placed: &[Callout]) {
        if time == 0. || self.w < 320 || self.h < 160 {
            return;
        }
        let label = format!("t = {time:.2} s");
        let Some(line) = Line::fit(&label, self.em as f32 * 0.85, self.w / 2) else {
            return;
        };
        let area = Rect {
            x: self.w - self.em - line.width,
            y: self.h - 2 * self.em,
            w: line.width,
            h: self.em,
        };
        if placed
            .iter()
            .all(|c| !area.overlaps(c.plate, self.em) && !area.overlaps(c.leader, self.em))
        {
            line.draw(self, area.x, area.y + self.em * 3 / 4, self.ink, self.halo);
        }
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

    fn fits(self, canvas: &Canvas) -> bool {
        let m = canvas.em / 3;
        self.x >= m
            && self.y >= m
            && self.x + self.w <= canvas.w - m
            && self.y + self.h <= canvas.h - m
    }

    fn covers_marker(self, cells: &HashSet<(i32, i32)>, cell: i32) -> bool {
        (self.y / cell..=(self.y + self.h) / cell).any(|row| {
            (self.x / cell..=(self.x + self.w) / cell).any(|col| cells.contains(&(col, row)))
        })
    }
}

struct Callout {
    plate: Rect,
    leader: Rect,
    side: i32,
    rise: i32,
}

impl Callout {
    fn new((x, y): (i32, i32), (w, h): (i32, i32), side: i32, rise: i32, em: i32) -> Self {
        let reach = em + rise.abs() * 2 / 3;
        let end = x + side * reach;
        Self {
            plate: Rect {
                x: if side > 0 { end } else { end - w },
                y: y + rise - h / 2,
                w,
                h,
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

    fn clear(&self, placed: &[Self], em: i32) -> bool {
        placed.iter().all(|c| {
            !self.plate.overlaps(c.plate, em / 2)
                && !self.plate.overlaps(c.leader, em / 4)
                && !self.leader.overlaps(c.plate, em / 4)
                && !self.leader.overlaps(c.leader, 1)
        })
    }

    fn draw(&self, canvas: &mut Canvas, title: &Line, detail: Option<&Line>, selected: bool) {
        let em = canvas.em;
        let ink = if selected { canvas.accent } else { canvas.ink };
        let color = if selected { canvas.accent } else { canvas.ink };
        let x = if self.side > 0 {
            self.leader.x
        } else {
            self.leader.x + self.leader.w - 1
        };
        let y = self.leader.y - self.rise.min(0);
        let reach = self.leader.w - 1;
        // Fractional coverage on both sides of a hairline, stopping short of the marker.
        for i in em / 2..reach {
            let cy = y as f32 + self.rise as f32 * i as f32 / reach as f32;
            let radius = 0.5 + em as f32 / 32.;
            for j in (cy - radius).floor() as i32..=(cy + radius).ceil() as i32 {
                let a = (radius - (cy - j as f32).abs()).clamp(0., 1.);
                canvas.blend(
                    x + i * self.side,
                    j,
                    color,
                    (a * if selected { 225. } else { 125. }) as u8,
                );
            }
        }
        let left = self.plate.x + em / 3;
        let baseline = self.plate.y + em;
        title.draw(canvas, left, baseline, ink, canvas.halo);
        if let Some(line) = detail {
            line.draw(canvas, left, baseline + em, canvas.ink, canvas.halo);
        }
    }
}

fn coordinates(e: &Entity) -> Option<String> {
    let d = &e.data;
    let lat = d["latitude"].as_f64().or_else(|| d["lat"].as_f64())?;
    let lon = d["longitude"].as_f64().or_else(|| d["lon"].as_f64())?;
    if lat.abs() > 90. || lon.abs() > 180. {
        return None;
    }
    let ns = if lat < 0. { "S" } else { "N" };
    let ew = if lon < 0. { "W" } else { "E" };
    Some(format!("{:.2}°{ns}  {:.2}°{ew}", lat.abs(), lon.abs()))
}

fn evidence(e: &Entity) -> String {
    let mut parts = Vec::new();
    if !e.status.is_empty() {
        parts.push(e.status.clone());
    }
    if let Some(c) = e.confidence {
        parts.push(format!("{:.0}% confidence", 100. * c));
    }
    if let Some(location) = coordinates(e) {
        parts.push(location);
    }
    parts.join("  ·  ")
}

fn place(
    canvas: &Canvas,
    placed: &[Callout],
    cells: &HashSet<(i32, i32)>,
    anchor: (i32, i32),
    size: (i32, i32),
    selected: bool,
) -> Option<Callout> {
    let em = canvas.em;
    let outward = if anchor.0 < canvas.w / 2 { -1 } else { 1 };
    let mut fallback = None;
    for rise in [-em, em, 0, -2 * em, 2 * em, -3 * em, 3 * em] {
        for side in [outward, -outward] {
            let c = Callout::new(anchor, size, side, rise, em);
            if !c.plate.fits(canvas) || !c.clear(placed, em) {
                continue;
            }
            if !c.plate.covers_marker(cells, em) {
                return Some(c);
            }
            if selected && fallback.is_none() {
                fallback = Some(c);
            }
        }
    }
    fallback
}

fn caption(
    canvas: &mut Canvas,
    placed: &[Callout],
    cells: &HashSet<(i32, i32)>,
    anchor: (i32, i32),
    label: &crate::scene::Label,
    world: &World,
) -> Option<Callout> {
    let em = canvas.em;
    let focus = world.selected.as_deref() == Some(&label.id);
    let space = anchor.0.max(canvas.w - anchor.0);
    // On narrow frames keep enough width for the title using the horizontal leader.
    let rise = if space < 5 * em { 0 } else { em };
    let available = (space - em - 3 * (em / 3) - rise * 2 / 3).min(22 * em);
    let title = Line::fit(&label.text, em as f32, available)?;
    let detail = world
        .entities
        .get(&label.id)
        .filter(|_| focus)
        .and_then(|e| Line::fit(&evidence(e), em as f32 * 0.8, i32::MAX))
        .filter(|line| line.width <= available);
    for line in detail.iter().map(Some).chain(std::iter::once(None)) {
        let w = title.width.max(line.map_or(0, |l| l.width)) + 2 * (em / 3);
        let h = em + em / 3 + if line.is_some() { em } else { 0 };
        if let Some(c) = place(canvas, placed, cells, anchor, (w, h), focus) {
            c.draw(canvas, &title, line, focus);
            return Some(c);
        }
    }
    None
}

fn annotate(canvas: &mut Canvas, world: &World, scene: &Scene) -> Vec<Callout> {
    let em = canvas.em;
    let anchors: HashMap<_, _> = scene
        .points
        .iter()
        .map(|(id, x, y)| (id, (*x, *y)))
        .collect();
    let cells = anchors
        .values()
        .map(|&(x, y)| (x as i32 / em, y as i32 / em))
        .collect();
    let selected = |id: &str| world.selected.as_deref() == Some(id);
    let mut placed = Vec::new();
    let budget =
        ((canvas.w as i64 / em as i64) * (canvas.h as i64 / em as i64) / 100).clamp(1, 64) as usize;
    for focus in [true, false] {
        for label in scene.labels.iter().filter(|l| selected(&l.id) == focus) {
            let (px, py) = anchors
                .get(&label.id)
                .copied()
                .unwrap_or((label.x, label.y));
            if !(0.0..canvas.w as f32).contains(&px) || !(0.0..canvas.h as f32).contains(&py) {
                continue;
            }
            let anchor = (px.round() as i32, py.round() as i32);
            if let Some(c) = caption(canvas, &placed, &cells, anchor, label, world) {
                placed.push(c);
            }
            if placed.len() >= budget {
                return placed;
            }
        }
    }
    placed
}

pub fn paint(pixels: &mut [u8], width: u32, height: u32, world: &World, scene: &Scene) {
    if !(80..=i32::MAX as u32 / 2).contains(&width)
        || !(32..=i32::MAX as u32 / 2).contains(&height)
        || u64::from(width) * u64::from(height) > (pixels.len() / 4) as u64
    {
        return;
    }
    let (ink, halo) = if world.style.paper {
        (GRAPHITE, WHITE)
    } else {
        (WHITE, GRAPHITE)
    };
    let mut canvas = Canvas {
        pixels,
        w: width as i32,
        h: height as i32,
        em: (height.min(width) / 45).clamp(13, 64) as i32,
        ink,
        halo,
        accent: world.style.accent.map(srgb),
    };
    let placed = annotate(&mut canvas, world, scene);
    canvas.clock(world.time, &placed);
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
        assert!(pixels[..320 * 60 * 4].iter().all(|&v| v == 255));
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[..3] == [255, 153, 85])
        );
    }

    #[test]
    fn dense_labels_keep_plates_and_leaders_separate() {
        let canvas = Canvas {
            pixels: &mut [],
            w: 640,
            h: 360,
            em: 13,
            ink: WHITE,
            halo: GRAPHITE,
            accent: WHITE,
        };
        let mut placed = vec![];
        let cells = HashSet::new();
        for x in (100..500).step_by(5) {
            if let Some(c) = place(&canvas, &placed, &cells, (x, 180), (65, 18), false) {
                for other in &placed {
                    assert!(!c.plate.overlaps(other.plate, 0));
                    assert!(!c.plate.overlaps(other.leader, 0));
                    assert!(!other.plate.overlaps(c.leader, 0));
                    assert!(!other.leader.overlaps(c.leader, 0));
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
        assert!(
            expected
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[..3] == [255, 153, 85])
        );
        assert_eq!(actual, expected);
    }

    #[test]
    fn centered_selection_can_use_a_horizontal_leader() {
        let mut scene = scene(&["W"]);
        scene.labels[0].x = 40.;
        let world = World {
            selected: Some("W".into()),
            ..World::default()
        };
        let mut pixels = vec![0; 80 * 32 * 4];
        paint(&mut pixels, 80, 32, &world, &scene);
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[..3] == [255, 153, 85])
        );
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
    fn only_explicit_valid_geography_is_shown() {
        let mut e = Entity {
            position: [0., 1., 0.],
            ..Entity::default()
        };
        assert!(coordinates(&e).is_none());
        e.data = serde_json::json!({"latitude":-12.25,"longitude":-100.});
        assert_eq!(coordinates(&e).unwrap(), "12.25°S  100.00°W");
        e.data = serde_json::json!({"lat":105,"lon":1});
        assert!(coordinates(&e).is_none());
    }

    #[test]
    fn no_static_hud_and_clock_only_in_lower_right() {
        let mut pixels = vec![0; 320 * 160 * 4];
        let mut world = World::default();
        paint(&mut pixels, 320, 160, &world, &Scene::default());
        assert!(pixels.iter().all(|&p| p == 0));
        world.time = -15.25;
        paint(&mut pixels, 320, 160, &world, &Scene::default());
        assert!(pixels[..320 * 120 * 4].iter().all(|&p| p == 0));
        assert!(pixels.iter().any(|&p| p > 0));
    }
}
