use crate::model::{Entity, STATUSES, World};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const GUIDE: &str = r#"Offline JSON feeds:
GeoJSON FeatureCollection: Point and LineString [longitude,latitude,optional height]
in degrees on a unit globe (0,0 faces +Z). Original geometry and properties stay
in data. Use feature.id or properties.id; otherwise geo:<zero-based index>.
Reimport replaces matching GeoJSON entities. Other ID collisions are errors.
Properties: label/name/title/place, observed_at (seconds), source, confidence,
status. USGS event time is milliseconds; see demo/quakes.geojson.
Telemetry: {"source":"radar","samples":[{"id":"a","time":10,"position":[1,0,0]}]}
or {"source":"radar","tracks":{"a":[[10,1,0,0],[15,0,1,0]]}}.
Time is in world seconds. Samples merge by id and time; last write wins ties.
Newest sample sets observed_at and provenance. XYZ is local to the track's
position (zero for new tracks). Set the timeline separately.
Batch source/status/confidence are defaults. Status: observed (requires source),
simulated, inferred, predicted or empty. A source defaults status to observed.
IDs: 1-96 ASCII letters, digits or ._:-; labels: up to 128 characters."#;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Facts {
    source: Option<String>,
    status: Option<String>,
    confidence: Option<f32>,
    label: Option<String>,
}

impl Facts {
    fn apply(&self, defaults: &Facts, entity: Option<&mut Entity>) -> Result<()> {
        let source = self
            .source
            .as_deref()
            .or(defaults.source.as_deref())
            .unwrap_or_default();
        let status = self
            .status
            .as_deref()
            .or(defaults.status.as_deref())
            .unwrap_or(if source.trim().is_empty() {
                ""
            } else {
                "observed"
            });
        ensure!(STATUSES.contains(&status), "invalid status: {status}");
        ensure!(
            status != "observed" || !source.trim().is_empty(),
            "observation requires source"
        );
        let confidence = self.confidence.or(defaults.confidence);
        ensure!(
            confidence.is_none_or(|c| (0.0..=1.0).contains(&c)),
            "invalid confidence"
        );
        ensure!(source.len() <= 2048, "source too long");
        ensure!(
            self.label
                .as_ref()
                .is_none_or(|label| label.chars().count() <= 128),
            "label too long"
        );
        let Some(entity) = entity else { return Ok(()) };
        if let Some(label) = &self.label {
            entity.label.clone_from(label);
        }
        entity.source = source.into();
        entity.status = status.into();
        entity.confidence = confidence;
        Ok(())
    }
}

fn check_id(id: &str) -> Result<()> {
    ensure!(
        (1..=96).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b)),
        "invalid feed id"
    );
    Ok(())
}

fn project(coord: &Value) -> Result<[f32; 3]> {
    let coords = coord
        .as_array()
        .context("expected [longitude,latitude,height?]")?;
    ensure!(
        (2..=3).contains(&coords.len()) && coords.iter().all(Value::is_number),
        "invalid point"
    );
    let lon = coords[0].as_f64().context("invalid longitude")?;
    let lat = coords[1].as_f64().context("invalid latitude")?;
    ensure!(
        lon.abs() <= 180. && lat.abs() <= 90.,
        "point outside geographic bounds"
    );
    let (x, z) = lon.to_radians().sin_cos();
    let (y, r) = lat.to_radians().sin_cos();
    Ok([(r * x) as f32, y as f32, (r * z) as f32])
}

fn geometry(feature: &Value) -> Result<Entity> {
    let g = &feature["geometry"];
    let coords = &g["coordinates"];
    let mut e = Entity {
        data: json!({"geometry":g, "properties":feature["properties"]}),
        ..Default::default()
    };
    match g["type"].as_str() {
        Some("Point") => {
            e.kind = "node".into();
            e.position = project(coords)?;
        }
        Some("LineString") => {
            let line = coords
                .as_array()
                .context("expected LineString coordinates")?;
            ensure!(line.len() >= 2, "LineString requires two or more points");
            let points = line.iter().map(project).collect::<Result<Vec<_>>>()?;
            e.kind = "path".into();
            e.data["points"] = json!(points);
        }
        _ => bail!("expected Point or LineString"),
    }
    Ok(e)
}

fn feature_id(feature: &Value, index: usize) -> Result<String> {
    let id = match feature
        .get("id")
        .or_else(|| feature["properties"].get("id"))
    {
        Some(Value::String(id)) => id.clone(),
        Some(Value::Number(n)) => n.to_string(),
        None => format!("geo:{index}"),
        _ => bail!("invalid feature id"),
    };
    check_id(&id)?;
    Ok(id)
}

fn feature_facts(props: &Value) -> Result<Facts> {
    let mut facts = if props.is_null() {
        Facts::default()
    } else {
        ensure!(props.is_object(), "expected properties object");
        Facts::deserialize(props)?
    };
    if facts.label.is_none() {
        facts.label = ["name", "title", "place"]
            .iter()
            .find_map(|key| props[*key].as_str())
            .map(String::from);
    }
    Ok(facts)
}

fn usgs_event(props: &Value, facts: &mut Facts, defaults: &Facts) -> bool {
    let url = props["url"]
        .as_str()
        .filter(|s| s.starts_with("https://earthquake.usgs.gov/"));
    let usgs = url.is_some()
        || defaults
            .source
            .as_deref()
            .is_some_and(|s| s.starts_with("https://earthquake.usgs.gov/"));
    if usgs {
        facts.source = facts.source.take().or_else(|| url.map(String::from));
        // USGS status describes catalog review, independent of evidence status.
        if matches!(facts.status.as_deref(), Some("reviewed" | "automatic")) {
            facts.status = None;
        }
    }
    usgs
}

fn feature_entity(feature: &Value, index: usize, defaults: &Facts) -> Result<(String, Entity)> {
    ensure!(feature["type"] == "Feature", "expected Feature");
    let props = &feature["properties"];
    let id = feature_id(feature, index)?;
    let mut e = geometry(feature)?;
    let mut facts = feature_facts(props)?;
    let usgs = usgs_event(props, &mut facts, defaults);
    e.observed_at = match props.get("observed_at") {
        Some(t) => Some(t.as_f64().context("invalid observed_at")?),
        None if usgs => props["time"].as_f64().map(|ms| ms / 1000.),
        None => props["time"].as_f64(),
    };
    facts.apply(defaults, Some(&mut e))?;
    Ok((id, e))
}

fn is_feature(entity: &Entity) -> bool {
    let geometry = entity.data["geometry"]["type"].as_str();
    entity.data.get("properties").is_some()
        && matches!(
            (entity.kind.as_str(), geometry),
            ("node", Some("Point")) | ("path", Some("LineString"))
        )
}

fn geojson(world: &mut World, input: &Value, mut defaults: Facts) -> Result<usize> {
    let features = input["features"]
        .as_array()
        .context("expected features array")?;
    defaults.source = defaults
        .source
        .or_else(|| input["metadata"]["url"].as_str().map(String::from));
    let mut ids = BTreeSet::new();
    for (index, feature) in features.iter().enumerate() {
        let (id, e) = feature_entity(feature, index, &defaults)
            .with_context(|| format!("feature {index}"))?;
        ensure!(ids.insert(id.clone()), "duplicate feature id: {id}");
        if let Some(previous) = world.entities.get(&id) {
            ensure!(
                is_feature(previous),
                "feature id {id} belongs to a non-GeoJSON entity"
            );
        }
        world.entities.insert(id, e);
    }
    Ok(features.len())
}

type Row = [f64; 4];
type Batches<'a> = BTreeMap<&'a str, Vec<(Row, Facts)>>;

fn group_samples(samples: &[Value]) -> Result<Batches<'_>> {
    let mut batches = Batches::new();
    for sample in samples {
        let id = sample["id"].as_str().context("missing sample id")?;
        let t = sample["time"].as_f64().context("invalid sample time")?;
        let [x, y, z] = <[f64; 3]>::deserialize(&sample["position"])?;
        batches
            .entry(id)
            .or_default()
            .push(([t, x, y, z], Facts::deserialize(sample)?));
    }
    Ok(batches)
}

fn group_tracks(tracks: &serde_json::Map<String, Value>) -> Result<Batches<'_>> {
    let mut batches = Batches::new();
    for (id, rows) in tracks {
        let rows = rows.as_array().context("expected track rows")?;
        ensure!(!rows.is_empty(), "empty track");
        for row in rows {
            batches
                .entry(id)
                .or_default()
                .push((Row::deserialize(row)?, Facts::default()));
        }
    }
    Ok(batches)
}

fn telemetry(world: &mut World, input: &Value, defaults: Facts) -> Result<usize> {
    let batches = match (input.get("samples"), input.get("tracks")) {
        (Some(Value::Array(samples)), None) => group_samples(samples)?,
        (None, Some(Value::Object(tracks))) => group_tracks(tracks)?,
        _ => bail!("expected samples array or tracks object"),
    };
    let count = batches.values().map(Vec::len).sum();
    for (id, batch) in batches {
        check_id(id)?;
        let e = world
            .entities
            .entry(id.to_owned())
            .or_insert_with(|| Entity {
                kind: "track".into(),
                data: json!({"samples":[]}),
                ..Default::default()
            });
        ensure!(e.kind == "track", "{id} is not a track");
        merge(e, batch, &defaults).with_context(|| format!("track {id}"))?;
    }
    Ok(count)
}

fn merge(e: &mut Entity, batch: Vec<(Row, Facts)>, defaults: &Facts) -> Result<()> {
    let mut rows = Vec::<Row>::deserialize(&e.data["samples"])?;
    let mut latest = rows.last().map_or(f64::NEG_INFINITY, |row| row[0]);
    for (row, facts) in batch {
        ensure!(row[1..].iter().all(|x| x.abs() <= 1e7), "invalid position");
        facts.apply(defaults, (row[0] >= latest).then_some(&mut *e))?;
        latest = latest.max(row[0]);
        rows.push(row);
    }
    // Stable order makes the final input at each time the correction.
    rows.sort_by(|a, b| a[0].partial_cmp(&b[0]).expect("JSON numbers are finite"));
    rows.dedup_by(|next, prev| {
        if next[0] != prev[0] {
            return false;
        }
        *prev = *next;
        true
    });
    e.observed_at = Some(latest);
    e.data["samples"] = json!(rows);
    Ok(())
}

/// Returns the number of input features or samples. The caller validates
/// and commits the working world only on success.
pub fn ingest(world: &mut World, input: &Value) -> Result<usize> {
    ensure!(input.is_object(), "expected feed object");
    let defaults = Facts::deserialize(input)?;
    match input.get("type").map(Value::as_str) {
        Some(Some("FeatureCollection")) => geojson(world, input, defaults),
        None | Some(Some("Telemetry" | "telemetry")) => telemetry(world, input, defaults),
        _ => bail!("unknown feed type"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::validate;

    #[test]
    fn usgs_events_are_timestamped_and_replayable() -> Result<()> {
        let input = serde_json::from_str(include_str!("../demo/quakes.geojson"))?;
        let mut world = World::default();
        assert_eq!(ingest(&mut world, &input)?, 2);
        let e = &world.entities["us6000m0xl"];
        assert_eq!(e.kind, "node");
        assert_eq!(e.status, "observed");
        assert_eq!(e.observed_at, Some(1704093009.476));
        assert_eq!(e.source, e.data["properties"]["url"]);
        assert_eq!(e.data["properties"]["mag"], 7.5);
        assert_eq!(e.data["properties"]["status"], "reviewed");
        assert!(e.position[1] > 0.6 && e.position[2] < 0.);
        let previous = world.clone();
        ingest(&mut world, &input)?;
        assert_eq!(world, previous);
        validate(&world)
    }

    #[test]
    fn lines_project_and_preserve_properties() -> Result<()> {
        let mut world = World::default();
        let mut input = json!({"type":"FeatureCollection","status":"simulated","features":[
            {"type":"Feature","id":4,"properties":{"name":"route","observed_at":42},
             "geometry":{"type":"LineString","coordinates":[[0,0],[90,0,25]]}}
        ]});
        assert_eq!(ingest(&mut world, &input)?, 1);
        let e = &world.entities["4"];
        assert_eq!(e.kind, "path");
        assert_eq!(e.position, [0.; 3]);
        assert_eq!(e.status, "simulated");
        assert_eq!(e.label, "route");
        assert_eq!(e.observed_at, Some(42.));
        assert_eq!(e.data["points"][0], json!([0., 0., 1.]));
        assert_eq!(e.data["points"][1][0], 1.);
        validate(&world)?;
        for bad in [
            json!([[0, 0]]),
            json!([[0, 0], [181, 1]]),
            json!([[0, 91], [0, 0]]),
            json!([[0, "0"], [0, 0]]),
        ] {
            input["features"][0]["geometry"]["coordinates"] = bad;
            assert!(ingest(&mut world, &input).is_err());
        }
        Ok(())
    }

    #[test]
    fn corrections_are_ordered_and_backfill_preserves_freshness() -> Result<()> {
        let mut world = World::default();
        let input = json!({"source":"sensor","samples":[
            {"id":"a","time":5,"position":[5,6,7],"confidence":0.75,"label":"one"},
            {"id":"b","time":3,"position":[0,0,0]},
            {"id":"a","time":1,"position":[0,0,0],"source":"older"}
        ]});
        assert_eq!(ingest(&mut world, &input)?, 3);
        let late = json!({"source":"archive","tracks":{"a":[[2,1,2,3],[1,1,1,1],[2,2,2,2]]}});
        ingest(&mut world, &late)?;
        let e = &world.entities["a"];
        assert_eq!(
            e.data["samples"],
            json!([[1., 1., 1., 1.], [2., 2., 2., 2.], [5., 5., 6., 7.]])
        );
        assert_eq!(e.source, "sensor");
        assert_eq!(e.confidence, Some(0.75));
        assert_eq!(e.observed_at, Some(5.));
        assert_eq!(e.position, [0.; 3]);
        assert_eq!(world.time, 0.);
        ingest(
            &mut world,
            &json!({"source":"fix","tracks":{"a":[[5,9,8,7]]}}),
        )?;
        let e = &world.entities["a"];
        assert_eq!(e.source, "fix");
        assert_eq!(e.data["samples"][2], json!([5., 9., 8., 7.]));
        assert_eq!(e.label, "one");
        assert_eq!(world.entities.len(), 2);
        validate(&world)
    }

    #[test]
    fn feature_ids_cannot_replace_tracks_or_scripted_nodes() -> Result<()> {
        let mut world = World::default();
        ingest(&mut world, &json!({"tracks":{"geo:0":[[1,2,3,4]]}}))?;
        let input = json!({"type":"FeatureCollection","features":[
            {"type":"Feature","properties":null,"geometry":{"type":"Point","coordinates":[0,0]}}
        ]});
        for kind in ["track", "node"] {
            world.entities.get_mut("geo:0").unwrap().kind = kind.into();
            let before = world.clone();
            assert!(ingest(&mut world, &input).is_err());
            assert_eq!(world, before);
        }
        Ok(())
    }

    #[test]
    fn rejects_invalid_telemetry() {
        for input in [
            json!({"tracks":{"space here":[[1,2,3,4]]}}),
            json!({"tracks":{"x":[[1,2,3]]}}),
            json!({"tracks":{"x":[[1,2,3,4]]},"status":"observed"}),
            json!({"tracks":{"x":[[1,2,3,4]]},"status":"bogus"}),
            json!({"samples":[{"id":"x","time":1,"position":[0,0,0],"label":"x".repeat(129)}]}),
            json!({"samples":[{"id":"x","position":[1,2,3]}]}),
            json!({"samples":[{"id":"x","time":2,"position":[0,0,0]},
                              {"id":"x","time":1,"position":[0,0,0],"status":"bogus"}]}),
        ] {
            assert!(ingest(&mut World::default(), &input).is_err(), "{input}");
        }
    }
}
