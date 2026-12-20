use super::{Room, World};
use crate::{
    model::{Entity, validate},
    script,
};
use anyhow::Result;

pub(super) fn is_meridian(world: &World) -> bool {
    world
        .entities
        .get("route.nbo.dxb")
        .is_some_and(|route| route.source == "Meridian / synthetic relay exercise")
}

// The scripts change entities as well as the camera. Always start from the
// latest saved revision, never from another temporary projection.
pub(super) fn snapshot(world: &World) -> Option<World> {
    is_meridian(world).then(|| world.clone())
}

fn project(base: &World, view: &str) -> Result<World> {
    if base.view == view || (view == "atlas" && base.view.is_empty()) {
        return Ok(base.clone());
    }
    let code = match view {
        "graph" => include_str!("../../demo/graph.js"),
        "field" => include_str!("../../demo/field.js"),
        _ => include_str!("../../demo/room.js"),
    };
    let empty = World::default();
    let input = if view == "atlas" { &empty } else { base };
    let (mut next, _) = script::execute(input, code)?;
    next.revision = base.revision;
    if view == "atlas" {
        restore_atlas(base, &mut next);
    }
    validate(&next)?;
    next.time = base.time;
    next.speed = base.speed;
    Ok(next)
}

// For a session saved in another projection, use the room script as a
// presentation template only. Keep edits to the route data, tracks and cities.
fn restore_atlas(base: &World, atlas: &mut World) {
    atlas.density.clone_from(&base.density);
    let template = std::mem::take(&mut atlas.entities);
    for (id, entity) in &base.entities {
        let mut restored = entity.clone();
        if let Some(style) = template.get(id) {
            restored.hidden = style.hidden;
            if id.starts_with("city.") && entity.data.get("location_source").is_some() {
                restore_city(&mut restored, style);
            }
        } else if id.starts_with("meridian.field.") {
            restored.hidden = true;
        }
        atlas.entities.insert(id.clone(), restored);
    }
    atlas.selected = atlas
        .selected
        .take()
        .filter(|id| atlas.entities.contains_key(id));
}

fn restore_city(city: &mut Entity, style: &Entity) {
    city.color.clone_from(&style.color);
    city.size = style.size;
    city.links.clear();
    city.label.clone_from(&style.label);
    if let Some(source) = city.data["location_source"].as_str() {
        city.source = source.into();
        city.status.clone_from(&style.status);
    }
}

impl Room {
    pub(super) fn switch_view(&mut self, view: &str) {
        if self.world.view == view {
            return;
        }
        let Some(base) = &self.meridian else {
            self.cell = None;
            self.world.view = view.into();
            super::constrain_camera(&mut self.world);
            return;
        };
        let Ok(mut next) = project(base, view) else {
            self.view_error = true;
            return;
        };
        self.view_error = false;
        next.time = self.world.time;
        next.speed = self.world.speed;
        self.samples = sample_range(&next);
        self.home = next.camera.clone();
        self.orbit = None;
        self.cell = None;
        super::constrain_camera(&mut next);
        self.page = 0;
        self.world = next;
    }

    pub(super) fn refresh_view(&mut self, mut next: World) -> World {
        if self.meridian.is_none() {
            next.view.clone_from(&self.world.view);
            return next;
        }
        if next.view == self.world.view {
            return next;
        }
        project(&next, &self.world.view).unwrap_or_else(|_| {
            self.view_error = true;
            next
        })
    }
}

pub(super) fn sample_range(world: &World) -> Option<(f64, f64)> {
    world
        .entities
        .values()
        .filter(|e| e.kind == "track" && !e.hidden)
        .filter_map(|e| {
            let samples = e.data["samples"].as_array()?;
            Some((samples.first()?[0].as_f64()?, samples.last()?[0].as_f64()?))
        })
        .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
        .filter(|(start, end)| start < end)
}
