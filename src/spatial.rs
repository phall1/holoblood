use crate::model::{Entity, World};
use anyhow::{Context, Result, ensure};
use glam::DVec3;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const GUIDE: &str = r#"Spherical search: {"lon":-73,"lat":40,"radius_km":50,"limit":10,"at":42}
Degrees in [-180,180] and [-90,90]. Default: nearest one, or all within an
inclusive radius. Positive limit caps hits in distance then ID order.
Batch: {"at":42,"queries":[{"lon":0,"lat":0},{"lon":90,"lat":0,"limit":3}]}
shares one index and returns results in request order (up to 1024 queries).
Single and batch responses are limited to 1 MiB of compact JSON. at defaults to world.time.
Includes hidden entities; excludes graph-only and missing observations. Uses feed GeoJSON
Point coordinates (ignores height)
or data.geo=true to normalize world XYZ (+Z at 0,0; +X east; +Y north).
Tracks use position plus the last local sample at or before at, never a future
sample. Static positions are timeless. Source, status, confidence and observed_at
are current entity metadata, not historical sample evidence; null means unknown.
Skipped counts distinguish unreferenced entities, invalid positions and missing
samples. No hits means no indexed match. Mean Earth radius 6371.0088 km."#;

const EARTH_KM: f64 = 6371.0088;
const MAX_BYTES: usize = 1024 * 1024;

struct Budget(usize);

impl Budget {
    // Charge each object with its child array empty, plus the commas that
    // will separate its children. Charge children individually as they arrive.
    fn charge(&mut self, object: &Value, children: usize) -> Result<()> {
        let bytes = serde_json::to_vec(object)?.len() + children.saturating_sub(1);
        self.0 = self
            .0
            .checked_sub(bytes)
            .context("nearby response exceeds 1 MiB")?;
        Ok(())
    }
}

fn project(lon: f64, lat: f64) -> Option<DVec3> {
    if lon.abs() > 180. || lat.abs() > 90. {
        return None;
    }
    // Cardinal axes must coincide exactly with XYZ even at zero radius.
    let (x, z) = match lon {
        -180. | 180. => (0., -1.),
        -90. | 90. => (lon.signum(), 0.),
        _ => lon.to_radians().sin_cos(),
    };
    if lat.abs() == 90. {
        return Some(DVec3::Y * lat.signum());
    }
    let (y, r) = lat.to_radians().sin_cos();
    Some(DVec3::new(x * r, y, z * r))
}

struct Point<'a> {
    id: &'a str,
    entity: &'a Entity,
    xyz: DVec3,
    evidence: &'static str,
    sample_at: Option<f64>,
}

fn geojson(coords: &Value) -> Option<DVec3> {
    let values = coords.as_array()?;
    if !(2..=3).contains(&values.len()) || !values.iter().all(Value::is_number) {
        return None;
    }
    project(values[0].as_f64()?, values[1].as_f64()?)
}

type Located<'a> = std::result::Result<Point<'a>, &'static str>;

fn sample(data: &Value, at: f64) -> std::result::Result<[f64; 4], &'static str> {
    let rows = data["samples"].as_array().ok_or("missing_sample")?;
    let end = rows.partition_point(|row| row[0].as_f64().is_some_and(|t| t <= at));
    let row = rows[..end].last().ok_or("missing_sample")?;
    <[f64; 4]>::deserialize(row).map_err(|_| "invalid_position")
}

fn locate<'a>(id: &'a str, entity: &'a Entity, at: f64) -> Located<'a> {
    let data = &entity.data;
    if data["graph_only"] == true {
        return Err("graph_only");
    }
    if !crate::scene::available(entity) {
        return Err("missing_observation");
    }
    let geometry = &data["geometry"];
    let mut point = Point {
        id,
        entity,
        xyz: DVec3::ZERO,
        evidence: "geojson_point",
        sample_at: None,
    };
    if entity.kind == "node" && geometry["type"] == "Point" && data.get("properties").is_some() {
        point.xyz = geojson(&geometry["coordinates"]).ok_or("invalid_position")?;
        return Ok(point);
    }
    if data["geo"] != true {
        return Err("not_georeferenced");
    }
    point.evidence = "position";
    let mut position = DVec3::from(entity.position.map(f64::from));
    if entity.kind == "track" {
        let [t, x, y, z] = sample(data, at)?;
        position += DVec3::new(x, y, z);
        point.evidence = "track_sample";
        point.sample_at = Some(t);
    }
    point.xyz = position.try_normalize().ok_or("invalid_position")?;
    Ok(point)
}

impl Point<'_> {
    fn hit(&self, km: f64) -> Result<Value> {
        let e = self.entity;
        // Scripts can query staged edits before model validation. Bound all
        // borrowed strings before json! makes its first owned copy.
        ensure!(self.id.len() <= 96, "invalid nearby id length");
        ensure!(e.source.len() <= 2048, "nearby source too long");
        ensure!(e.label.chars().nth(128).is_none(), "nearby label too long");
        ensure!(
            crate::model::KINDS.contains(&e.kind.as_str()),
            "invalid nearby kind"
        );
        ensure!(
            crate::model::STATUSES.contains(&e.status.as_str()),
            "invalid nearby status"
        );
        let [x, y, z] = self.xyz.to_array();
        Ok(json!({
            "id":self.id, "label":e.label, "kind":e.kind, "distance_km":km,
            "lon":x.atan2(z).to_degrees(), "lat":y.atan2(x.hypot(z)).to_degrees(),
            "source":(!e.source.trim().is_empty()).then_some(&e.source),
            "status":(!e.status.is_empty()).then_some(&e.status),
            "confidence":e.confidence, "observed_at":e.observed_at,
            "evidence":{"position":self.evidence,"sample_at":self.sample_at,"provenance":"entity"}
        }))
    }
}

// In-place balanced k-d tree: each subtree's median is its root.
fn build(points: &mut [Point], axis: usize) {
    if points.len() < 2 {
        return;
    }
    let (left, _, right) =
        points.select_nth_unstable_by(points.len() / 2, |a, b| a.xyz[axis].total_cmp(&b.xyz[axis]));
    build(left, (axis + 1) % 3);
    build(right, (axis + 1) % 3);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    lon: f64,
    lat: f64,
    radius_km: Option<f64>,
    limit: Option<usize>,
}

struct Nearest<'a> {
    center: DVec3,
    cutoff: f64,
    limit: usize,
    // Positive finite distances have the same bit and numeric ordering.
    hits: BTreeMap<(u64, &'a str), &'a Point<'a>>,
}

impl<'a> Nearest<'a> {
    fn visit(&mut self, points: &'a [Point<'a>], axis: usize) {
        if points.is_empty() {
            return;
        }
        let (left, rest) = points.split_at(points.len() / 2);
        let p = &rest[0];
        let delta = self.center[axis] - p.xyz[axis];
        let (near, far) = if delta < 0. {
            (left, &rest[1..])
        } else {
            (&rest[1..], left)
        };
        let next = (axis + 1) % 3;
        self.visit(near, next);
        // Axis separation bounds chord length from below. Allow roundoff
        // here only; the final inclusive test uses the actual arc distance.
        if delta.abs() > self.cutoff / EARTH_KM + 8. * f64::EPSILON {
            return;
        }
        let chord = (self.center - p.xyz).length();
        let km = 2. * EARTH_KM * chord.atan2((self.center + p.xyz).length());
        if km <= self.cutoff {
            self.hits.insert((km.to_bits(), p.id), p);
            if self.hits.len() > self.limit {
                self.hits.pop_last();
            }
            if self.hits.len() == self.limit {
                let (&(bits, _), _) = self.hits.last_key_value().unwrap();
                self.cutoff = f64::from_bits(bits);
            }
        }
        self.visit(far, next);
    }
}

/// Immutable snapshot for repeated searches at one world time.
pub struct Index<'a> {
    at: f64,
    points: Vec<Point<'a>>,
    skipped: BTreeMap<&'static str, usize>,
}

impl<'a> Index<'a> {
    pub fn new(world: &'a World, at: f64) -> Result<Self> {
        ensure!(at.is_finite(), "invalid at");
        let mut points = Vec::new();
        let mut skipped = BTreeMap::new();
        for (id, entity) in &world.entities {
            match locate(id, entity, at) {
                Ok(point) => points.push(point),
                Err(reason) => *skipped.entry(reason).or_default() += 1,
            }
        }
        build(&mut points, 0);
        Ok(Self {
            at,
            points,
            skipped,
        })
    }

    pub fn search(&self, request: &Value) -> Result<Value> {
        self.search_with_budget(request, &mut Budget(MAX_BYTES))
    }

    fn search_with_budget(&self, request: &Value, budget: &mut Budget) -> Result<Value> {
        let fields = request.as_object().context("expected search object")?;
        ensure!(fields.values().all(|v| !v.is_null()), "omit unused fields");
        let q = Search::deserialize(request)?;
        let center = project(q.lon, q.lat).context("invalid longitude or latitude")?;
        let cutoff = q.radius_km.unwrap_or(f64::INFINITY);
        ensure!(cutoff >= 0., "radius_km must be nonnegative");
        let limit = q
            .limit
            .unwrap_or(if q.radius_km.is_some() { usize::MAX } else { 1 });
        ensure!(limit > 0, "limit must be positive");
        let mut nearest = Nearest {
            center,
            cutoff,
            limit,
            hits: BTreeMap::new(),
        };
        nearest.visit(&self.points, 0);
        let mut out = json!({"at":self.at,"indexed":self.points.len(),"skipped":self.skipped,
            "count":nearest.hits.len(),"hits":[]});
        budget.charge(&out, nearest.hits.len())?;
        let mut hits = Vec::new();
        for ((bits, _), point) in nearest.hits {
            let hit = point.hit(f64::from_bits(bits))?;
            budget.charge(&hit, 0)?;
            hits.push(hit);
        }
        out["hits"] = Value::Array(hits);
        Ok(out)
    }
}

pub fn query(world: &World, mut request: Value) -> Result<Value> {
    let fields = request
        .as_object_mut()
        .context("expected spatial query object")?;
    let at = match fields.remove("at") {
        Some(t) => t.as_f64().context("expected numeric at")?,
        None => world.time,
    };
    let index = Index::new(world, at)?;
    let Some(batch) = fields.remove("queries") else {
        return index.search(&request);
    };
    ensure!(fields.is_empty(), "batch accepts only at and queries");
    let queries = batch.as_array().context("expected queries array")?;
    ensure!(
        (1..=1024).contains(&queries.len()),
        "expected 1 to 1024 queries"
    );
    let mut out = json!({"at":at,"results":[]});
    let mut budget = Budget(MAX_BYTES);
    budget.charge(&out, queries.len())?;
    let mut results = Vec::new();
    for (i, q) in queries.iter().enumerate() {
        let result = index
            .search_with_budget(q, &mut budget)
            .with_context(|| format!("query {i}"))?;
        results.push(result);
    }
    out["results"] = Value::Array(results);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(lon: f64, lat: f64) -> Entity {
        Entity {
            kind: "node".into(),
            data: json!({"geometry":{"type":"Point","coordinates":[lon,lat,7]},"properties":null}),
            ..Entity::default()
        }
    }

    #[test]
    #[cfg(feature = "cli")]
    fn feed_preserves_exact_coordinates_and_provenance() -> Result<()> {
        let mut world = World::default();
        let input = serde_json::from_str(include_str!("../demo/quakes.geojson"))?;
        crate::feed::ingest(&mut world, &input)?;
        let event = &world.entities["us6000m0xl"];
        let coords = &event.data["geometry"]["coordinates"];
        let out = query(
            &world,
            json!({"lon":coords[0],"lat":coords[1],"radius_km":0}),
        )?;
        assert_eq!(out["count"], 1);
        let hit = &out["hits"][0];
        assert_eq!(hit["id"], "us6000m0xl");
        assert_eq!(hit["source"], event.source);
        assert_eq!(hit["status"], "observed");
        assert_eq!(hit["evidence"]["position"], "geojson_point");
        Ok(())
    }

    #[test]
    fn seam_poles_and_ties() -> Result<()> {
        let mut world = World::default();
        world.entities.insert("b".into(), point(-180., 0.));
        world.entities.insert("a".into(), point(180., 0.));
        world.entities.insert("pole".into(), point(10., 90.));
        let out = query(
            &world,
            json!({"queries":[
                {"lon":-180,"lat":0,"radius_km":0},
                {"lon":-95,"lat":90,"radius_km":0},
                {"lon":179.9,"lat":0},
                {"lon":0,"lat":0,"radius_km":1}
            ]}),
        )?;
        let rows = &out["results"];
        assert_eq!(rows[0]["count"], 2);
        assert_eq!(rows[0]["hits"][0]["id"], "a");
        assert_eq!(rows[1]["hits"][0]["id"], "pole");
        assert_eq!(rows[2]["hits"][0]["id"], "a");
        assert_eq!(rows[3]["count"], 0);
        Ok(())
    }

    #[test]
    fn normalized_position_and_invalid_feed_geometry() -> Result<()> {
        let mut world = World::default();
        world.entities.insert(
            "port".into(),
            Entity {
                kind: "node".into(),
                hidden: true,
                position: [2., 0., 0.],
                data: json!({"geo":true}),
                ..Entity::default()
            },
        );
        world.entities.insert("bad".into(), point(0., 91.));
        let index = Index::new(&world, 0.)?;
        let out = index.search(&json!({"lon":90,"lat":0,"radius_km":0}))?;
        assert_eq!(out["skipped"]["invalid_position"], 1);
        let hit = &out["hits"][0];
        assert_eq!(hit["id"], "port");
        assert_eq!(hit["evidence"]["position"], "position");
        assert!(hit["source"].is_null() && hit["status"].is_null());
        let opposite = index.search(&json!({"lon":-89.9999999,"lat":0}))?;
        let km = opposite["hits"][0]["distance_km"].as_f64().unwrap();
        assert!((km - 179.9999999_f64.to_radians() * EARTH_KM).abs() < 1e-9);
        Ok(())
    }

    #[test]
    fn track_as_of_and_missing_evidence() -> Result<()> {
        let mut world = World {
            time: 11.,
            ..World::default()
        };
        world.entities.insert(
            "track".into(),
            Entity {
                kind: "track".into(),
                position: [1., 0., 0.],
                source: "radar".into(),
                status: "observed".into(),
                observed_at: Some(12.),
                data: json!({"geo":true,"interpolation":"step","samples":[[10,-1,0,2],[12,1,0,0]]}),
                ..Entity::default()
            },
        );
        world.entities.insert(
            "local".into(),
            Entity {
                position: [0., 0., 1.],
                ..Entity::default()
            },
        );
        world.entities.insert(
            "zero".into(),
            Entity {
                data: json!({"geo":true}),
                ..Entity::default()
            },
        );
        let mut graph = point(0., 0.);
        graph.data["graph_only"] = json!(true);
        graph.data["geo"] = json!(true);
        world.entities.insert("graph".into(), graph);
        let mut missing = point(0., 0.);
        missing.data["properties"] = json!({"missing":true});
        world.entities.insert("missing".into(), missing);
        let before = query(&world, json!({"lon":0,"lat":0,"at":9}))?;
        assert_eq!(
            before["skipped"],
            json!({"graph_only":1,"missing_observation":1,"missing_sample":1,"not_georeferenced":1,"invalid_position":1})
        );
        assert_eq!(before["count"], 0);
        let out = query(&world, json!({"lon":0,"lat":0,"radius_km":0}))?;
        let hit = &out["hits"][0];
        assert_eq!(hit["evidence"]["sample_at"], 10.);
        assert_eq!(hit["source"], "radar");
        assert_eq!(hit["status"], "observed");
        assert!(hit["confidence"].is_null());
        let next = query(&world, json!({"lon":90,"lat":0,"at":12,"radius_km":0}))?;
        assert_eq!(next["hits"][0]["evidence"]["sample_at"], 12.);
        Ok(())
    }

    #[test]
    fn agrees_with_full_scan_and_includes_boundary() -> Result<()> {
        let mut world = World::default();
        for i in 0..400 {
            let lon = (i * 137 % 360) as f64 - 180.;
            let lat = (i * 71 % 179) as f64 - 89.;
            world.entities.insert(i.to_string(), point(lon, lat));
        }
        let index = Index::new(&world, 0.)?;
        for lon in [-179.99, -30.25, 67.4, 179.9] {
            let center = project(lon, 34.5).unwrap();
            let mut all: Vec<_> = index
                .points
                .iter()
                .map(|p| {
                    let angle = center.cross(p.xyz).length().atan2(center.dot(p.xyz));
                    (angle * EARTH_KM, p.id)
                })
                .collect();
            all.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let out = index.search(&json!({"lon":lon,"lat":34.5,"limit":17}))?;
            for (hit, (km, id)) in out["hits"].as_array().unwrap().iter().zip(all) {
                assert_eq!(hit["id"], id);
                assert!((hit["distance_km"].as_f64().unwrap() - km).abs() < 1e-8);
            }
            let radius = &out["hits"][16]["distance_km"];
            let within = index.search(&json!({"lon":lon,"lat":34.5,"radius_km":radius}))?;
            assert_eq!(within["count"], 17);
            assert_eq!(within, out);
        }
        Ok(())
    }

    #[test]
    fn rejects_oversized_staged_metadata() {
        let mut world = World::default();
        let mut staged = point(0., 0.);
        staged.source = "x".repeat(MAX_BYTES + 1);
        world.entities.insert("staged".into(), staged);
        let q = json!({"lon":0,"lat":0});
        let batch = json!({"queries":vec![q.clone();1024]});
        let error = query(&world, batch).unwrap_err();
        assert_eq!(error.to_string(), "query 0");
        assert_eq!(error.root_cause().to_string(), "nearby source too long");
        let staged = world.entities.get_mut("staged").unwrap();
        staged.source.clear();
        staged.label = "船".repeat(129);
        assert_eq!(
            query(&world, q).unwrap_err().to_string(),
            "nearby label too long"
        );
    }

    #[test]
    fn limits_escaped_bytes_across_hits_and_queries() -> Result<()> {
        let mut world = World::default();
        let mut event = point(0., 0.);
        event.source = "\0".repeat(2048);
        for i in 0..100 {
            world.entities.insert(i.to_string(), event.clone());
        }
        let q = json!({"lon":0,"lat":0,"limit":2});
        let index = Index::new(&world, 0.)?;
        let bytes = serde_json::to_vec(&index.search(&q)?)?.len();
        let mut exact = Budget(bytes);
        index.search_with_budget(&q, &mut exact)?;
        assert_eq!(exact.0, 0);
        assert!(
            index
                .search_with_budget(&q, &mut Budget(bytes - 1))
                .is_err()
        );
        let single = json!({"lon":0,"lat":0,"radius_km":0});
        let batch = json!({"queries":vec![q;50]});
        for request in [single, batch] {
            let err = query(&world, request).unwrap_err();
            assert_eq!(
                err.root_cause().to_string(),
                "nearby response exceeds 1 MiB"
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_invalid_queries() {
        for bad in [
            json!({"lon":181,"lat":0}),
            json!({"lat":91,"lon":0}),
            json!({"lon":0,"lat":0,"radius_km":-1}),
            json!({"lon":0,"lat":0,"limit":0}),
            json!({"queries":[]}),
            json!({"queries":[{"lon":0}]}),
            json!({"lon":0,"lat":0,"at":null}),
            json!({"lon":0,"lat":0,"radius":4}),
        ] {
            assert!(query(&World::default(), bad).is_err());
        }
    }
}
