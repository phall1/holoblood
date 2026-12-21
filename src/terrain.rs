//! Earth elevation samples to outward-facing triangle soup in atlas coordinates.
use crate::model::{Entity, World, validate};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const GUIDE: &str = r#"Import one terrain mesh:
{"id":"hill","source":"survey A","datum":"EGM96","status":"observed",
 "lon":[-1,0,1],"lat":[1,0],"heights_m":[[10,20,null],[0,-1,5]],"exaggeration":1}
Degrees: 2..129 columns west to east [-180,180], 2..129 rows north to south
(-90,90), adjacent longitude gaps <180°. Split at the antimeridian. Samples
are vertices; repeat identical edge samples, datum and exaggeration for seams.
Signed elevations in metres [-12000,10000] relative to the stated vertical
datum (no datum conversion). Null removes every touching cell. Radius =
1 + exaggeration * height / 6371000; exaggeration optional (0,100], default 1.
Source, datum and status (observed/inferred/simulated/predicted) required.
Optional attribution string. Reimport replaces only terrain with the same id.
See terrain/README.md for Terrarium conversion and attribution."#;

const EARTH_M: f64 = 6_371_000.;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Tile {
    id: String,
    source: String,
    datum: String,
    status: String,
    #[serde(default)]
    attribution: String,
    lon: Vec<f64>,
    lat: Vec<f64>,
    heights_m: Vec<Vec<Option<f64>>>,
    #[serde(default = "unity")]
    exaggeration: f64,
}

fn unity() -> f64 {
    1.
}

impl Tile {
    fn check(&self) -> Result<()> {
        ensure!(!self.source.trim().is_empty(), "missing source");
        ensure!(
            !self.datum.trim().is_empty() && self.datum.len() <= 256,
            "invalid datum"
        );
        ensure!(!self.status.is_empty(), "missing evidence status");
        ensure!(self.attribution.len() <= 4096, "attribution too long");
        ensure!(
            self.exaggeration > 0. && self.exaggeration <= 100.,
            "invalid exaggeration"
        );
        ensure!(
            (2..=129).contains(&self.lon.len()) && (2..=129).contains(&self.lat.len()),
            "expected 2..129 samples per axis"
        );
        ensure!(
            self.lon.iter().all(|v| v.abs() <= 180.)
                && self
                    .lon
                    .windows(2)
                    .all(|p| p[0] < p[1] && p[1] - p[0] < 180.),
            "invalid longitude axis"
        );
        ensure!(
            self.lat.iter().all(|v| v.abs() < 90.) && self.lat.windows(2).all(|p| p[0] > p[1]),
            "invalid latitude axis"
        );
        ensure!(
            self.heights_m.len() == self.lat.len()
                && self.heights_m.iter().all(|row| row.len() == self.lon.len()),
            "height grid does not match axes"
        );
        ensure!(
            self.heights_m
                .iter()
                .flatten()
                .flatten()
                .all(|h| (-12000.0..=10000.).contains(h)),
            "invalid elevation"
        );
        if self.lon.first() == Some(&-180.) && self.lon.last() == Some(&180.) {
            ensure!(
                self.heights_m.iter().all(|row| row.first() == row.last()),
                "inconsistent antimeridian samples"
            );
        }
        Ok(())
    }

    fn points(&self) -> Vec<[f32; 3]> {
        let mut points = Vec::new();
        let mut previous = Vec::new();
        for (&lat, heights) in self.lat.iter().zip(&self.heights_m) {
            let (y, r) = lat.to_radians().sin_cos();
            let row: Vec<_> = self
                .lon
                .iter()
                .zip(heights)
                .map(|(&lon, h)| {
                    // Canonicalize ±180 so opposing boundary vertices match exactly.
                    let (x, z) = if lon.abs() == 180. {
                        (0., -1.)
                    } else {
                        lon.to_radians().sin_cos()
                    };
                    h.map(|m| {
                        let radius = 1. + self.exaggeration * m / EARTH_M;
                        [
                            (radius * r * x) as f32,
                            (radius * y) as f32,
                            (radius * r * z) as f32,
                        ]
                    })
                })
                .collect();
            for (north, south) in previous.windows(2).zip(row.windows(2)) {
                if let ([Some(nw), Some(ne)], [Some(sw), Some(se)]) = (north, south) {
                    points.extend([*nw, *sw, *se, *nw, *se, *ne]);
                }
            }
            previous = row;
        }
        points
    }
}

pub fn apply(world: &mut World, request: Value) -> Result<Value> {
    let tile: Tile = serde_json::from_value(request)?;
    tile.check()?;
    let id = &tile.id;
    if let Some(old) = world.entities.get(id) {
        ensure!(
            old.kind == "mesh" && old.data["terrain"]["id"] == *id,
            "id collision: {id}"
        );
    }
    let points = tile.points();
    ensure!(!points.is_empty(), "no complete terrain cells");
    let entity = Entity {
        kind: "mesh".into(),
        label: id.clone(),
        source: tile.source.clone(),
        status: tile.status.clone(),
        color: "#8bc6a5".into(),
        data: json!({"points":points, "terrain":tile}),
        ..Default::default()
    };
    let old = world.entities.insert(id.clone(), entity);
    if let Err(error) = validate(world) {
        world.entities.remove(id);
        if let Some(entity) = old {
            world.entities.insert(id.clone(), entity);
        }
        return Err(error);
    }
    Ok(json!({"id":id,"triangles":points.len()/3,
        "missing_cells":(tile.lon.len()-1)*(tile.lat.len()-1)-points.len()/6}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    fn request() -> Value {
        json!({"id":"hill","source":"test","datum":"local","status":"simulated",
               "lon":[0,90],"lat":[45,0],"heights_m":[[0,0],[-1000,1000]]})
    }

    #[test]
    fn orientation_scale_and_winding() {
        let mut world = World::default();
        let mut req = request();
        req["exaggeration"] = json!(10);
        apply(&mut world, req).unwrap();
        let points: Vec<[f32; 3]> =
            serde_json::from_value(world.entities["hill"].data["points"].clone()).unwrap();
        let p = points.into_iter().map(Vec3::from).collect::<Vec<_>>();
        let delta = (10000. / EARTH_M) as f32;
        assert!(p[0].distance((Vec3::Y + Vec3::Z).normalize()) < 1e-6);
        assert!(p[1].distance(Vec3::Z * (1. - delta)) < 1e-6);
        assert!(p[2].distance(Vec3::X * (1. + delta)) < 1e-6);
        for tri in p.as_chunks::<3>().0 {
            assert!((tri[1] - tri[0]).cross(tri[2] - tri[0]).dot(tri[0]) > 0.);
        }
    }

    #[test]
    fn antimeridian_edges_are_identical() {
        let mut world = World::default();
        let mut a = request();
        a["lon"] = json!([179, 180]);
        apply(&mut world, a).unwrap();
        let mut b = request();
        b["id"] = json!("other");
        b["lon"] = json!([-180, -179]);
        b["heights_m"] = json!([[0, 3], [1000, 2]]);
        apply(&mut world, b).unwrap();
        let west = &world.entities["hill"].data["points"];
        let east = &world.entities["other"].data["points"];
        assert_eq!(west[5], east[0]);
        assert_eq!(west[2], east[1]);
    }

    #[test]
    fn rainier_with_and_without_hole() {
        let mut world = World::default();
        let mut req: Value = serde_json::from_str(include_str!("../terrain/rainier.json")).unwrap();
        assert_eq!(apply(&mut world, req.clone()).unwrap()["triangles"], 128);
        let mesh = &world.entities["terrarium:10:165:360"];
        assert_eq!(mesh.kind, "mesh");
        assert_eq!(mesh.source, req["source"]);
        assert_eq!(mesh.data["terrain"]["heights_m"], req["heights_m"]);
        req["heights_m"][4][4] = Value::Null;
        let receipt = apply(&mut world, req).unwrap();
        assert_eq!(receipt["triangles"], 120);
        assert_eq!(receipt["missing_cells"], 4);
        assert_eq!(world.entities.len(), 1);
    }

    #[test]
    fn invalid_imports_leave_world_intact() {
        let mut world = World::default();
        apply(&mut world, request()).unwrap();
        let original = world.clone();
        for (key, value) in [
            ("id", json!("bad id")),
            ("source", json!(" ")),
            ("datum", Value::Null),
            ("status", json!("bad")),
            ("exaggeration", json!(101)),
            ("lon", json!([0, 181])),
            ("lon", json!([1, 1])),
            ("lat", json!([0, 45])),
            ("lon", json!(vec![0; 130])),
            ("heights_m", json!([[0, 0], [1]])),
            ("heights_m", json!([[null, 0], [0, 0]])),
            ("heights_m", json!([[0, 0], [-32768, 0]])),
            ("extra", json!(1)),
        ] {
            let mut req = request();
            req[key] = value;
            assert!(apply(&mut world, req).is_err(), "{key}");
            assert_eq!(world, original);
        }
        world.entities.insert(
            "hill".into(),
            Entity {
                kind: "node".into(),
                ..Default::default()
            },
        );
        assert!(apply(&mut world, request()).is_err());
        assert_eq!(world.entities["hill"].kind, "node");
    }
}
