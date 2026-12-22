use super::{Projection, World, scene};
use crate::model::{Camera, Entity};
use glam::{Vec2, Vec3};
use std::collections::{HashMap, HashSet};

// Give a dense overview a bounded marker and edge budget before tessellation.
// Keep exact entity IDs for picking; the rail always uses the complete world.
const MAX_MARKERS: usize = 1800;
const MAX_LINKS: usize = 2400;
const BACKDROP: &str = "/room/globe"; // '/' cannot occur in a session ID.

impl Projection {
    pub(super) fn build(world: &World, size: [u32; 2], scale: f32) -> Self {
        let sampled = world.entities.len() > MAX_MARKERS && world.view != "field";
        let mut scene = if sampled {
            let sampled = crate::motion::sample(world);
            let overview = overview(&sampled, size, scale);
            scene::build(&overview, size[0], size[1])
        } else {
            scene::build(world, size[0], size[1])
        };
        scene.points.retain(|(id, _, _)| id != BACKDROP);
        Self {
            scene,
            sampled,
            size,
            scale,
        }
    }
}

// Match scene::Frame's perspective for binning only. Scene still performs
// final projection, horizon tests, clipping, marker placement and picking.
fn bins(camera: &Camera, size: [u32; 2], scale: f32) -> impl Fn(Vec3) -> Option<(i32, i32)> {
    let (s, c) = camera.yaw.sin_cos();
    let (p, q) = camera.pitch.sin_cos();
    let forward = -Vec3::new(s * q, p, c * q);
    let right = Vec3::new(c, 0., -s);
    let up = right.cross(forward);
    let eye = Vec3::from(camera.target) - forward * camera.distance;
    let half = Vec2::new(size[0] as f32, size[1] as f32) * 0.5;
    let step = (half.x * half.y * 4. / MAX_MARKERS as f32)
        .sqrt()
        .max(13. * scale);
    move |point| {
        let v = point - eye;
        let depth = v.dot(forward);
        let xy = Vec2::new(v.dot(right), v.dot(up)) * (half.min_element() * 2.45 / depth);
        if depth < 0.001 || xy.abs().cmpgt(half).any() {
            return None;
        }
        let tile = ((xy + half) / step).floor();
        Some((tile.x as i32, tile.y as i32))
    }
}

pub(super) fn anchor(world: &World, e: &Entity) -> Option<Vec3> {
    if world.view != "graph" {
        return scene::observed_position(world, e).map(Vec3::from);
    }
    let fallback = if e.data["graph_only"] == true {
        e.position
    } else {
        scene::observed_position(world, e)?
    };
    Some(super::views::graph_position(e).unwrap_or(Vec3::from(fallback)))
}

fn backdrop(world: &World) -> bool {
    matches!(world.view.as_str(), "" | "atlas")
        && world.entities.len() > MAX_MARKERS
        && world.density.is_none()
        && !world.entities.values().any(|e| e.kind == "globe")
        && world.entities.values().any(|e| e.data["geo"] == true)
}

pub(super) fn globe_camera(world: &World) -> bool {
    world.atlas_density().is_some() || backdrop(world) || unit_globe(world)
}

pub(super) fn unit_globe(world: &World) -> bool {
    matches!(world.view.as_str(), "" | "atlas")
        && world.entities.values().any(|e| {
            e.kind == "globe" && !e.hidden && e.position == [0.; 3] && matches!(e.size, 0. | 1.)
        })
}

fn overview(world: &World, size: [u32; 2], scale: f32) -> World {
    let mut out = World {
        style: world.style,
        time: world.time,
        speed: world.speed,
        view: world.view.clone(),
        camera: world.camera.clone(),
        selected: world.selected.clone(),
        density: world.atlas_density().cloned(),
        ..Default::default()
    };
    let globe = backdrop(world);
    if globe {
        out.entities.insert(
            BACKDROP.into(),
            Entity {
                kind: "globe".into(),
                ..Default::default()
            },
        );
    }
    populate(world, &mut out, size, scale, globe);
    trim_edges(&mut out);
    out
}

fn populate(world: &World, out: &mut World, size: [u32; 2], scale: f32, globe: bool) {
    let bin = bins(&world.camera, size, scale);
    let mut tiles = HashMap::new();
    let outgoing: HashSet<_> = world
        .selected
        .as_ref()
        .and_then(|id| world.entities.get(id))
        .into_iter()
        .flat_map(|e| &e.links)
        .collect();
    for (id, e) in &world.entities {
        if !matches!(e.kind.as_str(), "node" | "track") || world.selected.as_ref() == Some(id) {
            out.entities.insert(id.clone(), e.clone());
            continue;
        }
        let Some(point) = visible_anchor(world, e, globe) else {
            continue;
        };
        let Some(tile) = bin(point) else { continue };
        // Prefer direct neighbors, then connected nodes. Stable map order
        // breaks ties, so markers stay put while playback advances.
        let neighbor = outgoing.contains(id)
            || world
                .selected
                .as_ref()
                .is_some_and(|key| e.links.contains(key));
        let priority = (neighbor, e.kind == "track", !e.links.is_empty());
        let slot = tiles.entry(tile).or_insert((priority, id, e));
        if priority > slot.0 {
            *slot = (priority, id, e);
        }
    }
    for (_, id, e) in tiles.into_values() {
        out.entities.insert(id.clone(), e.clone());
    }
}

fn visible_anchor(world: &World, e: &Entity, globe: bool) -> Option<Vec3> {
    if e.hidden || e.data["missing"] == true || e.data["properties"]["missing"] == true {
        return None;
    }
    let point = anchor(world, e)?;
    if globe && e.data["geo"] == true && behind_earth(&world.camera, point) {
        return None;
    }
    Some(point)
}

pub(super) fn behind_earth(camera: &Camera, point: Vec3) -> bool {
    let (s, c) = camera.yaw.sin_cos();
    let (p, q) = camera.pitch.sin_cos();
    let eye = Vec3::from(camera.target) + Vec3::new(s * q, p, c * q) * camera.distance;
    eye.length_squared() > 1. && eye.dot(point) < 1. - 4. * f32::EPSILON
}

fn trim_edges(world: &mut World) {
    let visible: HashSet<_> = world.entities.keys().cloned().collect();
    let mut remaining = MAX_LINKS;
    let mut entities: Vec<_> = world.entities.iter_mut().collect();
    entities.sort_by_key(|(id, _)| world.selected.as_ref() != Some(*id));
    for (_, e) in entities {
        e.links.retain(|id| visible.contains(id));
        e.links.truncate(remaining);
        remaining -= e.links.len();
    }
}
