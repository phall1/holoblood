use crate::model::World;
use anyhow::{Result, ensure};
use glam::{DVec2, DVec3};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

fn graph_members(world: &World) -> Result<BTreeSet<String>> {
    let mut members = BTreeSet::new();
    for (id, e) in &world.entities {
        if matches!(e.kind.as_str(), "node" | "track" | "panel")
            || !e.links.is_empty()
            || e.data["graph_position"].is_array()
        {
            members.insert(id.clone());
        }
        for target in &e.links {
            ensure!(
                world.entities.contains_key(target),
                "{id} links to missing entity {target}"
            );
            members.insert(target.clone());
        }
    }
    Ok(members)
}

#[derive(Clone, Copy)]
enum Space {
    Volume,
    Plane,
}

/// Lay out graph entities and both endpoints of links in three dimensions.
pub fn layout(world: &mut World, steps: u32) -> Result<()> {
    arrange(world, steps, Space::Volume)
}

/// Use the original XY force layout with graph depth fixed at zero.
pub fn planar(world: &mut World, steps: u32) -> Result<()> {
    arrange(world, steps, Space::Plane)
}

fn arrange(world: &mut World, steps: u32, space: Space) -> Result<()> {
    if steps == 0 {
        return Ok(());
    }
    let members = graph_members(world)?;
    let n = members.len();
    if n == 0 {
        return Ok(());
    }
    // Bound quadratic work before mutating the world.
    ensure!(
        (n as u128).pow(2) * u128::from(steps) <= 200_000_000,
        "graph layout too large: reduce steps or graph size"
    );
    let index: BTreeMap<_, _> = members
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let mut edges = BTreeSet::new();
    for (id, &i) in &index {
        let e = &world.entities[id];
        ensure!(
            e.data.is_null() || e.data.is_object(),
            "{id}: graph layout needs object data"
        );
        for target in &e.links {
            let j = index[target];
            if i != j {
                edges.insert((i.min(j), i.max(j)));
            }
        }
    }
    let positions = solve(n, &edges, steps, space);
    for (id, i) in index {
        let p = positions[i];
        world.entities.get_mut(&id).unwrap().data["graph_position"] = json!(p.to_array());
    }
    Ok(())
}

fn seed(i: usize, n: usize, space: Space) -> DVec3 {
    // Sorted IDs on a Fibonacci sphere or a golden-angle disk. Planar seeds
    // stay in the XY plane because every force is a linear combination of them.
    let direction = DVec2::from_angle(i as f64 * 2.399963229728653);
    match space {
        Space::Plane => (direction * (i as f64 / n as f64).sqrt()).extend(0.0),
        Space::Volume => {
            let z = 1.0 - (2.0 * i as f64 + 1.0) / n as f64;
            (direction * (1.0 - z * z).sqrt()).extend(z)
        }
    }
}

fn solve(n: usize, edges: &BTreeSet<(usize, usize)>, steps: u32, space: Space) -> Vec<DVec3> {
    if n == 1 {
        return vec![DVec3::ZERO];
    }
    let mut points: Vec<_> = (0..n).map(|i| seed(i, n, space)).collect();
    // Natural link length scales with area or volume available per vertex.
    let k = match space {
        Space::Plane => (4. / n as f64).sqrt(),
        Space::Volume => (8. / n as f64).cbrt(),
    };
    let mut forces = vec![DVec3::ZERO; n];
    for step in 0..steps {
        for i in 0..n {
            forces[i] = -points[i] * 0.15;
            for j in 0..i {
                let d = points[i] - points[j];
                let repulsion = d * (k * k / d.length_squared().max(1e-12));
                forces[i] += repulsion;
                forces[j] -= repulsion;
            }
        }
        for &(i, j) in edges {
            let d = points[i] - points[j];
            let attraction = d * (d.length() / k);
            forces[i] -= attraction;
            forces[j] += attraction;
        }
        let cooling = 0.2 * f64::from(steps - step) / f64::from(steps);
        for (p, force) in points.iter_mut().zip(&forces) {
            *p += force.clamp_length_max(cooling);
        }
    }
    let center = points.iter().copied().sum::<DVec3>() / n as f64;
    let radius = points
        .iter()
        .map(|p| p.distance(center))
        .fold(1e-6, f64::max);
    for p in &mut points {
        *p = (*p - center) * (1.25 / radius);
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tetrahedron() -> World {
        serde_json::from_value(json!({"entities":{
            "a":{"kind":"node","links":["b","c","d"]},
            "b":{"kind":"node","links":["c","d"]},
            "c":{"kind":"node","links":["d"]},
            "d":{"kind":"node"}
        }}))
        .unwrap()
    }

    fn positions(world: &World) -> Vec<DVec3> {
        world
            .entities
            .values()
            .map(|e| {
                DVec3::from_array(serde_json::from_value(e.data["graph_position"].clone()).unwrap())
            })
            .collect()
    }

    #[test]
    fn default_spans_volume_and_planar_clears_depth() {
        let mut w = tetrahedron();
        layout(&mut w, 80).unwrap();
        let p = positions(&w);
        let normal = (p[1] - p[0]).cross(p[2] - p[0]);
        assert!(normal.dot(p[3] - p[0]).abs() > 0.1);
        assert!(p.iter().all(|v| v.length() <= 1.250001));
        let first = w.clone();
        planar(&mut w, 80).unwrap();
        let flat = positions(&w);
        assert!(flat.iter().all(|v| v.z == 0.0));
        assert!(flat[0].distance(flat[1]) > 0.1);
        layout(&mut w, 80).unwrap();
        assert_eq!(w, first);
    }

    #[test]
    fn link_attraction_changes_depth() {
        let free = solve(6, &BTreeSet::new(), 60, Space::Volume);
        let linked = solve(6, &BTreeSet::from([(0, 5)]), 60, Space::Volume);
        assert!((linked[0].z - linked[5].z).abs() < (free[0].z - free[5].z).abs());
        assert!(linked[0].distance(linked[5]) < free[0].distance(free[5]));
    }

    #[test]
    fn zero_steps_and_excessive_work_leave_world_untouched() {
        let mut w = tetrahedron();
        let original = w.clone();
        for run in [layout, planar] {
            run(&mut w, 0).unwrap();
            assert_eq!(w, original);
            assert!(run(&mut w, u32::MAX).is_err());
            assert_eq!(w, original);
        }
    }
}
