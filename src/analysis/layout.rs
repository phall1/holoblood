use crate::model::World;
use anyhow::{Result, ensure};
use glam::{DVec2, DVec3};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const WORK_LIMIT: u128 = 200_000_000;
const NEIGHBORS: usize = 64;
const SIZE_ERROR: &str = "graph layout too large: reduce steps or graph size";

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
/// Above the exact work limit, graphs with at least 2,000 members use
/// deterministic sampled repulsion. All links and steps are still evaluated.
pub fn layout(world: &mut World, steps: u32) -> Result<()> {
    arrange(world, steps, Space::Volume)
}

/// Use the same work limits and sampling as [`layout`] with depth fixed at zero.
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
    let index: BTreeMap<_, _> = members
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let edges = graph_edges(world, &index)?;
    let positions = solve(n, &edges, steps, space)?;
    for (id, i) in index {
        let p = positions[i];
        world.entities.get_mut(&id).unwrap().data["graph_position"] = json!(p.to_array());
    }
    Ok(())
}

fn graph_edges(world: &World, index: &BTreeMap<String, usize>) -> Result<BTreeSet<(usize, usize)>> {
    let mut edges = BTreeSet::new();
    for (id, &i) in index {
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
    Ok(edges)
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

fn sample_order(n: usize, links: usize, steps: u32) -> Result<Option<Vec<usize>>> {
    let rounds = u128::from(steps);
    if (n as u128).pow(2) * rounds <= WORK_LIMIT {
        return Ok(None);
    }
    // Count both endpoints of each sampled pair and each attraction.
    let pairs = n as u128 * NEIGHBORS as u128 + links as u128;
    ensure!(n >= 2000 && 2 * pairs * rounds <= WORK_LIMIT, SIZE_ERROR);
    Ok(Some((0..n).collect()))
}

fn repel(points: &[DVec3], forces: &mut [DVec3], i: usize, j: usize, strength: f64) {
    let d = points[i] - points[j];
    let repulsion = d * (strength / d.length_squared().max(1e-12));
    forces[i] += repulsion;
    forces[j] -= repulsion;
}

fn sampled_repulsion(
    points: &[DVec3],
    forces: &mut [DVec3],
    order: &mut [usize],
    k: f64,
    step: u32,
) {
    // Repeatable Fisher-Yates shuffle; vary the sample every iteration.
    let n = order.len();
    let mut state = u64::from(step) + 1;
    for i in (1..n).rev() {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let j = (u128::from(state) * (i + 1) as u128) >> 64;
        order.swap(i, j as usize);
    }
    // Each vertex interacts with its next and previous neighbors on the
    // shuffled ring. Evaluate each pair once and weight by inverse inclusion
    // probability to retain the original balance with exact link forces.
    let strength = k * k * (n - 1) as f64 / (2 * NEIGHBORS) as f64;
    for (at, &i) in order.iter().enumerate() {
        for offset in 1..=NEIGHBORS {
            repel(points, forces, i, order[(at + offset) % n], strength);
        }
    }
}

fn exact_repulsion(points: &[DVec3], forces: &mut [DVec3], k: f64) {
    for i in 0..points.len() {
        for j in 0..i {
            repel(points, forces, i, j, k * k);
        }
    }
}

fn solve(
    n: usize,
    edges: &BTreeSet<(usize, usize)>,
    steps: u32,
    space: Space,
) -> Result<Vec<DVec3>> {
    let mut order = sample_order(n, edges.len(), steps)?;
    if n == 1 {
        return Ok(vec![DVec3::ZERO]);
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
        }
        if let Some(order) = &mut order {
            sampled_repulsion(&points, &mut forces, order, k, step);
        } else {
            exact_repulsion(&points, &mut forces, k);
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
    normalize(&mut points);
    Ok(points)
}

fn normalize(points: &mut [DVec3]) {
    let center = points.iter().copied().sum::<DVec3>() / points.len() as f64;
    let radius = points
        .iter()
        .map(|p| p.distance(center))
        .fold(1e-6, f64::max);
    for p in points {
        *p = (*p - center) * (1.25 / radius);
    }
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
        let free = solve(6, &BTreeSet::new(), 60, Space::Volume).unwrap();
        let linked = solve(6, &BTreeSet::from([(0, 5)]), 60, Space::Volume).unwrap();
        assert!((linked[0].z - linked[5].z).abs() < (free[0].z - free[5].z).abs());
        assert!(linked[0].distance(linked[5]) < free[0].distance(free[5]));
    }

    #[test]
    fn sampled_plane_is_repeatable_and_attracts_linked_vertices() {
        let n = 8200;
        let edges = BTreeSet::from([(n - 2, n - 1)]);
        let p = solve(n, &edges, 3, Space::Plane).unwrap();
        assert!(p.iter().all(|v| v.z == 0.0 && v.length() <= 1.250001));
        assert!(p[n - 2].distance(p[n - 1]) < p[n - 4].distance(p[n - 3]));
        assert_eq!(p, solve(n, &edges, 3, Space::Plane).unwrap());
        assert_ne!(p, solve(n, &edges, 4, Space::Plane).unwrap());
    }

    #[test]
    fn work_limits_keep_exact_runs_and_charge_sampled_links() {
        assert!(sample_order(1999, 1453, 48).unwrap().is_none());
        assert!(sample_order(7000, 4000, 4).unwrap().is_none());
        assert!(sample_order(7000, 4000, 48).unwrap().is_some());
        assert!(sample_order(7000, 4000, 200).unwrap().is_some());
        assert!(sample_order(7000, 100_000, 200).is_err());
        assert!(sample_order(7000, 0, u32::MAX).is_err());
    }

    #[cfg(feature = "cli")]
    #[test]
    #[ignore = "full maritime layout benchmark; run in release mode"]
    fn maritime_default_layout() -> Result<()> {
        let mut data = json!({});
        for key in ["ais", "registry", "ports", "sanctions"] {
            let path = format!("{}/maritime/data/{key}.json", env!("CARGO_MANIFEST_DIR"));
            data[key] = serde_json::from_slice(&std::fs::read(path)?)?;
        }
        let mut world = World::default();
        crate::maritime::apply(&mut world, data)?;
        let n = graph_members(&world)?.len();
        assert_eq!(n, world.entities.len());
        assert!((n as u128).pow(2) * 48 > WORK_LIMIT);
        let mut last = None;
        for _ in 0..4 {
            let start = std::time::Instant::now();
            layout(&mut world, 48)?;
            eprintln!("{n} members, 48 steps: {:?}", start.elapsed());
            crate::model::validate(&world)?;
            let p = positions(&world);
            assert!(p.iter().all(|v| v.length() <= 1.250001));
            assert!(p.iter().any(|v| v.z.abs() > 0.1));
            if let Some(previous) = last {
                assert_eq!(p, previous);
            }
            last = Some(p);
        }
        Ok(())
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
