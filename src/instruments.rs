//! Spatial instruments operate in atlas coordinates, independent of camera and graph layout.
use crate::model::{Entity, World, validate};
use anyhow::{Context, Result, ensure};
use glam::DVec3;
use serde::Deserialize;
use serde_json::{Value, json};

fn points(entity: &Entity) -> Result<Vec<DVec3>> {
    let rows = entity.data["points"]
        .as_array()
        .context("expected points")?;
    ensure!(!rows.is_empty(), "empty geometry");
    rows.iter()
        .map(|row| Ok(DVec3::from_array(<[f64; 3]>::deserialize(row)?)))
        .collect()
}

// Local vertices can be offset from an object's origin, or share the same origin
// across an entire assembly. Give each part equal weight, regardless of tessellation.
fn center(entity: &Entity) -> Result<DVec3> {
    let origin = DVec3::from_array(entity.position.map(f64::from));
    if !matches!(entity.kind.as_str(), "mesh" | "path") {
        return Ok(origin);
    }
    let vertices = points(entity)?;
    Ok(origin + vertices.iter().copied().sum::<DVec3>() / vertices.len() as f64)
}

/// Great-circle distances project both centers onto a unit sphere around the origin.
/// The origin itself has no direction, so its angular measurements are null.
pub fn measure(world: &World, a: &str, b: &str) -> Result<Value> {
    let sampled = crate::motion::sample(world);
    let world = sampled.as_ref();
    let lookup = |id: &str| {
        let entity = world
            .entities
            .get(id)
            .with_context(|| format!("unknown entity {id}"))?;
        let position = crate::scene::observed_position(world, entity)
            .with_context(|| format!("no physical position for {id} at {}", world.time))?;
        if entity.kind == "track" {
            return Ok(DVec3::from_array(position.map(f64::from)));
        }
        center(entity)
    };
    let (from, to) = (lookup(a)?, lookup(b)?);
    let angle = (from != DVec3::ZERO && to != DVec3::ZERO)
        .then(|| from.cross(to).length().atan2(from.dot(to)));
    Ok(json!({
        "a": a, "b": b, "from": from.to_array(), "to": to.to_array(),
        "delta": (to - from).to_array(), "distance": from.distance(to),
        "great_circle_radians": angle, "great_circle_degrees": angle.map(f64::to_degrees),
        "great_circle_km": angle.map(|r| r * 6371.0088)
    }))
}

// Clip a convex polygon against one half-space, preserving winding. Strict
// crossings avoid emitting an endpoint twice when it lies on the plane.
fn clip(input: &[DVec3], axis: usize, plane: f64, sign: f64, output: &mut Vec<DVec3>) {
    output.clear();
    let Some(mut prev) = input.last().copied() else {
        return;
    };
    for &next in input {
        let a = prev[axis] - plane;
        let b = next[axis] - plane;
        if a * b < 0.0 {
            let mut hit = prev.lerp(next, a / (a - b));
            hit[axis] = plane;
            output.push(hit);
        }
        if sign * b >= 0.0 {
            output.push(next);
        }
        prev = next;
    }
}

fn slice_mesh(entity: &mut Entity, axis: usize, low: f32, high: f32) -> Result<bool> {
    let mut vertices = points(entity)?;
    ensure!(vertices.len().is_multiple_of(3), "expected triangles");
    let offset = entity.position[axis];
    let min = f64::from(low) - f64::from(offset);
    let max = f64::from(high) - f64::from(offset);
    // Match the renderer's f32 addition on the boundary, keeping f64 for intersections.
    for p in &mut vertices {
        let world = offset + p[axis] as f32;
        if world == low || world == high {
            p[axis] = f64::from(world) - f64::from(offset);
        }
    }
    if vertices.iter().all(|p| (min..=max).contains(&p[axis])) {
        return Ok(false);
    }
    let mut result = Vec::new();
    let mut first = Vec::with_capacity(4);
    let mut polygon = Vec::with_capacity(5);
    for triangle in vertices.as_chunks::<3>().0 {
        clip(triangle, axis, min, 1., &mut first);
        clip(&first, axis, max, -1., &mut polygon);
        for i in 2..polygon.len() {
            result.extend([polygon[0], polygon[i - 1], polygon[i]].map(|v| v.to_array()));
        }
    }
    // Empty geometry is invalid. Retain it on hidden objects, including their links.
    if result.is_empty() {
        entity.hidden = true;
    } else {
        entity.data["points"] = json!(result);
    }
    Ok(true)
}

/// Clip visible meshes and hide nodes outside an inclusive slab. Returns changed entities.
pub fn slice(world: &mut World, axis: &str, min: f32, max: f32) -> Result<usize> {
    let axis = ["x", "y", "z"]
        .iter()
        .position(|s| s.eq_ignore_ascii_case(axis))
        .context("expected axis x, y or z")?;
    ensure!(
        min.is_finite() && max.is_finite() && min <= max,
        "invalid slice bounds"
    );
    let mut next = world.clone();
    let mut count = 0;
    for entity in next.entities.values_mut().filter(|e| !e.hidden) {
        match entity.kind.as_str() {
            "mesh" => count += usize::from(slice_mesh(entity, axis, min, max)?),
            "node" if !(min..=max).contains(&entity.position[axis]) => {
                entity.hidden = true;
                count += 1;
            }
            _ => {}
        }
    }
    validate(&next)?;
    *world = next;
    Ok(count)
}

/// Scale the separation of visible part centers, preserving local geometry.
/// A factor of one is the identity. Returns the number of moved parts.
pub fn explode(world: &mut World, factor: f32) -> Result<usize> {
    ensure!(
        factor.is_finite() && factor >= 0.,
        "expected a finite nonnegative factor"
    );
    let mut next = world.clone();
    let parts = next
        .entities
        .values_mut()
        .filter(|e| !e.hidden && matches!(e.kind.as_str(), "node" | "mesh" | "path"))
        .map(|e| Ok((center(e)?, e)))
        .collect::<Result<Vec<_>>>()?;
    if parts.is_empty() {
        return Ok(0);
    }
    let centroid = parts.iter().map(|(p, _)| *p).sum::<DVec3>() / parts.len() as f64;
    let mut count = 0;
    for (p, entity) in parts {
        let displacement = (p - centroid) * (f64::from(factor) - 1.);
        let origin = DVec3::from_array(entity.position.map(f64::from));
        let position = (origin + displacement).as_vec3().to_array();
        count += usize::from(position != entity.position);
        entity.position = position;
    }
    validate(&next)?;
    *world = next;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(entities: Value) -> World {
        serde_json::from_value(json!({"entities":entities})).unwrap()
    }

    #[test]
    fn distance_and_projected_arc() {
        let w = world(json!({
            "a":{"kind":"node","position":[3,0,0]},
            "b":{"kind":"node","position":[0,4,0]},
            "o":{"kind":"node"}
        }));
        let m = measure(&w, "a", "b").unwrap();
        assert_eq!(m["distance"], 5.);
        assert_eq!(m["great_circle_degrees"], 90.);
        assert!((m["great_circle_km"].as_f64().unwrap() - 10007.56).abs() < 0.01);
        assert!(measure(&w, "o", "b").unwrap()["great_circle_radians"].is_null());
        assert!(measure(&w, "a", "missing").is_err());
    }

    #[test]
    fn clips_both_planes_in_local_space_and_preserves_winding() {
        let mut w = world(json!({
            "part":{"kind":"mesh","position":[10,0,0],"data":{"points":[[-2,0,0],[2,0,0],[0,2,0]]}},
            "away":{"kind":"mesh","data":{"points":[[0,0,0],[1,0,0],[1,1,0]]}},
            "edge":{"kind":"node","position":[11,0,0]},
            "outside":{"kind":"node","links":["away"]}
        }));
        assert_eq!(slice(&mut w, "x", 9., 11.).unwrap(), 3);
        assert!(w.entities["away"].hidden && w.entities["outside"].hidden);
        assert!(!w.entities["edge"].hidden);
        let p = points(&w.entities["part"]).unwrap();
        assert_eq!(p.len(), 9);
        assert!(p.iter().all(|v| v.x.abs() <= 1.));
        let area: f64 = p
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let area = (t[1] - t[0]).cross(t[2] - t[0]).z / 2.;
                assert!(area > 0.);
                area
            })
            .sum();
        assert_eq!(area, 3.);
        assert_eq!(slice(&mut w, "x", 9., 11.).unwrap(), 0);
    }

    #[test]
    fn decimal_plane_retains_coplanar_face_and_node() {
        let mut w = world(json!({
            "face":{"kind":"mesh","data":{"points":[[0,0,0.7],[1,0,0.7],[0,1,0.7]]}},
            "node":{"kind":"node","position":[0,0,0.7]}
        }));
        let before = w.clone();
        assert_eq!(slice(&mut w, "z", 0.7, 0.7).unwrap(), 0);
        assert_eq!(w, before);
    }

    #[test]
    fn explode_translates_local_geometry_once() {
        let mut w = world(json!({
            "left":{"kind":"mesh","data":{"points":[[-3,0,0],[-1,0,0],[-2,0,0]]}},
            "middle":{"kind":"node"},
            "right":{"kind":"path","position":[1,0,0],"data":{"points":[[0,0,0],[2,0,0]]}},
            "hidden":{"kind":"node","hidden":true,"position":[90,0,0]}
        }));
        let before = w.clone();
        assert_eq!(explode(&mut w, 2.).unwrap(), 2);
        assert_eq!(measure(&w, "left", "right").unwrap()["distance"], 8.);
        for id in ["left", "right"] {
            assert_eq!(w.entities[id].data, before.entities[id].data);
        }
        assert_eq!(before.entities["hidden"], w.entities["hidden"]);
    }

    #[test]
    fn invalid_operations_leave_world_intact() {
        let mut w = world(json!({"a":{"kind":"node"},"b":{"kind":"node","position":[0,2,0]}}));
        let before = w.clone();
        assert!(slice(&mut w, "t", 0., 1.).is_err());
        assert!(slice(&mut w, "y", 1., 0.).is_err());
        assert!(explode(&mut w, f32::MAX).is_err());
        assert!(explode(&mut w, -1.).is_err());
        assert_eq!(before, w);
    }
}
