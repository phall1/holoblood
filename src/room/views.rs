use super::{Camera, Room, World};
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
    next.style = base.style;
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

pub(super) fn geographic(e: &Entity) -> bool {
    e.data["geo"] == true
        || e.data["geometry"]["type"] == "Point"
        || (e.data["longitude"].is_number() && e.data["latitude"].is_number())
}

pub(super) fn center_earth(camera: &mut Camera, point: glam::Vec3) {
    camera.target = [0.; 3];
    camera.yaw = point.x.atan2(point.z);
    camera.pitch = point.y.atan2(point.x.hypot(point.z));
}

impl Room {
    // Bring a selected earth location into sight when it is on the far side.
    // Keep the user's orbit for visible points and non-geographic entities.
    pub(super) fn reveal_selection(&mut self) {
        let Some(e) = self
            .world
            .selected
            .as_ref()
            .and_then(|id| self.world.entities.get(id))
        else {
            return;
        };
        if e.hidden || !geographic(e) || !matches!(self.world.view.as_str(), "" | "atlas") {
            return;
        }
        let Some(point) = crate::scene::observed_position(&self.world, e) else {
            return;
        };
        let point = glam::Vec3::from(point);
        let camera = &mut self.world.camera;
        if camera.target == [0.; 3] && super::overview::behind_earth(camera, point) {
            center_earth(camera, point);
        }
    }

    pub(super) fn with_layout(mut self, linked: bool) -> Result<Self> {
        if linked {
            self.link()?;
        }
        Ok(self)
    }

    pub(super) fn active_camera(&mut self) -> &mut Camera {
        if self.graph_active
            && let Some(graph) = &mut self.graph
        {
            return &mut graph.get_mut().camera;
        }
        &mut self.world.camera
    }

    pub(super) fn toggle_linked(&mut self) {
        if self.graph.is_some() {
            self.unlink();
        } else {
            self.view_error = self.link().is_err();
        }
    }

    pub(super) fn unlink(&mut self) {
        self.transition = None;
        self.graph = None;
        self.graph_projection.take();
        self.graph_active = false;
        self.orbit = None;
    }

    // Materialize the alternate layout once per revision. The stage copies
    // only time and selection from the atlas when preparing a frame.
    pub(super) fn link(&mut self) -> Result<()> {
        self.transition = None;
        let mut graph = if let Some(base) = &self.meridian {
            let graph = project(base, "graph")?;
            if self.world.view != "atlas" && !self.world.view.is_empty() {
                let mut atlas = project(base, "atlas")?;
                atlas.time = self.world.time;
                atlas.speed = self.world.speed;
                atlas.selected = self
                    .world
                    .selected
                    .take()
                    .filter(|id| atlas.entities.contains_key(id));
                self.home = atlas.camera.clone();
                self.kinds = super::filter::kinds(&atlas);
                self.world = atlas;
            }
            graph
        } else {
            let mut graph = self.world.clone();
            graph.view = "graph".into();
            graph.density = None;
            graph
        };
        self.world.view = "atlas".into();
        super::constrain_camera(&mut self.world);
        self.samples = sample_range(&self.world);
        self.clock = super::clock::Basis::timeline(&self.world);
        self.orbit = None;
        self.graph_home = graph_camera(&graph);
        graph.camera.clone_from(&self.graph_home);
        self.graph = Some(graph.into());
        Ok(())
    }

    pub(super) fn switch_view(&mut self, view: &str) {
        self.transition = None;
        if let Some(graph) = self.graph.take() {
            let selection = self.world.selected.clone();
            self.unlink();
            self.switch_view(view);
            if view == "graph" && !self.view_error {
                self.world.camera = graph.into_inner().camera;
                self.home.clone_from(&self.graph_home);
            }
            self.world.selected = selection.filter(|id| self.world.entities.contains_key(id));
            self.check_filter();
            return;
        }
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
        self.clock = super::clock::Basis::timeline(&next);
        self.kinds = super::filter::kinds(&next);
        self.home = next.camera.clone();
        self.orbit = None;
        self.cell = None;
        super::constrain_camera(&mut next);
        self.page = 0;
        self.world = next;
        self.check_filter();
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

pub(super) fn graph_position(e: &Entity) -> Option<glam::Vec3> {
    let [x, y, z] = e.data["graph_position"].as_array()?.as_slice() else {
        return None;
    };
    Some(glam::Vec3::new(
        x.as_f64()? as f32,
        y.as_f64()? as f32,
        z.as_f64()? as f32,
    ))
}

// Fit authored graph coordinates into the narrow pane, independently of
// geographic yaw and zoom. Keep the session camera for unlaid-out worlds.
fn graph_camera(world: &World) -> Camera {
    let mut min = glam::Vec3::splat(f32::INFINITY);
    let mut max = -min;
    for p in world
        .entities
        .values()
        .filter(|e| !e.hidden)
        .filter_map(graph_position)
    {
        min = min.min(p);
        max = max.max(p);
    }
    if min == max || !min.is_finite() {
        return world.camera.clone();
    }
    let span = max - min;
    Camera {
        yaw: 0.,
        pitch: 0.,
        distance: span.x.max(span.y) * 1.42 + span.z * 0.5 + 0.01,
        target: ((min + max) * 0.5).to_array(),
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
