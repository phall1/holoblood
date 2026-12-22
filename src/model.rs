use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct World {
    #[serde(skip_serializing_if = "crate::style::Style::is_default")]
    pub style: crate::style::Style,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub density: Option<crate::density::Density>,
    pub revision: u64,
    pub entities: BTreeMap<String, Entity>,
    pub camera: Camera,
    pub time: f64,
    pub speed: f64,
    pub selected: Option<String>,
    pub view: String,
}

impl World {
    pub fn atlas_density(&self) -> Option<&crate::density::Density> {
        self.density
            .as_ref()
            .filter(|_| matches!(self.view.as_str(), "" | "atlas"))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.,
            pitch: 0.18,
            distance: 4.,
            target: [0.; 3],
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Entity {
    pub kind: String,
    pub label: String,
    pub position: [f32; 3],
    pub color: String,
    pub size: f32,
    pub links: Vec<String>,
    pub source: String,
    pub confidence: Option<f32>,
    pub observed_at: Option<f64>,
    pub status: String,
    pub hidden: bool,
    pub data: serde_json::Value,
}

pub const KINDS: &[&str] = &[
    "globe",
    "node",
    "ring",
    "particles",
    "surface",
    "path",
    "mesh",
    "panel",
    "track",
    "grid",
];
pub const STATUSES: &[&str] = &["", "observed", "simulated", "inferred", "predicted"];
pub const VIEWS: &[&str] = &["", "atlas", "graph", "field"];

fn coordinate(p: [f32; 3]) -> bool {
    p.iter().all(|x| x.abs() <= 1e7)
}

fn valid_id(id: &str) -> bool {
    (1..=96).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}

fn metadata(e: &Entity) -> Result<()> {
    ensure!(KINDS.contains(&e.kind.as_str()), "unknown kind: {}", e.kind);
    ensure!(
        STATUSES.contains(&e.status.as_str()),
        "invalid evidence status"
    );
    ensure!(
        e.status != "observed" || !e.source.trim().is_empty(),
        "observation requires a source"
    );
    ensure!(
        e.label.chars().count() <= 128 && e.source.len() <= 2048,
        "label or source too long"
    );
    ensure!(
        e.confidence.is_none_or(|v| (0.0..=1.).contains(&v)),
        "confidence must be in [0,1]"
    );
    ensure!(
        e.observed_at.is_none_or(f64::is_finite),
        "nonfinite observation time"
    );
    Ok(())
}

fn presentation(e: &Entity) -> Result<()> {
    ensure!(coordinate(e.position), "invalid position");
    ensure!((0.0..=1e5).contains(&e.size), "invalid size");
    if !e.color.is_empty() {
        let hex = e.color.strip_prefix('#').context("color must be #rrggbb")?;
        ensure!(
            hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
            "color must be #rrggbb"
        );
    }
    if let Some(p) = e.data.get("graph_position") {
        ensure!(
            coordinate(serde_json::from_value(p.clone())?),
            "invalid graph position"
        );
    }
    Ok(())
}

fn surface(e: &Entity) -> Result<usize> {
    let Some(values) = e.data.get("values") else {
        ensure!(
            e.status != "observed",
            "observed surface requires data.values"
        );
        return Ok(0);
    };
    let rows = values.as_array().context("expected surface rows")?;
    let cols = values[0]
        .as_array()
        .context("expected surface columns")?
        .len();
    ensure!(
        rows.len() >= 2 && cols >= 2,
        "expected at least 2×2 surface"
    );
    for row in rows {
        let cells = row.as_array().context("expected a surface row")?;
        ensure!(cells.len() == cols, "ragged surface");
        ensure!(
            cells
                .iter()
                .all(|v| v.as_f64().is_some_and(|n| n.abs() <= 1e7)),
            "invalid surface value"
        );
    }
    Ok(rows.len() * cols)
}

fn geometry(e: &Entity) -> Result<usize> {
    let (field, columns) = match e.kind.as_str() {
        "track" => ("samples", 4),
        "surface" => return surface(e),
        "mesh" | "path" => ("points", 3),
        _ => return Ok(0),
    };
    let rows = e.data[field]
        .as_array()
        .with_context(|| format!("expected data.{field} array"))?;
    ensure!(!rows.is_empty(), "empty {field}");
    ensure!(
        e.kind != "mesh" || rows.len().is_multiple_of(3),
        "mesh expects triangles"
    );
    let mut last = f64::NEG_INFINITY;
    for row in rows {
        let v = row.as_array().context("expected vector")?;
        ensure!(v.len() == columns, "expected {columns} entries in {field}");
        if columns == 4 {
            let time = v[0].as_f64().context("invalid sample time")?;
            ensure!(time > last, "sample times must increase");
            last = time;
        }
        ensure!(
            v[columns - 3..]
                .iter()
                .all(|x| x.as_f64().is_some_and(|n| n.abs() <= 1e7)),
            "invalid coordinates in {field}"
        );
    }
    Ok(rows.len())
}

fn check_depth(data: &serde_json::Value, remaining: usize) -> Result<()> {
    ensure!(remaining > 0, "data nested too deeply");
    match data {
        serde_json::Value::Array(items) => {
            items.iter().try_for_each(|v| check_depth(v, remaining - 1))
        }
        serde_json::Value::Object(fields) => fields
            .values()
            .try_for_each(|v| check_depth(v, remaining - 1)),
        _ => Ok(()),
    }
}

fn validate_entity(world: &World, id: &str, e: &Entity) -> Result<usize> {
    ensure!(valid_id(id), "invalid id");
    check_depth(&e.data, 64)?;
    metadata(e)?;
    presentation(e)?;
    if crate::compute::enabled(e) {
        crate::compute::validate(e)?;
    }
    for target in &e.links {
        ensure!(
            world.entities.contains_key(target),
            "missing link target {target}"
        );
    }
    geometry(e)
}

fn validate_view(world: &World) -> Result<()> {
    world.style.validate()?;
    let c = &world.camera;
    ensure!(
        coordinate(c.target) && c.yaw.is_finite() && c.pitch.is_finite(),
        "invalid camera"
    );
    ensure!(
        (0.01..=1e7).contains(&c.distance),
        "invalid camera distance"
    );
    ensure!(
        world.time.abs() <= 1e13 && world.speed.abs() <= 1e6,
        "invalid timeline"
    );
    ensure!(VIEWS.contains(&world.view.as_str()), "invalid view");
    if let Some(id) = &world.selected {
        ensure!(world.entities.contains_key(id), "missing selection {id}");
    }
    Ok(())
}

pub fn validate(world: &World) -> Result<()> {
    if let Some(d) = &world.density {
        d.validate()?;
    }
    validate_view(world)?;
    crate::motion::validate(world)?;
    ensure!(world.entities.len() <= 100_000, "entity limit exceeded");
    let mut elements = 0;
    for (id, e) in &world.entities {
        elements +=
            validate_entity(world, id, e).with_context(|| format!("entity {id}"))? + e.links.len();
        ensure!(elements <= 500_000, "geometry and link limit exceeded");
    }
    // Include headroom for the versioned interchange envelope and f32 to JSON expansion.
    ensure!(
        serde_json::to_vec(&serde_json::to_value(world)?)?.len() <= 31 * 1024 * 1024,
        "world exceeds 31 MiB"
    );
    Ok(())
}
