//! Deterministic analytical layouts on the same entities as the atlas.
use crate::model::{Entity, World};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub const GUIDE: &str = r#"Project numeric evidence into data.graph_position. Switch to graph to see it.
  {"preset":"section"}  longitude, depth_km (positive down), latitude
  {"preset":"timeline","dimensions":2,"filter":{"status":"observed"}}
  {"axes":["hours","magnitude",{"field":"depth_km","reverse":true}]}
  {"axes":["observed_at",{"field":"properties.weather.wind","label":"Wind","unit":"m/s","domain":[0,50]}]}
Presets support dimensions 2 (omit Z) or 3. Timeline uses observed_at seconds
if present on a filtered magnitude record, otherwise hours; Y magnitude, optional Z
depth_km. Defaults: section 3D, timeline 2D. Custom axes: 2 or 3 in XYZ order.
Fields: observed_at, confidence, dotted data.* or properties.* object keys;
bare names look in data.properties then data. Longitude/latitude also read
GeoJSON Point coordinates. Depth requires explicit depth_km; magnitude accepts mag.
Filter uses query syntax. Missing/non-numeric observations and points outside
inclusive axis domains are skipped. Only projected records are updated; other
graph positions, atlas, visibility, camera, selection and view are unchanged.
Each axis maps its domain (default: projected range) to [-1,1]; constants
center at zero. Returns counts and axes with labels, units, ranges and domains."#;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    preset: Option<Preset>,
    dimensions: Option<usize>,
    axes: Option<Vec<Spec>>,
    filter: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Preset {
    Section,
    Timeline,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Spec {
    Field(String),
    Detailed(Axis),
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Axis {
    field: String,
    label: Option<String>,
    unit: Option<String>,
    domain: Option<[f64; 2]>,
    #[serde(default)]
    reverse: bool,
}

impl Axis {
    fn named(field: &str) -> Self {
        Self {
            field: field.into(),
            ..Self::default()
        }
    }

    fn validate(&self) -> Result<()> {
        let parts = self.field.split('.');
        ensure!(
            self.field.len() <= 128
                && parts.clone().count() <= 16
                && parts.clone().all(|key| !key.is_empty()
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))),
            "expected a dotted numeric field path"
        );
        for text in self.label.iter().chain(self.unit.iter()) {
            ensure!(
                text.len() <= 96 && !text.chars().any(char::is_control),
                "invalid axis text"
            );
        }
        if let Some([lo, hi]) = self.domain {
            ensure!(
                lo < hi && (hi - lo).is_finite(),
                "expected increasing finite axis domain"
            );
        }
        Ok(())
    }

    fn read(&self, entity: &Entity) -> Option<f64> {
        let data = &entity.data;
        match self.field.as_str() {
            "observed_at" => entity.observed_at,
            // Widen via the stored decimal so inclusive JSON bounds stay inclusive.
            "confidence" => entity.confidence?.to_string().parse().ok(),
            "longitude" => coordinate(data, "longitude", 0, 180.),
            "latitude" => coordinate(data, "latitude", 1, 90.),
            "magnitude" => property(data, "magnitude")
                .or_else(|| property(data, "mag"))?
                .as_f64(),
            path => property(data, path)?.as_f64(),
        }
    }

    fn report(&self, range: Option<[f64; 2]>) -> Value {
        let (label, unit) = match self.field.rsplit('.').next().unwrap() {
            "longitude" => ("Longitude", "°E"),
            "latitude" => ("Latitude", "°N"),
            "depth_km" => ("Depth", "km"),
            "observed_at" => ("Observation time", "s"),
            "hours" => ("Relative time", "h"),
            "magnitude" | "mag" => ("Magnitude", "M"),
            "confidence" => ("Confidence", "fraction"),
            key => (key, ""),
        };
        json!({"field":self.field, "label":self.label.as_deref().unwrap_or(label),
            "unit":self.unit.as_deref().unwrap_or(unit), "reverse":self.reverse,
            "domain":self.domain.or(range), "range":range})
    }
}

fn property<'a>(data: &'a Value, path: &str) -> Option<&'a Value> {
    let mut keys = path.split('.');
    let first = keys.next()?;
    let root = match first {
        "data" => data,
        "properties" => data.get("properties")?,
        key => data["properties"].get(key).or_else(|| data.get(key))?,
    };
    keys.try_fold(root, |value, key| value.get(key))
}

fn coordinate(data: &Value, key: &str, index: usize, limit: f64) -> Option<f64> {
    let geometry = &data["geometry"];
    property(data, key)
        .or_else(|| (geometry["type"] == "Point").then(|| &geometry["coordinates"][index]))?
        .as_f64()
        .filter(|n| n.abs() <= limit)
}

fn timeline<'a>(
    mut entities: impl Iterator<Item = &'a Entity>,
    dimensions: Option<usize>,
) -> Vec<Axis> {
    let magnitude = Axis::named("magnitude");
    let has_time = entities.any(|e| {
        e.observed_at.is_some() && crate::scene::available(e) && magnitude.read(e).is_some()
    });
    let clock = if has_time { "observed_at" } else { "hours" };
    let mut axes = vec![Axis::named(clock), magnitude];
    if dimensions == Some(3) {
        axes.push(Axis::named("depth_km"));
    }
    axes
}

fn axes<'a>(request: Request, entities: impl Iterator<Item = &'a Entity>) -> Result<Vec<Axis>> {
    let mut axes = match (request.preset, request.axes) {
        (None, Some(specs)) => {
            ensure!(
                request.dimensions.is_none_or(|n| n == specs.len()),
                "dimensions must match axes"
            );
            specs
                .into_iter()
                .map(|spec| match spec {
                    Spec::Field(field) => Axis::named(&field),
                    Spec::Detailed(axis) => axis,
                })
                .collect::<Vec<_>>()
        }
        (Some(Preset::Section), None) => vec![
            Axis::named("longitude"),
            Axis {
                reverse: true,
                ..Axis::named("depth_km")
            },
            Axis::named("latitude"),
        ],
        (Some(Preset::Timeline), None) => timeline(entities, request.dimensions),
        _ => anyhow::bail!("supply either preset or axes"),
    };
    let dimensions = request.dimensions.unwrap_or(axes.len());
    ensure!(
        (2..=3).contains(&dimensions) && dimensions <= axes.len(),
        "expected two or three axes"
    );
    axes.truncate(dimensions);
    axes.iter().try_for_each(Axis::validate)?;
    Ok(axes)
}

fn normalize(value: f64, [lo, hi]: [f64; 2], reverse: bool) -> f64 {
    if lo == hi {
        return 0.;
    }
    let n = (value - lo) / (hi - lo) * 2. - 1.;
    if reverse { -n } else { n }
}

struct Samples {
    rows: Vec<(String, Vec<f64>)>,
    ranges: Vec<Option<[f64; 2]>>,
    missing: usize,
    outside: usize,
}

fn sample<'a>(
    axes: &[Axis],
    selected: impl Iterator<Item = (&'a String, &'a Entity)>,
) -> Result<Samples> {
    let mut rows = Vec::new();
    let mut missing = 0usize;
    let mut outside = 0usize;
    let mut ranges = vec![None::<[f64; 2]>; axes.len()];
    for (id, entity) in selected {
        let values = axes
            .iter()
            .map(|a| a.read(entity))
            .collect::<Option<Vec<_>>>();
        let Some(values) = values.filter(|_| crate::scene::available(entity)) else {
            missing += 1;
            continue;
        };
        if axes
            .iter()
            .zip(&values)
            .any(|(a, &v)| a.domain.is_some_and(|[lo, hi]| v < lo || v > hi))
        {
            outside += 1;
            continue;
        }
        ensure!(
            entity.data.is_null() || entity.data.is_object(),
            "{id}: projection needs object data"
        );
        for (range, &v) in ranges.iter_mut().zip(&values) {
            let [lo, hi] = range.get_or_insert([v, v]);
            *lo = lo.min(v);
            *hi = hi.max(v);
        }
        rows.push((id.clone(), values));
    }
    ensure!(
        ranges
            .iter()
            .flatten()
            .all(|[lo, hi]| (hi - lo).is_finite()),
        "axis range overflow"
    );
    Ok(Samples {
        rows,
        ranges,
        missing,
        outside,
    })
}

fn filtered_ids(world: &World, filter: &Value) -> Result<BTreeSet<String>> {
    let mut result = crate::analysis::query(world, filter)?;
    Ok(serde_json::from_value(result["ids"].take())?)
}

/// Plan all writes before committing. Revision management belongs to the caller.
pub fn apply(world: &mut World, request: Value) -> Result<Value> {
    let request: Request = serde_json::from_value(request)?;
    let ids = request
        .filter
        .as_ref()
        .map(|filter| filtered_ids(world, filter))
        .transpose()?;
    let selected = world
        .entities
        .iter()
        .filter(|(id, _)| ids.as_ref().is_none_or(|set| set.contains(*id)));
    let axes = axes(request, selected.clone().map(|(_, e)| e))?;
    let Samples {
        rows,
        ranges,
        missing,
        outside,
    } = sample(&axes, selected)?;
    let projected = rows.len();
    for (id, values) in rows {
        let mut position = [0.; 3];
        for (i, value) in values.into_iter().enumerate() {
            let axis = &axes[i];
            position[i] = normalize(value, axis.domain.or(ranges[i]).unwrap(), axis.reverse);
        }
        world.entities.get_mut(&id).unwrap().data["graph_position"] = json!(position);
    }
    let metadata = axes
        .iter()
        .zip(ranges)
        .map(|(axis, range)| axis.report(range))
        .collect::<Vec<_>>();
    Ok(
        json!({"projected":projected,"missing":missing,"outside_domain":outside,
        "filtered":world.entities.len()-projected-missing-outside,"dimensions":axes.len(),"axes":metadata}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(properties: Value) -> Entity {
        Entity {
            kind: "node".into(),
            data: json!({"properties":properties}),
            ..Entity::default()
        }
    }

    fn seismic_world() -> Result<World> {
        let rows: Vec<Value> = serde_json::from_str(include_str!("../demo/seismic.rows.json"))?;
        let mut world = World::default();
        for row in rows {
            let id = row["id"].as_str().unwrap().to_owned();
            let lon = row["longitude"].as_f64().unwrap().to_radians();
            let lat = row["latitude"].as_f64().unwrap().to_radians();
            let mut event = node(row);
            event.position =
                [lon.sin() * lat.cos(), lat.sin(), lon.cos() * lat.cos()].map(|v| v as f32);
            world.entities.insert(id, event);
        }
        world.selected = Some("us7000u7ci".into());
        world
            .entities
            .get_mut("us7000u7ci")
            .unwrap()
            .links
            .push("us7000u7cg".into());
        Ok(world)
    }

    #[test]
    fn seismic_section_and_timeline_share_the_atlas() -> Result<()> {
        let mut world = seismic_world()?;
        let original = world.clone();
        let section = apply(&mut world, json!({"preset":"section"}))?;
        assert_eq!(section["projected"], 928);
        assert_eq!(section["axes"][1]["range"], json!([-1.95, 662.493]));
        assert_eq!(section["axes"][1]["unit"], "km");
        for entity in world.entities.values() {
            let depth = entity.data["properties"]["depth_km"].as_f64().unwrap();
            let y = entity.data["graph_position"][1].as_f64().unwrap();
            assert!((y - (1. - 2. * (depth + 1.95) / 664.443)).abs() < 1e-12);
        }
        crate::model::validate(&world)?;
        let mut loaded: World = serde_json::from_slice(&serde_json::to_vec(&world)?)?;
        assert_eq!(loaded, world);
        assert_eq!(apply(&mut loaded, json!({"preset":"section"}))?, section);
        assert_eq!(loaded, world);
        let timeline = apply(&mut loaded, json!({"preset":"timeline"}))?;
        assert_eq!(timeline["axes"][0]["range"], json!([-335.5663, -2.587]));
        assert_eq!(timeline["axes"][1]["range"], json!([2.5, 7.1]));
        assert_eq!(loaded.entities["us7000u7ci"].data["graph_position"][0], 1.);
        for entity in loaded.entities.values_mut() {
            let point = entity
                .data
                .as_object_mut()
                .unwrap()
                .remove("graph_position")
                .unwrap();
            assert_eq!(point[2], 0.);
        }
        assert_eq!(loaded, original);
        Ok(())
    }

    #[test]
    fn filter_domain_missing_and_constant_axis() -> Result<()> {
        let mut world = World::default();
        for (id, wind) in [
            ("a", json!(4)),
            ("b", json!(8)),
            ("c", json!("2")),
            ("d", json!(1)),
            ("e", json!(3)),
        ] {
            let mut e = node(json!({"weather":{"wind":wind},"missing":id=="e"}));
            e.hidden = id == "d";
            e.observed_at = Some(42.);
            world.entities.insert(id.into(), e);
        }
        let report = apply(
            &mut world,
            json!({"filter":{"hidden":false},
            "axes":["observed_at", {"field":"data.properties.weather.wind","label":"Wind","unit":"m/s","domain":[0,4],"reverse":true}]}),
        )?;
        assert_eq!(report["projected"], 1);
        assert_eq!(report["missing"], 2);
        assert_eq!(report["filtered"], 1);
        assert_eq!(report["outside_domain"], 1);
        assert_eq!(report["axes"][1]["range"], json!([4., 4.]));
        assert_eq!(report["axes"][1]["unit"], "m/s");
        assert_eq!(
            world.entities["a"].data["graph_position"],
            json!([0., -1., 0.])
        );
        assert!(
            world
                .entities
                .values()
                .skip(1)
                .all(|e| e.data.get("graph_position").is_none())
        );
        Ok(())
    }

    #[test]
    fn point_height_is_not_depth_and_clocks_never_mix() -> Result<()> {
        let mut world = World::default();
        let mut a = node(json!({"mag":4}));
        a.observed_at = Some(1_700_000_000.);
        a.data["geometry"] = json!({"type":"Point","coordinates":[10,20,5]});
        world.entities.insert("a".into(), a);
        world
            .entities
            .insert("b".into(), node(json!({"hours":3,"mag":5})));
        let report = apply(&mut world, json!({"preset":"section"}))?;
        assert_eq!(report["missing"], 2);
        assert_eq!(report["axes"][0]["range"], Value::Null);
        world.entities.get_mut("a").unwrap().data["depth_km"] = json!(9);
        let report = apply(&mut world, json!({"preset":"section"}))?;
        assert_eq!(report["axes"][2]["range"], json!([20., 20.]));
        let report = apply(&mut world, json!({"preset":"timeline"}))?;
        assert_eq!(report["axes"][0]["field"], "observed_at");
        assert_eq!(report["missing"], 1);
        world.entities.get_mut("a").unwrap().data["properties"] = json!({});
        let report = apply(&mut world, json!({"preset":"timeline"}))?;
        assert_eq!(report["axes"][0]["field"], "hours");
        assert_eq!(report["projected"], 1);
        Ok(())
    }

    #[test]
    fn invalid_requests_and_incompatible_data_are_atomic() {
        let mut world = World::default();
        for (id, data) in [("a", Value::Null), ("b", json!([]))] {
            world.entities.insert(
                id.into(),
                Entity {
                    data,
                    observed_at: Some(2.),
                    confidence: Some(0.5),
                    ..node(Value::Null)
                },
            );
        }
        let original = world.clone();
        for request in [
            json!({"axes":["x"]}),
            json!({"axes":["x","data..y"]}),
            json!({"axes":["x","properties.v[0]"]}),
            json!({"axes":["x",{"field":"y","domain":[1,1]}]}),
            json!({"preset":"section","dimensions":4}),
            json!({"axes":["observed_at","confidence"]}),
        ] {
            assert!(apply(&mut world, request).is_err());
            assert_eq!(world, original);
        }
    }
}
