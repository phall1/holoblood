//! A static density snapshot in atlas space, stored as ordinary mesh geometry.
use crate::model::{Entity, STATUSES, World, validate};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const GUIDE: &str = r##"Volume: {"id":"density","cell":0.25,"threshold":2,"kind":"node","source":"feed","status":"observed","include_hidden":false,"color":"#42cddd"}.
Required: new mesh id and positive cell edge up to 1e7 atlas units. Counts each non-hidden node or track once at world time using native keyframes and track interpolation (linear or step). Skips graph-only and missing positions and observed tracks before their first fix. Optional kind (node or track), source and status filter by exact match. Set include_hidden to true to include hidden inputs.
Cells start at integer multiples of cell, upper edge excluded. Threshold defaults to 1 entity per cell. Only exposed faces of qualifying cells are emitted; inspect data.volume.bins for all occupied cells and contributors. Static inferred mesh for atlas/field; no qualifying cells is an error. Limits: 16384 samples, 8192 occupied cells, 8192 exposed faces."##;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: String,
    cell: f64,
    threshold: Option<usize>,
    kind: Option<String>,
    source: Option<String>,
    status: Option<String>,
    #[serde(default)]
    include_hidden: bool,
    color: Option<String>,
}

impl Request {
    fn matches(&self, e: &Entity) -> bool {
        matches!(e.kind.as_str(), "node" | "track")
            && (self.include_hidden || !e.hidden)
            && self.kind.as_ref().is_none_or(|k| *k == e.kind)
            && self.source.as_ref().is_none_or(|s| *s == e.source)
            && self.status.as_ref().is_none_or(|s| *s == e.status)
    }
}

type Index = [i32; 3];
type Bins = BTreeMap<Index, Vec<Value>>;

fn corner(index: Index, cell: f64) -> [f32; 3] {
    index.map(|i| (f64::from(i) * cell) as f32)
}

fn locate(position: [f32; 3], cell: f64) -> Result<Index> {
    let mut index = [0; 3];
    for (dst, x) in index.iter_mut().zip(position) {
        let i = (f64::from(x) / cell).floor();
        ensure!(i.abs() < 16_777_216., "cell too small for position");
        *dst = i as i32;
        // Compare with the actual f32 boundary drawn by the renderer.
        let edge = |n: i32| (f64::from(n) * cell) as f32;
        if x == edge(*dst + 1) {
            *dst += 1;
        }
        ensure!(edge(*dst) < edge(*dst + 1), "collapsed voxel");
    }
    Ok(index)
}

fn collect(world: &World, req: &Request) -> Result<Bins> {
    let sampled = crate::motion::sample(world);
    let mut bins = Bins::new();
    let inputs = sampled
        .entities
        .iter()
        .filter(|(_, e)| req.matches(e))
        .filter_map(|(id, e)| Some((id, e, crate::scene::observed_position(&sampled, e)?)));
    for (n, (id, e, position)) in inputs.enumerate() {
        ensure!(n < 16_384, "too many volume samples; narrow filters");
        let key = locate(position, req.cell)?;
        bins.entry(key).or_default().push(json!({
            "id":id, "kind":e.kind, "position":position, "hidden":e.hidden,
            "source":e.source, "status":e.status,
            "confidence":e.confidence, "observed_at":e.observed_at
        }));
        ensure!(bins.len() <= 8192, "too many volume bins; increase cell");
    }
    ensure!(!bins.is_empty(), "no matching volume samples");
    Ok(bins)
}

// Cyclic tangents give a positive normal. Reverse winding on the low face.
fn face(mut base: Index, axis: usize, sign: i32, cell: f64) -> [[f32; 3]; 6] {
    let mut u = (axis + 1) % 3;
    let mut v = (axis + 2) % 3;
    if sign < 0 {
        std::mem::swap(&mut u, &mut v);
    } else {
        base[axis] += 1;
    }
    let a = corner(base, cell);
    base[u] += 1;
    let b = corner(base, cell);
    base[v] += 1;
    let c = corner(base, cell);
    base[u] -= 1;
    let d = corner(base, cell);
    [a, b, c, a, c, d]
}

fn surface(bins: &Bins, threshold: usize, cell: f64) -> Result<Vec<[f32; 3]>> {
    let solid = |key: &Index| bins.get(key).is_some_and(|b| b.len() >= threshold);
    let mut points = Vec::new();
    for &key in bins.keys().filter(|key| solid(key)) {
        for axis in 0..3 {
            for sign in [-1, 1] {
                let mut neighbor = key;
                neighbor[axis] += sign;
                if solid(&neighbor) {
                    continue;
                }
                ensure!(points.len() < 8192 * 6, "volume face limit exceeded");
                points.extend(face(key, axis, sign, cell));
            }
        }
    }
    ensure!(!points.is_empty(), "no voxel meets threshold");
    Ok(points)
}

pub fn apply(world: &mut World, request: Value) -> Result<Value> {
    ensure!(request.is_object(), "expected volume request object");
    let req = Request::deserialize(&request)?;
    let threshold = req.threshold.unwrap_or(1);
    ensure!(threshold > 0, "threshold must be positive");
    ensure!(req.cell > 0. && req.cell <= 1e7, "invalid cell size");
    ensure!(
        matches!(req.kind.as_deref(), None | Some("node" | "track")),
        "expected node or track"
    );
    ensure!(
        req.status.as_deref().is_none_or(|s| STATUSES.contains(&s)),
        "invalid status"
    );
    ensure!(!world.entities.contains_key(&req.id), "id already exists");
    // Track sampling requires strictly increasing times.
    validate(world)?;
    let bins = collect(world, &req)?;
    let points = surface(&bins, threshold, req.cell)?;
    let summary = json!({
        "id":req.id, "cell":req.cell, "threshold":threshold, "time":world.time,
        "samples":bins.values().map(Vec::len).sum::<usize>(), "bins":bins.len(),
        "voxels":bins.values().filter(|b| b.len() >= threshold).count(),
        "triangles":points.len()/3
    });
    let cells: Vec<_> = bins
        .into_iter()
        .map(|(index, members)| json!({"index":index, "count":members.len(), "members":members}))
        .collect();
    let mesh = Entity {
        kind: "mesh".into(),
        status: "inferred".into(),
        source: "holorune:volume".into(),
        color: req.color.unwrap_or_else(|| "#d69c64".into()),
        data: json!({"points":points, "opacity":0.32, "volume":{
            "request":request, "summary":summary, "revision":world.revision, "bins":cells
        }}),
        ..Entity::default()
    };
    world.entities.insert(req.id.clone(), mesh);
    if let Err(error) = validate(world) {
        world.entities.remove(&req.id);
        return Err(error);
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> World {
        serde_json::from_value(json!({"time":1,"entities":{
            "a":{"kind":"node","source":"feed","status":"observed",
                "data":{"graph_position":[3,3,3],"keyframes":[
                    {"time":0,"position":[-1,0,0]},{"time":2,"position":[0,0,0]}]}},
            "b":{"kind":"track","position":[-1,0,0],"source":"feed","status":"predicted",
                "data":{"samples":[[0,0,0,0],[2,1,0,0]]}},
            "c":{"kind":"node","position":[0,0,0]},
            "d":{"kind":"node","source":"feed","status":"observed","hidden":true},
            "e":{"kind":"grid"}
        }}))
        .unwrap()
    }

    #[test]
    fn native_sampling_threshold_and_provenance() {
        let mut world = fixture();
        let before = crate::scene::build(&world, 800, 600);
        let result = apply(&mut world, json!({"id":"v","cell":1,"threshold":2})).unwrap();
        assert_eq!(result["samples"], 3);
        assert_eq!(result["bins"], 2);
        assert_eq!(result["voxels"], 1);
        assert_eq!(result["triangles"], 12);
        let mesh = &world.entities["v"];
        assert_eq!(mesh.status, "inferred");
        let bins = &mesh.data["volume"]["bins"];
        assert_eq!(bins[0]["index"], json!([-1, 0, 0]));
        assert_eq!(bins[0]["members"][1]["id"], "b");
        assert_eq!(bins[0]["members"][1]["position"][0], -0.5);
        assert_eq!(bins[0]["members"][1]["status"], "predicted");
        assert_eq!(bins[1]["members"][0]["source"], "");
        assert!(bins[1]["members"][0]["confidence"].is_null());
        let after = crate::scene::build(&world, 800, 600);
        assert!(after.vertices.len() > before.vertices.len());
        assert!(!after.truncated);
        world.entities.remove("v");
        assert_eq!(world, fixture());
    }

    #[test]
    fn filters_and_shared_face_removal() {
        let mut world = fixture();
        let result = apply(
            &mut world,
            json!({"id":"v","cell":1,"source":"feed",
            "status":"observed","include_hidden":true}),
        )
        .unwrap();
        assert_eq!(result["samples"], 2);
        assert_eq!(result["triangles"], 20);
        assert_eq!(
            world.entities["v"].data["volume"]["bins"][1]["members"][0]["id"],
            "d"
        );
        let tracks = apply(&mut world, json!({"id":"tracks","cell":1,"kind":"track"})).unwrap();
        assert_eq!(tracks["samples"], 1);
    }

    #[test]
    fn missing_and_future_fixes_do_not_contribute() {
        let mut world: World = serde_json::from_value(json!({"entities":{
            "g":{"kind":"node","data":{"graph_only":true}},
            "m":{"kind":"node","data":{"properties":{"missing":true}}},
            "t":{"kind":"track","source":"feed","status":"observed",
                 "data":{"samples":[[1,2,3,4],[3,8,9,10]],"interpolation":"step"}}
        }}))
        .unwrap();
        let request = json!({"id":"v","cell":1,"include_hidden":true});
        assert!(apply(&mut world, request.clone()).is_err());
        world.time = 2.;
        let result = apply(&mut world, request).unwrap();
        assert_eq!(result["samples"], 1);
        assert_eq!(
            world.entities["v"].data["volume"]["bins"][0]["index"],
            json!([2, 3, 4])
        );
    }

    #[test]
    fn errors_preserve_world() {
        let mut world = fixture();
        for request in [
            json!(["v", 1, 1, null, null, null, false, null]),
            json!({"id":"a","cell":1}),
            json!({"id":"v","cell":0}),
            json!({"id":"v","cell":1e-20}),
            json!({"id":"v","cell":1,"source":"unknown"}),
            json!({"id":"v","cell":1,"threshold":3}),
            json!({"id":"v","cell":1,"color":"invalid"}),
            json!({"id":"v","cell":1,"threshold":0}),
        ] {
            assert!(apply(&mut world, request).is_err());
            assert_eq!(world, fixture());
        }
        world.entities.get_mut("b").unwrap().data = json!({"samples":[]});
        assert!(apply(&mut world, json!({"id":"v","cell":1})).is_err());
        assert!(!world.entities.contains_key("v"));
    }

    #[test]
    fn sample_and_bin_limits_fail_without_partial_mesh() {
        let mut world = World::default();
        for i in 0..=16_384 {
            world.entities.insert(
                i.to_string(),
                Entity {
                    kind: "node".into(),
                    position: [i as f32, 0., 0.],
                    ..Entity::default()
                },
            );
        }
        for (cell, expected) in [
            (1, "too many volume bins"),
            (100, "too many volume samples"),
        ] {
            let error = apply(&mut world, json!({"id":"v","cell":cell})).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
            assert!(!world.entities.contains_key("v"));
        }
    }

    #[test]
    fn sparse_extents_and_face_budget() {
        assert_eq!(locate([-0.1, 0.1, 0.], 0.1).unwrap(), [-1, 1, 0]);
        let bins = (0..1500).map(|i| ([0, 0, 2 * i], vec![json!(i)])).collect();
        assert!(surface(&bins, 1, 1.).is_err());
    }
}
