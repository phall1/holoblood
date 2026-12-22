//! Native, read-only session viewer. Controls affect this window only.
use crate::{
    density::Cell,
    gpu::Painter,
    model::{Camera, World},
    scene::{self, Scene},
    store::Store,
};
use anyhow::{Context, Result};
use rune::{App, AppSpec, Compositor, Drag, Frame, Key, KeyEvent, Phase, Tx};
use std::{
    cell::RefCell,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    time::Duration,
};

mod clock;
mod filter;
mod focus;
mod overview;
#[cfg(test)]
mod tests;
mod ui;
mod views;

const STAGE: u32 = 1;
const GRAPH: u32 = 2;
const GLOBE_RADIUS: f32 = 1.;
const MIN_ALTITUDE: f32 = 0.004;
const REFRESH: Duration = Duration::from_millis(250);

pub fn run(root: PathBuf, name: String) -> Result<()> {
    open(root, name, false)
}

pub fn run_linked(root: PathBuf, name: String) -> Result<()> {
    open(root, name, true)
}

fn open(root: PathBuf, name: String, linked: bool) -> Result<()> {
    let store = Store::new(root);
    let world = store.load(&name)?;
    let (_lifetime, stop) = mpsc::channel();
    let updates = watch(store, name.clone(), stop)?;
    app(Room::new(name, world, updates).with_layout(linked)?)
        .try_run()
        .map_err(anyhow::Error::msg)
}

/// Draw the same window at the stored simulation time, without opening a
/// display or watching later commits while the snapshot renders.
pub fn capture(root: PathBuf, name: String, file: PathBuf) -> Result<()> {
    snapshot(root, name, file, false)
}

pub fn capture_linked(root: PathBuf, name: String, file: PathBuf) -> Result<()> {
    snapshot(root, name, file, true)
}

fn snapshot(root: PathBuf, name: String, file: PathBuf, linked: bool) -> Result<()> {
    let world = Store::new(root).load(&name)?;
    let path = file.to_str().context("Rune needs a UTF-8 capture path")?;
    let (_sender, updates) = mpsc::channel();
    app(Room::new(name, world, updates).with_layout(linked)?)
        .args(["--snap".into(), path.into(), "--at".into(), "0".into()])
        .try_run()
        .map_err(anyhow::Error::msg)
}

fn app(room: Room) -> App<Room> {
    let spec = AppSpec {
        min_size: Some((920., 600.)),
        poll: Some(poll),
        on_key: Some(key),
        ..AppSpec::new(
            "Holorune",
            (1280., 800.),
            || unreachable!("App::init supplies the loaded session"),
            ui::view,
        )
    };
    App::new(spec)
        .args([])
        .init(move || room)
        .tab_visits_controls(true)
        .srgb_blend(false)
        .compositor(Viewer::default())
}

// Store::load can wait for a writer's lock. Keep that and JSON decoding off the
// display thread. One pending snapshot bounds memory even for a hidden window.
fn watch(store: Store, name: String, stop: Receiver<()>) -> Result<Receiver<Result<World>>> {
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("session reader".into())
        .spawn(move || {
            let mut cursor = crate::store::Cursor::default();
            while stop.recv_timeout(REFRESH) == Err(mpsc::RecvTimeoutError::Timeout) {
                let Some(update) = cursor.read(&store, &name).transpose() else {
                    continue;
                };
                if update.is_err() {
                    cursor = crate::store::Cursor::default();
                }
                if send.send(update).is_err() {
                    break;
                }
            }
        })?;
    Ok(receive)
}

struct Projection {
    scene: Scene,
    sampled: bool,
    size: [u32; 2],
    scale: f32,
}

impl Projection {
    fn contains(&self, x: f32, y: f32) -> bool {
        (0.0..self.size[0] as f32).contains(&(x * self.scale))
            && (0.0..self.size[1] as f32).contains(&(y * self.scale))
    }

    fn pick_cell(&self, x: f32, y: f32) -> Option<Cell> {
        self.scene
            .density
            .as_ref()?
            .pick(x * self.scale, y * self.scale)
    }

    fn pick(&self, x: f32, y: f32, world: &World) -> Option<String> {
        self.scene
            .points
            .iter()
            .rev()
            .map(|(id, px, py)| (id, (px / self.scale - x).hypot(py / self.scale - y)))
            .filter(|(_, distance)| *distance <= 16.)
            // A shell, ring or path origin often lies at the globe center.
            // Only visible markers get first refusal over the density map.
            .filter(|(id, _)| {
                self.scene.density.is_none()
                    || world
                        .entities
                        .get(*id)
                        .is_some_and(|e| matches!(e.kind.as_str(), "node" | "track" | "panel"))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id.clone())
    }
}

#[derive(Default)]
struct Viewer {
    painters: [Option<(wgpu::TextureFormat, Painter)>; 2],
}

impl Compositor<Room> for Viewer {
    fn render(&mut self, frame: &mut Frame<'_, Room>) {
        let clear = frame.rt.clear_color();
        let room = &mut frame.rt.state;
        let panes = [room.projection.get_mut(), room.graph_projection.get_mut()];
        for (slot, pane) in self.painters.iter_mut().zip(panes) {
            let Some(projection) = pane else {
                *slot = None;
                continue;
            };
            let [w, h] = projection.size;
            if slot
                .as_ref()
                .is_none_or(|(format, _)| *format != frame.format)
            {
                *slot = Some((frame.format, Painter::new(frame.device, frame.format)));
            }
            slot.as_mut().unwrap().1.prepare(
                frame.device,
                frame.queue,
                frame.encoder,
                &projection.scene,
                w,
                h,
            );
        }
        frame.ui.prepare(
            frame.device,
            frame.queue,
            &mut frame.rt.text.atlas,
            &frame.rt.instances,
            frame.size,
        );
        frame
            .ui
            .draw_with(frame.encoder, frame.target, clear, &mut |pass, site| {
                if matches!(site.mark, STAGE | GRAPH) {
                    let (_, painter) = self.painters[usize::from(site.mark == GRAPH)]
                        .as_ref()
                        .unwrap();
                    let [x, y, w, h] = site.instance.rect;
                    painter.draw(
                        pass,
                        [x - site.origin[0], y - site.origin[1], w, h],
                        site.size,
                    );
                }
            });
    }
}

// Keep only the small remote control values for three-way updates. An entity
// change should never reset a local orbit, pause, or inspection.
struct Controls {
    camera: Camera,
    selected: Option<String>,
    view: String,
    time: f64,
    speed: f64,
}

impl From<&World> for Controls {
    fn from(world: &World) -> Self {
        Self {
            camera: world.camera.clone(),
            selected: world.selected.clone(),
            view: world.view.clone(),
            time: world.time,
            speed: world.speed,
        }
    }
}

struct Room {
    name: String,
    world: World,
    remote: Controls,
    meridian: Option<World>,
    home: Camera,
    view_error: bool,
    samples: Option<(f64, f64)>,
    clock: clock::Basis,
    updates: Receiver<Result<World>>,
    stale: bool,
    last_tick: Option<f64>,
    transition: Option<focus::Transition>,
    reduced_motion: std::cell::Cell<bool>,
    resume: f64,
    orbit: Option<[f32; 2]>,
    cell: Option<Cell>,
    labels: bool,
    chrome: bool,
    inspector: bool,
    search: rune::TextEdit,
    kinds: Vec<(String, usize)>,
    matches: RefCell<filter::Matches>,
    related: bool,
    page: usize,
    projection: RefCell<Option<Projection>>,
    graph_projection: RefCell<Option<Projection>>,
    graph: Option<RefCell<World>>,
    graph_home: Camera,
    graph_active: bool,
}

impl Room {
    fn new(name: String, mut world: World, updates: Receiver<Result<World>>) -> Self {
        constrain_camera(&mut world);
        Self {
            name,
            remote: Controls::from(&world),
            meridian: views::snapshot(&world),
            home: world.camera.clone(),
            view_error: false,
            samples: views::sample_range(&world),
            clock: clock::Basis::timeline(&world),
            kinds: filter::kinds(&world),
            world,
            updates,
            stale: false,
            last_tick: None,
            transition: None,
            reduced_motion: Default::default(),
            resume: 1.,
            orbit: None,
            cell: None,
            labels: true,
            chrome: true,
            inspector: true,
            search: Default::default(),
            matches: Default::default(),
            related: false,
            page: 0,
            projection: RefCell::default(),
            graph_projection: RefCell::default(),
            graph: None,
            graph_home: Camera::default(),
            graph_active: false,
        }
    }

    fn merge(&mut self, next: World) {
        self.transition = None;
        let linked = self.graph.take();
        self.merge_world(next);
        if let Some(graph) = linked {
            let camera = graph.into_inner().camera;
            let moved = camera != self.graph_home;
            if self.link().is_ok() {
                if moved {
                    self.graph.as_mut().unwrap().get_mut().camera = camera;
                }
            } else {
                self.unlink();
                self.view_error = true;
            }
        }
    }

    fn merge_world(&mut self, mut next: World) {
        constrain_camera(&mut next);
        let old = std::mem::replace(&mut self.remote, Controls::from(&next));
        let same_session_view =
            old.view == self.remote.view && self.meridian.is_some() == views::is_meridian(&next);
        self.meridian = views::snapshot(&next);
        self.view_error = false;
        let mut next = if same_session_view {
            self.refresh_view(next)
        } else {
            next
        };
        self.home = next.camera.clone();
        self.samples = views::sample_range(&next);
        self.kinds = filter::kinds(&next);
        if same_session_view && !self.view_error {
            self.keep_controls(&old, &mut next);
        } else {
            self.orbit = None;
        }
        if old.time == self.remote.time {
            next.time = self.world.time;
        }
        self.clock = clock::Basis::timeline(&next);
        if old.speed == self.remote.speed {
            next.speed = self.world.speed;
        }
        self.cell = match (&next.density, self.cell, &next.selected) {
            (Some(layer), Some(cell), None) if self.world.view == next.view => {
                Some(layer.grid.cell(cell.lon, cell.lat))
            }
            _ => None,
        };
        constrain_camera(&mut next);
        let changed = self.world.selected != next.selected;
        self.world = next;
        if changed {
            self.check_filter();
        }
    }

    fn keep_controls(&mut self, old: &Controls, next: &mut World) {
        if old.camera == self.remote.camera {
            next.camera = self.world.camera.clone();
        } else {
            next.camera.clone_from(&self.remote.camera);
            self.home.clone_from(&self.remote.camera);
            self.orbit = None;
        }
        let selection = if old.selected == self.remote.selected {
            &self.world.selected
        } else {
            &self.remote.selected
        };
        next.selected = selection
            .clone()
            .filter(|id| next.entities.contains_key(id));
    }

    fn sync(&mut self) -> bool {
        let result = match self.updates.try_recv() {
            Ok(update) => update,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                return !std::mem::replace(&mut self.stale, true);
            }
        };
        let changed = self.stale != result.is_err();
        self.stale = result.is_err();
        if let Ok(next) = result
            && next.revision != self.world.revision
        {
            self.merge(next);
            return true;
        }
        changed
    }

    fn toggle(&mut self) {
        if self.world.speed == 0. {
            self.world.speed = self.resume;
        } else {
            self.resume = self.world.speed;
            self.world.speed = 0.;
        }
        self.last_tick = None;
    }

    fn zoom(&mut self, amount: f32) {
        self.transition = None;
        let globe = !self.graph_active && overview::globe_camera(&self.world);
        let camera = self.active_camera();
        camera.distance = zoom_distance(camera.distance, amount, globe);
    }

    fn reset_camera(&mut self) {
        self.transition = None;
        if self.graph_active {
            *self.active_camera() = self.graph_home.clone();
            return;
        }
        self.world.camera.clone_from(&self.home);
        constrain_camera(&mut self.world);
    }

    fn reverse(&mut self) {
        if self.world.speed == 0. {
            self.world.speed = -self.resume.abs();
        } else {
            self.world.speed = -self.world.speed;
        }
        self.last_tick = None;
    }

    fn scrub(&mut self, d: &mut Drag, tx: &mut Tx) {
        self.transition = None;
        let Some((start, end)) = self.samples else {
            return;
        };
        if self.world.speed != 0. {
            self.toggle();
        }
        let f = f64::from((d.x / d.w.max(1.)).clamp(0., 1.));
        self.world.time = start * (1. - f) + end * f;
        tx.instant();
    }

    fn set_selection(&mut self, id: Option<String>) {
        self.transition = None;
        self.world.selected = id;
        self.cell = None;
        self.check_filter();
    }

    fn select(&mut self, id: Option<String>) {
        self.set_selection(id);
        self.reveal_selection();
    }

    fn check_filter(&mut self) {
        if self.related {
            self.related = self.world.selected.is_some();
            self.page = 0;
        }
    }

    fn inspect(&mut self, x: f32, y: f32) {
        let projection = if self.graph_active {
            &mut self.graph_projection
        } else {
            &mut self.projection
        };
        let Some(projection) = projection.get_mut().as_ref().filter(|p| p.contains(x, y)) else {
            return;
        };
        let selected = projection.pick(x, y, &self.world);
        let cell = if selected.is_none() {
            projection.pick_cell(x, y)
        } else {
            None
        };
        self.select(selected);
        self.cell = cell;
    }

    fn drag(&mut self, d: &mut Drag, tx: &mut Tx) {
        self.transition = None;
        tx.instant();
        let globe = !self.graph_active && overview::globe_camera(&self.world);
        if d.phase == Phase::Down {
            let camera = self.active_camera();
            self.orbit = Some([camera.yaw, camera.pitch]);
            return;
        }
        let Some([yaw, pitch]) = self.orbit else {
            return;
        };
        if d.phase == Phase::Up {
            self.orbit = None;
        }
        let camera = self.active_camera();
        if d.cancelled() || d.dx.hypot(d.dy) < 4. {
            camera.yaw = yaw;
            camera.pitch = pitch;
            if d.phase == Phase::Up && !d.cancelled() {
                self.inspect(d.x, d.y);
            }
            return;
        }
        let rate = if globe {
            // Match surface motion at the screen center to the pointer.
            ((camera.distance - GLOBE_RADIUS) / (1.225 * d.w.min(d.h).max(1.))).min(0.008)
        } else {
            0.008
        };
        camera.yaw = yaw - d.dx * rate;
        camera.pitch = (pitch + d.dy * rate).clamp(-1.54, 1.54);
    }
}

fn constrain_camera(world: &mut World) {
    if overview::globe_camera(world) {
        world.camera.distance = world.camera.distance.max(GLOBE_RADIUS + MIN_ALTITUDE);
    }
}

fn zoom_distance(distance: f32, amount: f32, globe: bool) -> f32 {
    let (radius, minimum) = if globe {
        (GLOBE_RADIUS, MIN_ALTITUDE)
    } else {
        (0., 0.01)
    };
    let altitude = (distance - radius).max(minimum);
    radius + (altitude * amount.exp()).clamp(minimum, 1e7 - radius)
}

fn poll(s: &mut Room, t: f64, tx: &mut Tx) -> bool {
    let elapsed = t - s.last_tick.replace(t).unwrap_or(t);
    let playing = s.world.speed != 0.;
    s.world.time += elapsed * s.world.speed;
    let changed = s.sync();
    let moving = s.advance_focus(t);
    tx.wake_after(if s.world.speed == 0. && s.transition.is_none() {
        REFRESH
    } else {
        Duration::ZERO
    });
    tx.instant();
    changed || playing || moving
}

fn key(s: &mut Room, event: &KeyEvent, tx: &mut Tx) -> bool {
    s.transition = None;
    if tx.text_focused() {
        return false;
    }
    match &event.key {
        Key::Escape if !s.chrome => s.chrome = true,
        Key::Escape => s.select(None),
        Key::Left => s.world.time -= 1.,
        Key::Right => s.world.time += 1.,
        _ => return shortcut(s, event, tx),
    }
    true
}

fn shortcut(s: &mut Room, event: &KeyEvent, tx: &mut Tx) -> bool {
    match &event.key {
        Key::Text(k) if k == " " => s.toggle(),
        Key::Text(k) if k == "r" => s.reset_camera(),
        Key::Text(k) if k == "l" => s.toggle_linked(),
        Key::Text(k) if k == "i" => s.inspector = !s.inspector,
        Key::Text(k) if k == "h" => s.chrome = !s.chrome,
        Key::Text(k) if k == "f" => s.focus_selection(tx),
        Key::Text(k) if k == "/" => {
            s.chrome = true;
            s.inspector = true;
            tx.focus("search", true);
        }
        _ => return false,
    }
    true
}
