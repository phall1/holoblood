use crate::model::{Entity, World};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const GUIDE: &str = r#"Query takes a JSON object. All supplied filters must match.
  {"kind":"node","source":"radar","status":"observed","min_confidence":0.7}
  {"near":[0,0,0],"radius":2,"since":10,"until":60,"hidden":false}
  {"bounds":[[-1,-1,-1],[1,1,1]],"linked_to":"hub"}
  {"id":"hub"} or {"text":"port"} (case-insensitive substring of id or label)
Spatial tests use entity.position in world units, except that observed tracks
use their cursor fix. Missing positions and graph-only records are excluded
from spatial tests. near and radius must be paired.
since/until are observed_at seconds. Ranges include endpoints; missing confidence
or time fails the corresponding test. linked_to follows outgoing links.
Hidden entities are included by default. Returns {count, ids, entities}, with
ids sorted and entities keyed by id. {} matches everything."#;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Filter {
    id: Option<String>,
    kind: Option<String>,
    text: Option<String>,
    source: Option<String>,
    status: Option<String>,
    hidden: Option<bool>,
    linked_to: Option<String>,
    min_confidence: Option<f32>,
    since: Option<f64>,
    until: Option<f64>,
    near: Option<[f32; 3]>,
    radius: Option<f32>,
    bounds: Option<[[f32; 3]; 2]>,
}

impl Filter {
    fn parse(value: &Value) -> Result<Self> {
        let object = value.as_object().context("expected a query object")?;
        ensure!(
            object.values().all(|v| !v.is_null()),
            "omit unused filters instead of passing null"
        );
        let mut f = Self::deserialize(value).context("invalid query filter")?;
        ensure!(
            f.near.is_some() == f.radius.is_some(),
            "near and radius must be used together"
        );
        ensure!(
            f.radius.is_none_or(|r| r.is_finite() && r >= 0.),
            "radius must be nonnegative"
        );
        ensure!(
            f.min_confidence.is_none_or(|c| (0.0..=1.0).contains(&c)),
            "min_confidence must be in [0,1]"
        );
        ensure!(
            f.since.zip(f.until).is_none_or(|(a, b)| a <= b),
            "since must not exceed until"
        );
        ensure!(
            f.near
                .iter()
                .chain(f.bounds.iter().flatten())
                .flatten()
                .all(|v| v.is_finite()),
            "coordinates must fit finite f32"
        );
        if let Some([lo, hi]) = f.bounds {
            ensure!(
                (0..3).all(|i| lo[i] <= hi[i]),
                "bounds must be [min,max] on all axes"
            );
        }
        f.text = f.text.map(|s| s.to_lowercase());
        Ok(f)
    }

    fn matches(&self, id: &str, e: &Entity, world: &World) -> bool {
        self.id.as_deref().is_none_or(|v| v == id)
            && self.kind.as_ref().is_none_or(|v| v == &e.kind)
            && self.status.as_ref().is_none_or(|v| v == &e.status)
            && self.hidden.is_none_or(|v| v == e.hidden)
            && self.linked_to.as_ref().is_none_or(|v| e.links.contains(v))
            && self
                .text
                .as_ref()
                .is_none_or(|s| id.to_lowercase().contains(s) || e.label.to_lowercase().contains(s))
            && self.provenance(e)
            && self.position_matches(e, world)
    }

    fn position_matches(&self, e: &Entity, world: &World) -> bool {
        if self.bounds.is_none() && self.near.is_none() {
            return true;
        }
        let Some(p) = crate::scene::observed_position(world, e) else {
            return false;
        };
        if e.kind == "track" && e.status == "observed" {
            self.spatial(p)
        } else {
            self.spatial(e.position)
        }
    }

    fn provenance(&self, e: &Entity) -> bool {
        self.source.as_ref().is_none_or(|v| v == &e.source)
            && self
                .min_confidence
                .is_none_or(|min| e.confidence.is_some_and(|c| c >= min))
            && self
                .since
                .is_none_or(|start| e.observed_at.is_some_and(|t| t >= start))
            && self
                .until
                .is_none_or(|end| e.observed_at.is_some_and(|t| t <= end))
    }

    fn spatial(&self, p: [f32; 3]) -> bool {
        if let Some([lo, hi]) = self.bounds
            && !(0..3).all(|i| (lo[i]..=hi[i]).contains(&p[i]))
        {
            return false;
        }
        self.near.zip(self.radius).is_none_or(|(center, r)| {
            glam::Vec3::from_array(p)
                .as_dvec3()
                .distance(glam::Vec3::from_array(center).as_dvec3())
                <= f64::from(r)
        })
    }
}

pub fn query(world: &World, filter: &Value) -> Result<Value> {
    let filter = Filter::parse(filter)?;
    let entities: BTreeMap<_, _> = world
        .entities
        .iter()
        .filter(|(id, e)| filter.matches(id, e, world))
        .collect();
    let ids: Vec<_> = entities.keys().collect();
    Ok(json!({"count":ids.len(),"ids":ids,"entities":entities}))
}
