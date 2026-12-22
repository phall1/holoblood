mod layout;
mod query;
pub use layout::{layout, planar};
pub use query::{GUIDE, query};

use crate::{model::World, scene::Scene};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub fn inspect(world: &World, scene: &Scene, width: u32, height: u32) -> Value {
    let mut kinds = BTreeMap::new();
    let mut hidden = vec![];
    let mut unprojected = vec![];
    let mut dangling = vec![];
    let mut links = 0;
    let mut offscreen = BTreeSet::new();
    let mut visible = BTreeSet::new();
    for (id, x, y) in &scene.points {
        if (0.0..width as f32).contains(x) && (0.0..height as f32).contains(y) {
            visible.insert(id);
        } else {
            offscreen.insert(id);
        }
    }
    for (id, e) in &world.entities {
        *kinds.entry(&e.kind).or_insert(0usize) += 1;
        if e.hidden {
            hidden.push(id);
        } else if !visible.contains(id) && !offscreen.contains(id) {
            unprojected.push(id);
        }
        links += e.links.len();
        for target in &e.links {
            if !world.entities.contains_key(target) {
                dangling.push([id, target]);
            }
        }
    }
    json!({
        "revision":world.revision,"view":world.view,"time":world.time,"speed":world.speed,
        "camera":world.camera,"selected":world.selected,"style":world.style,
        "entities":world.entities.len(),"kinds":kinds,"hidden":hidden,
        "density":world.density.as_ref().map(crate::density::Density::summary),
        "links":links,"dangling_links":dangling,
        "provenance":provenance(world),
        "viewport":{"width":width,"height":height,"triangles":scene.vertices.len()/3,"truncated":scene.truncated,"gpu_clouds":scene.clouds.len(),
            "gpu_particles":scene.clouds.iter().map(crate::compute::Cloud::count).sum::<u32>(),
            "point_scope":"Scene anchors only. Unprojected includes anchors culled by the camera or excluded by the view.",
            "visible":visible,"offscreen":offscreen,"unprojected":unprojected,
            "points":scene.points,"labels":label_diagnostics(scene,width,height)}
    })
}

fn provenance(world: &World) -> Value {
    let mut sources = BTreeMap::new();
    let mut statuses = BTreeMap::new();
    let mut missing_source = vec![];
    let mut missing_confidence = vec![];
    let mut low_confidence = vec![];
    let mut missing_time = vec![];
    let mut future = vec![];
    let mut oldest = None::<f64>;
    let mut newest = None::<f64>;
    for (id, e) in &world.entities {
        *statuses.entry(&e.status).or_insert(0usize) += 1;
        if e.source.trim().is_empty() {
            missing_source.push(id);
        } else {
            *sources.entry(&e.source).or_insert(0usize) += 1;
        }
        match e.confidence {
            None => missing_confidence.push(id),
            Some(c) if c < 0.5 => low_confidence.push(id),
            _ => {}
        }
        if let Some(t) = e.observed_at {
            oldest = Some(oldest.unwrap_or(t).min(t));
            newest = Some(newest.unwrap_or(t).max(t));
            if t > world.time {
                future.push(id);
            }
        } else {
            missing_time.push(id);
        }
    }
    json!({"sources":sources,"statuses":statuses,"missing_source":missing_source,
        "missing_confidence":missing_confidence,"confidence_below_0_5":low_confidence,
        "missing_observed_at":missing_time,"earliest":oldest,"latest":newest,"future":future})
}

fn clipped(x: f32, y: f32, right: f32, width: u32, height: u32) -> bool {
    x < 0. || y < 0. || right > width as f32 || y + 14. > height as f32
}

fn label_diagnostics(scene: &Scene, width: u32, height: u32) -> Value {
    // Font metrics differ between the interactive and headless renderers.
    let mut boxes: Vec<_> = scene
        .labels
        .iter()
        .map(|label| {
            let right = label.x + label.text.chars().count() as f32 * 7.;
            (&label.id, label.x, label.y, right)
        })
        .collect();
    boxes.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut clipped_ids = vec![];
    let mut overlaps = vec![];
    let mut comparisons = 0;
    let mut truncated = false;
    for (i, &(id, x, y, right)) in boxes.iter().enumerate() {
        if clipped(x, y, right, width, height) {
            clipped_ids.push(id);
        }
        for &(other, left, top, end) in &boxes[i + 1..] {
            if top >= y + 14. {
                break;
            }
            if comparisons >= 100_000 || overlaps.len() >= 100 {
                truncated = true;
                break;
            }
            comparisons += 1;
            if x < end && left < right {
                overlaps.push([id, other]);
            }
        }
    }
    json!({"count":boxes.len(),"estimated_glyph_px":[7,14],"clipped":clipped_ids,
        "scope":"Estimated at scene label positions before export callout placement.",
        "overlaps":overlaps,"overlaps_truncated":truncated})
}

fn changes(before: Value, after: Value) -> Value {
    let mut changed = json!({});
    for (key, old) in before.as_object().unwrap() {
        if old != &after[key] {
            changed[key] = json!({"before":old,"after":after[key]});
        }
    }
    changed
}

pub fn diff(before: &World, after: &World) -> Value {
    let added: Vec<_> = after
        .entities
        .keys()
        .filter(|id| !before.entities.contains_key(*id))
        .collect();
    let mut removed = vec![];
    let mut changed = BTreeMap::new();
    for (id, old) in &before.entities {
        match after.entities.get(id) {
            None => removed.push(id),
            Some(new) if old != new => {
                changed.insert(id, changes(json!(old), json!(new)));
            }
            _ => {}
        }
    }
    let settings = |w: &World| json!({"camera":w.camera,"time":w.time,"speed":w.speed,"view":w.view,"selected":w.selected,"style":w.style});
    let mut delta = changes(settings(before), settings(after));
    if let Some(change) = density_change(before, after) {
        delta["density"] = change;
    }
    json!({"from":before.revision,"to":after.revision,"added":added,"removed":removed,
        "changed":changed,"settings":delta})
}

fn density_change(before: &World, after: &World) -> Option<Value> {
    let a = before.density.as_ref();
    let b = after.density.as_ref();
    if a == b {
        return None;
    }
    // Distributions can change even when totals and metadata are identical.
    let changed_cells = match (a, b) {
        (Some(old), Some(new)) => old.grid.levels[0]
            .iter()
            .zip(&new.grid.levels[0])
            .filter(|(x, y)| x != y)
            .count(),
        (Some(d), None) | (None, Some(d)) => d.grid.occupied,
        (None, None) => return None,
    };
    Some(
        json!({"before":a.map(crate::density::Density::summary),"after":b.map(crate::density::Density::summary),"changed_cells":changed_cells}),
    )
}

#[cfg(test)]
mod tests;
