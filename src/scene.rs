//! CPU projection and tessellation. `data` keys (all optional except geometry):
//! - `graph_position`: [x,y,z] overrides the anchor in graph view.
//! - `points`: local XYZ triples for paths and triangle-list meshes.
//! - `samples`: ascending [seconds,x,y,z] track keys, local to position.
//!   Observed tracks start at the first fix. `interpolation: "step"` holds
//!   each fix without drawing a connecting trail. `trail` is history in seconds.
//! - `graph_only: true`: entity has no physical position.
//! - `values`: rectangular rows of heights for a surface, rows along +Z,
//!   columns along +X. `amplitude` scales heights (default 1).
//! - `tilt`: ring inclination around X in radians; `speed`: radians/sec
//!   for ring sweep and particle motion. `count`: particles (1..4096).
//! - `land`: false hides the Earth texture. `graticule` overrides the world grid.
//! - `width`, `height`: panel dimensions in pixels.
//! - `missing: true` suppresses an unavailable observation. `uncertainty_km`
//!   is a horizontal great-circle radius on Earth. Both keys can also live
//!   in GeoJSON `properties`. Unknown confidence or time never implies either.

use crate::model::{Camera, Entity, World};
use glam::{Vec2, Vec3, Vec4};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::{PI, TAU};

mod atlas;
mod field;
mod horizon;
mod occlusion;

#[derive(Debug, Default)]
pub struct Scene {
    pub style: crate::style::Style,
    pub earth: Option<crate::earth::Globe>,
    pub density: Option<crate::density::Layer>,
    pub clouds: Vec<crate::compute::Cloud>,
    pub truncated: bool,
    pub vertices: Vec<Vertex>,
    pub labels: Vec<Label>,
    pub points: Vec<(String, f32, f32)>,
}

#[derive(Clone, Debug)]
pub struct Label {
    pub id: String,
    pub text: String,
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

const MAX_TRIANGLES: usize = 160_000;
const GLOBE_COST: usize = 24_000;
const MAX_POINTS: usize = 16_384;
const NEAR: f32 = 0.001;

pub(crate) struct Frame {
    style: crate::style::Style,
    truncated: bool,
    pub(crate) eye: Vec3,
    pub(crate) right: Vec3,
    pub(crate) up: Vec3,
    pub(crate) forward: Vec3,
    pub(crate) half: Vec2,
    pub(crate) focal: f32,
    pub(crate) time: f64,
    triangles: Vec<[Vertex; 3]>,
    // Screen position, and the entity's own triangles, which never hide it.
    anchors: Vec<(Vec3, std::ops::Range<usize>)>,
    opaque_faces: Vec<std::ops::Range<usize>>,
    horizons: Vec<horizon::Globe>,
}

impl Frame {
    fn new(camera: &Camera, width: u32, height: u32, time: f64) -> Self {
        let (s, c) = camera.yaw.sin_cos();
        let (p, q) = camera.pitch.sin_cos();
        let forward = -Vec3::new(s * q, p, c * q);
        let right = Vec3::new(c, 0., -s);
        let half = Vec2::new(width as f32, height as f32) * 0.5;
        Self {
            style: Default::default(),
            truncated: false,
            eye: Vec3::from(camera.target) - forward * camera.distance,
            right,
            up: right.cross(forward),
            forward,
            half,
            focal: half.min_element() * 2.45,
            time,
            triangles: Vec::new(),
            anchors: Vec::new(),
            opaque_faces: Vec::new(),
            horizons: Vec::new(),
        }
    }

    // Pixel coordinates with positive Y up, origin at viewport center.
    fn project(&self, point: Vec3) -> Option<Vec3> {
        let v = point - self.eye;
        let z = v.dot(self.forward);
        if z < NEAR {
            return None;
        }
        let xy = Vec2::new(v.dot(self.right), v.dot(self.up)) * (self.focal / z);
        // Reciprocal eye depth interpolates linearly in screen space.
        let projected = xy.extend(1. - NEAR / z);
        projected.is_finite().then_some(projected)
    }

    fn angle(&self, rate: f64) -> f32 {
        (self.time * rate % std::f64::consts::TAU) as f32
    }

    fn full(&self) -> bool {
        self.triangles.len() >= MAX_TRIANGLES
    }

    fn triangle(&mut self, points: [Vec3; 3], rgb: Vec3, alpha: [f32; 3]) {
        self.truncated |= self.full();
        if self.full() || !points.iter().all(|p| p.is_finite()) {
            return;
        }
        let [a, b, c] = points;
        let outside = a.min(b).min(c).max(-a.max(b).max(c)).truncate();
        if outside.cmpgt(self.half).any() {
            return;
        }
        if points
            .iter()
            .any(|p| p.truncate().abs().cmpgt(self.half).any())
        {
            self.clip(points, alpha, rgb);
            return;
        }
        self.triangles.push(std::array::from_fn(|i| Vertex {
            pos: (points[i] / self.half.extend(1.)).to_array(),
            color: rgb.extend(alpha[i].clamp(0., 1.)).to_array(),
        }));
    }

    // Sutherland–Hodgman clipping, with opacity in w. Clipping a convex
    // triangle against four half-planes produces at most seven vertices.
    fn clip(&mut self, points: [Vec3; 3], alpha: [f32; 3], rgb: Vec3) {
        let mut poly = [Vec4::ZERO; 8];
        for i in 0..3 {
            poly[i] = points[i].extend(alpha[i]);
        }
        let mut n = 3;
        for (axis, limit) in [
            (0, self.half.x),
            (0, -self.half.x),
            (1, self.half.y),
            (1, -self.half.y),
        ] {
            let input = poly;
            let mut a = input[n - 1];
            let len = n;
            n = 0;
            for &b in &input[..len] {
                let inside = |v: Vec4| v[axis] * limit.signum() <= limit.abs();
                if inside(a) != inside(b) {
                    poly[n] = a.lerp(b, (limit - a[axis]) / (b[axis] - a[axis]));
                    poly[n][axis] = limit;
                    n += 1;
                }
                if inside(b) {
                    poly[n] = b;
                    n += 1;
                }
                a = b;
            }
            if n < 3 {
                return;
            }
        }
        for i in 2..n {
            let tri = [poly[0], poly[i - 1], poly[i]];
            let extent = self.half.extend(1.);
            self.triangle(
                tri.map(|v| v.truncate().clamp(-extent, extent)),
                rgb,
                tri.map(|v| v.w),
            );
        }
    }

    fn line(&mut self, a: Vec3, b: Vec3, rgb: Vec3, alpha: f32, width: f32) {
        if let (Some(a), Some(b)) = (self.project(a), self.project(b)) {
            self.stroke(a, b, rgb, alpha, width);
        }
    }

    fn stroke(&mut self, a: Vec3, b: Vec3, rgb: Vec3, alpha: f32, width: f32) {
        let n = (b - a).truncate().perp().normalize_or_zero().extend(0.) * (width * 0.5);
        self.triangle([a - n, b - n, b + n], rgb, [alpha; 3]);
        self.triangle([a - n, b + n, a + n], rgb, [alpha; 3]);
    }

    fn dot(&mut self, p: Vec3, r: f32, rgb: Vec3, alpha: f32) {
        let x = Vec3::X * r;
        let y = Vec3::Y * r;
        self.triangle([p - x, p - y, p + x], rgb, [alpha; 3]);
        self.triangle([p - x, p + x, p + y], rgb, [alpha; 3]);
    }

    fn symbol(&mut self, p: Vec3, r: f32, rgb: Vec3, shape: Option<&str>) {
        let (sides, rotation) = match shape {
            Some("diamond") => return self.dot(p, r * 1.2, rgb, 1.),
            Some("triangle") => (3, PI * 0.5),
            Some("square") => (4, PI * 0.25),
            _ => (12, 0.),
        };
        let mut prev = p + polar(rotation) * r;
        for i in 1..=sides {
            let next = p + polar(rotation + TAU * i as f32 / sides as f32) * r;
            self.triangle([p, prev, next], rgb, [1.; 3]);
            prev = next;
        }
    }

    fn selection(&mut self, p: Vec3, r: f32) {
        let rgb = Vec3::from(self.style.accent);
        for i in 0..48 {
            let a = TAU * i as f32 / 48.;
            self.stroke(p + polar(a) * r, p + polar(a + TAU / 48.) * r, rgb, 1., 2.);
        }
    }
}

fn polar(a: f32) -> Vec3 {
    Vec2::from_angle(a).extend(0.)
}

fn ink(e: &Entity, style: crate::style::Style) -> Vec3 {
    let Some(hex) = e
        .color
        .strip_prefix('#')
        .filter(|s| s.len() == 6)
        .and_then(|s| u32::from_str_radix(s, 16).ok())
    else {
        return style.ink.into();
    };
    crate::style::linear(hex).into()
}

fn number(value: &Value) -> Option<f32> {
    value.as_f64().map(|n| n as f32).filter(|n| n.is_finite())
}

fn xyz(row: &Value, i: usize) -> Option<Vec3> {
    Some(Vec3::new(
        number(&row[i])?,
        number(&row[i + 1])?,
        number(&row[i + 2])?,
    ))
}

fn rows(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn radius(e: &Entity, default: f32) -> f32 {
    if e.size > 0. { e.size } else { default }
}

fn track_at(e: &Entity, time: f64) -> Option<Vec3> {
    let samples = rows(&e.data["samples"]);
    let i = samples.partition_point(|s| s[0].as_f64().is_some_and(|t| t <= time));
    let step = e.data["interpolation"] == "step";
    if i == 0 && (e.status == "observed" || step) {
        return None;
    }
    let a = samples.get(i.saturating_sub(1))?;
    let t = a[0].as_f64()?;
    let start = xyz(a, 1)?;
    if step || t == time {
        return Some(start);
    }
    interpolate(start, t, samples.get(i), time)
}

fn interpolate(start: Vec3, t: f64, next: Option<&Value>, time: f64) -> Option<Vec3> {
    let Some(b) = next else {
        return Some(start);
    };
    let dt = b[0].as_f64()? - t;
    if dt <= 0. {
        return Some(start);
    }
    Some(start.lerp(xyz(b, 1)?, ((time - t) / dt).clamp(0., 1.) as f32))
}

fn anchor(e: &Entity, w: &World) -> Vec3 {
    if w.view == "graph"
        && let Some(p) = xyz(&e.data["graph_position"], 0)
    {
        return p;
    }
    if e.kind == "track" {
        return Vec3::from(position(e, w));
    }
    Vec3::from(e.position)
}

/// Physical coordinates at the cursor, independent of camera, visibility and graph layout.
pub fn observed_position(w: &World, e: &Entity) -> Option<[f32; 3]> {
    if e.data["graph_only"] == true || !available(e) {
        return None;
    }
    let mut p = Vec3::from(e.position);
    if e.kind == "track" {
        p += track_at(e, w.time)?;
    }
    p.is_finite().then(|| p.to_array())
}

/// Compatibility accessor. Use `observed_position` to distinguish absent fixes.
pub fn position(e: &Entity, w: &World) -> [f32; 3] {
    observed_position(w, e).unwrap_or(e.position)
}

pub(crate) fn available(e: &Entity) -> bool {
    if e.data["missing"] == true || e.data["properties"]["missing"] == true {
        return false;
    }
    // Direct build() calls can precede validation. Missing measurements
    // must never become a zero or a synthetic wave.
    e.kind != "surface" || measured_surface(e)
}

fn measured_surface(e: &Entity) -> bool {
    let Some(values) = e.data.get("values") else {
        return e.status != "observed";
    };
    let cols = rows(&values[0]).len();
    cols >= 2
        && rows(values).len() >= 2
        && rows(values)
            .iter()
            .all(|row| rows(row).len() == cols && rows(row).iter().all(|v| number(v).is_some()))
}

fn present(w: &World, e: &Entity) -> bool {
    if e.hidden {
        return false;
    }
    if w.view == "graph" && e.data["graph_only"] == true {
        return available(e) && (e.kind != "track" || track_at(e, w.time).is_some());
    }
    observed_position(w, e).is_some()
}

fn visible(e: &Entity, w: &World, incoming: bool) -> bool {
    if !present(w, e) {
        return false;
    }
    match w.view.as_str() {
        "graph" => {
            matches!(e.kind.as_str(), "node" | "track" | "panel")
                || incoming
                || e.data["graph_only"] == true
                || !e.links.is_empty()
                || e.data["graph_position"].is_array()
        }
        "field" => matches!(
            e.kind.as_str(),
            "surface" | "grid" | "node" | "track" | "path" | "mesh" | "panel"
        ),
        _ => true,
    }
}

impl Frame {
    fn links(
        &mut self,
        targets: &BTreeMap<&str, (Vec3, Vec3)>,
        selection: Option<&str>,
        source: &str,
        e: &Entity,
        (p, rgb): (Vec3, Vec3),
        budget: &mut usize,
    ) {
        for id in &e.links {
            if *budget == 0 || self.full() {
                self.truncated = true;
                break;
            }
            *budget -= 1;
            let Some(&(end, target)) = targets.get(id.as_str()) else {
                continue;
            };
            let active = selection == Some(source) || selection == Some(id);
            let (tint, opacity, width) = if active {
                (self.style.accent.into(), 0.94, 2.)
            } else {
                (rgb.lerp(target, 0.45), 0.32, 1.)
            };
            self.atlas_line(p, end, tint, opacity, width);
            if !self.style.motion {
                continue;
            }
            let phase = ((self.time * 0.24).fract() as f32 + p.x * 0.27 + p.y).rem_euclid(1.);
            self.atlas_line(
                p.lerp(end, (phase - 0.055).max(0.)),
                p.lerp(end, phase),
                tint,
                0.88,
                1.7,
            );
        }
    }

    fn geometry(&mut self, w: &World, e: &Entity, p: Vec3, rgb: Vec3) {
        if w.view == "graph" {
            return;
        }
        match e.kind.as_str() {
            "ring" => self.ring(p, radius(e, 1.), rgb, e),
            "particles" if !crate::compute::enabled(e) => self.particles(p, radius(e, 1.), rgb, e),
            "surface" | "grid" => self.field(p, radius(e, 1.), rgb, e),
            "path" => self.path(p, rgb, e),
            "mesh" => self.mesh(p, rgb, e),
            "track" => self.trail(w.time, p, rgb, e),
            _ => {}
        }
    }

    fn overlay(&mut self, scene: &mut Scene, w: &World, id: &str, e: &Entity, p: Vec3, rgb: Vec3) {
        let Some(screen) = self.atlas_project(p) else {
            return;
        };
        let xy = self.half + screen.truncate() * Vec2::new(1., -1.);
        if screen.truncate().abs().cmpgt(self.half).any() {
            return;
        }
        scene.points.push((id.to_owned(), xy.x, xy.y));
        self.anchors.push((screen, 0..0));
        let mut r = 4.;
        if e.kind == "panel" {
            self.panel(screen, rgb, e);
        } else if w.view == "graph" || matches!(e.kind.as_str(), "node" | "track") {
            r = (radius(e, 3.) * self.style.marker_scale).clamp(1., 96.);
            self.symbol(screen, r, rgb, e.data["symbol"].as_str());
            self.uncertainty(e, p, rgb);
        }
        if w.selected.as_deref() == Some(id) {
            self.selection(screen, r + 5.);
        }
        if !e.label.is_empty() {
            scene.labels.push(Label {
                id: id.to_owned(),
                text: e.label.clone(),
                x: xy.x + r + 5.,
                y: xy.y - 7.,
            });
        }
    }

    fn panel(&mut self, p: Vec3, rgb: Vec3, e: &Entity) {
        let x = Vec3::X * number(&e.data["width"]).unwrap_or(150.).clamp(24., 800.);
        let y = Vec3::Y * number(&e.data["height"]).unwrap_or(32.).clamp(12., 400.) * 0.5;
        self.triangle([p - y, p + x - y, p + x + y], rgb, [0.13, 0.02, 0.02]);
        self.triangle([p - y, p + x + y, p + y], rgb, [0.13, 0.02, 0.13]);
        self.stroke(p - y, p + y, rgb, 0.9, 2.5);
        for edge in [p - y, p + y] {
            self.stroke(edge, edge + x, rgb, 0.36, 1.);
        }
    }
}

fn graph_targets(world: &World) -> BTreeSet<&String> {
    if world.view != "graph" {
        return BTreeSet::new();
    }
    world
        .entities
        .values()
        .filter(|e| present(world, e))
        .flat_map(|e| &e.links)
        .collect()
}

fn cost(e: &Entity, view: &str) -> usize {
    if view == "graph" {
        return 0;
    }
    match e.kind.as_str() {
        "globe" => GLOBE_COST,
        "surface" => 10_000,
        "particles" if !crate::compute::enabled(e) => {
            e.data["count"].as_f64().unwrap_or(850.).clamp(1., 4096.) as usize
        }
        "ring" => 192,
        "grid" => 82,
        _ => 0,
    }
}

impl Frame {
    fn draw_entity(
        &mut self,
        scene: &mut Scene,
        world: &World,
        id: &str,
        e: &Entity,
        p: Vec3,
        rgb: Vec3,
    ) -> bool {
        if e.kind == "globe" && world.view != "graph" {
            let r = radius(e, 1.);
            if scene.earth.is_some() {
                self.globe(p, r, rgb, e);
            } else {
                scene.earth = Some(crate::earth::Globe::new(
                    &world.camera,
                    p.to_array(),
                    r,
                    e.data["land"] != false,
                ));
                if e.data["graticule"]
                    .as_bool()
                    .unwrap_or(self.style.graticule)
                {
                    self.graticule(p, r, rgb);
                }
            }
            return true;
        }
        let before = self.triangles.len();
        let clouds = scene.clouds.len();
        if world.view != "graph" && crate::compute::enabled(e) {
            self.truncated |= !crate::compute::append(&mut scene.clouds, id, e, self, rgb);
            if clouds == scene.clouds.len() {
                return false;
            }
        }
        let picks = scene.points.len();
        let labels = scene.labels.len();
        self.overlay(scene, world, id, e, p, rgb);
        self.geometry(world, e, p, rgb);
        if self.triangles.len() == before && scene.clouds.len() == clouds {
            scene.points.truncate(picks);
            self.anchors.truncate(picks);
            scene.labels.truncate(labels);
            return false;
        }
        for (_, own) in &mut self.anchors[picks..] {
            *own = before..self.triangles.len();
        }
        true
    }
}

pub fn build(world: &World, width: u32, height: u32) -> Scene {
    let mut scene = Scene::default();
    if width == 0 || height == 0 {
        return scene;
    }
    let sampled = crate::motion::sample(world);
    let world = sampled.as_ref();
    scene.density = world.atlas_density().map(|d| crate::density::Layer {
        grid: d.grid.clone(),
        camera: world.camera.clone(),
        width,
        height,
    });
    let mut frame = Frame::new(&world.camera, width, height, world.time);
    scene.style = world.style;
    frame.style = world.style;
    let mut links = MAX_POINTS;
    let incoming = graph_targets(world);
    let mut entities = world
        .entities
        .iter()
        .filter(|(id, e)| visible(e, world, incoming.contains(id)))
        .collect::<Vec<_>>();
    entities.sort_by_key(|&(id, e)| {
        (
            world.selected.as_ref() != Some(id),
            e.kind != "globe",
            !matches!(e.kind.as_str(), "node" | "panel" | "track"),
        )
    });
    frame.truncated = entities.len() > MAX_POINTS;
    entities.truncate(MAX_POINTS);
    // Charge procedural work even if projection rejects every triangle.
    let mut work = MAX_TRIANGLES * 2;
    entities.retain(|(_, e)| {
        let Some(remaining) = work.checked_sub(cost(e, &world.view)) else {
            frame.truncated = true;
            return false;
        };
        work = remaining;
        true
    });
    if matches!(world.view.as_str(), "" | "atlas") {
        frame.set_horizons(&entities, scene.density.is_some());
    }
    let mut targets = BTreeMap::new();
    for &(id, e) in &entities {
        if frame.full() {
            frame.truncated = true;
            break;
        }
        let p = anchor(e, world);
        let rgb = ink(e, world.style);
        if frame.draw_entity(&mut scene, world, id, e, p, rgb) && !frame.blocked(p) {
            targets.insert(id.as_str(), (p, rgb));
        }
    }
    for (id, e) in entities {
        if let Some(&(p, rgb)) = targets.get(id.as_str()) {
            frame.links(
                &targets,
                world.selected.as_deref(),
                id,
                e,
                (p, rgb),
                &mut links,
            );
        }
    }
    scene.truncated = frame.truncated;
    frame.occlude(&mut scene);
    frame.triangles.sort_unstable_by(|a, b| {
        let depth = |tri: &[Vertex; 3]| tri[0].pos[2] + tri[1].pos[2] + tri[2].pos[2];
        depth(b).total_cmp(&depth(a))
    });
    scene.vertices = frame.triangles.into_flattened();
    scene
}

#[cfg(test)]
mod tests;
