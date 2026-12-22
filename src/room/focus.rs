//! Explicit focus runs on Rune's window clock, independent of track playback.
use super::{Camera, Room, Tx, World, overview, views};
use std::{
    f64::consts::{PI, TAU},
    time::Duration,
};

const DURATION: f64 = 0.32;

pub(super) struct Transition {
    start: f64,
    primary: Option<Travel>,
    linked: Option<Travel>,
}

struct Travel {
    from: Camera,
    to: Camera,
}

impl Travel {
    fn new(from: &Camera, mut to: Camera) -> Option<Self> {
        // Keep the endpoint on the same turn as the starting angle. The next
        // drag then continues numerically across the antimeridian as well.
        // Do the subtraction in f64 so repeated focus after multiple full
        // turns rounds back to exactly the same stored f32 endpoint.
        let yaw = f64::from(from.yaw);
        let delta = f64::from(to.yaw) - yaw;
        if delta.abs() > PI {
            let turn = delta.rem_euclid(TAU);
            to.yaw = (yaw + if turn > PI { turn - TAU } else { turn }) as f32;
        }
        if from == &to {
            return None;
        }
        Some(Self {
            from: from.clone(),
            to,
        })
    }

    fn entity(world: &World, id: &str) -> Option<Self> {
        let e = world.entities.get(id).filter(|e| !e.hidden)?;
        let point = overview::anchor(world, e)?;
        let mut to = world.camera.clone();
        if matches!(world.view.as_str(), "" | "atlas")
            && (views::geographic(e) || overview::globe_camera(world))
        {
            views::center_earth(&mut to, point);
        } else {
            to.target = point.to_array();
        }
        Self::new(&world.camera, to)
    }

    fn apply(&self, camera: &mut Camera, f: f32) {
        let lerp = |a: f32, b: f32| a * (1. - f) + b * f;
        camera.yaw = lerp(self.from.yaw, self.to.yaw);
        camera.pitch = lerp(self.from.pitch, self.to.pitch);
        camera.target = std::array::from_fn(|i| lerp(self.from.target[i], self.to.target[i]));
    }
}

impl Room {
    fn primary_focus(&mut self) -> Option<Travel> {
        if let Some(cell) = self.cell {
            self.graph_active = false;
            let mut to = self.world.camera.clone();
            to.target = [0.; 3];
            to.yaw = cell.lon.to_radians() as f32;
            to.pitch = cell.lat.to_radians() as f32;
            return Travel::new(&self.world.camera, to);
        }
        Travel::entity(&self.world, self.world.selected.as_deref()?)
    }

    fn linked_focus(&mut self) -> Option<Travel> {
        let graph = self.graph.as_mut()?.get_mut();
        graph.time = self.world.time;
        Travel::entity(graph, self.world.selected.as_deref()?)
    }

    pub(super) fn focus_selection(&mut self, tx: &mut Tx) {
        self.begin_focus(tx.clock());
        tx.instant();
        if self.transition.is_some() {
            tx.wake_after(Duration::ZERO);
        }
    }

    pub(super) fn begin_focus(&mut self, start: f64) {
        self.orbit = None;
        let primary = self.primary_focus();
        let linked = self.linked_focus();
        self.transition = (primary.is_some() || linked.is_some()).then_some(Transition {
            start,
            primary,
            linked,
        });
        if self.reduced_motion.get() {
            self.advance_focus(start);
        }
    }

    pub(super) fn advance_focus(&mut self, now: f64) -> bool {
        let Some(transition) = &self.transition else {
            return false;
        };
        let t = if self.reduced_motion.get() {
            1.
        } else {
            ((now - transition.start) / DURATION).clamp(0., 1.) as f32
        };
        let eased = t * t * (3. - 2. * t);
        if let Some(path) = &transition.primary {
            path.apply(&mut self.world.camera, eased);
        }
        if let (Some(path), Some(graph)) = (&transition.linked, &mut self.graph) {
            path.apply(&mut graph.get_mut().camera, eased);
        }
        if t >= 1. {
            self.transition = None;
        }
        true
    }
}
