//! An open world: its clock, its camera, and the frame they make together.
use crate::motion::Keyed;
use crate::scene::{Canvas, Lens, Viewport};
use crate::world::{Camera, Entity, Style, World};

/// The stretch of time the slider covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: f64,
    pub end: f64,
}

pub struct Player {
    /// In file order.
    pub entities: Vec<Entity>,
    pub style: Style,
    pub span: Span,
    pub time: f64,
    pub playing: bool,
    pub canvas: Canvas,
    /// Whether the file asks for something this player leaves out.
    pub partial: bool,
    /// The file's own camera, and what the viewer has done to it since.
    home: Camera,
    nudge: Nudge,
    /// World seconds per second while playing; never zero.
    speed: f64,
}

/// The viewer's turns and zoom, kept apart from the file's camera so they last while it moves.
#[derive(Clone, Copy, PartialEq)]
struct Nudge {
    yaw: f64,
    pitch: f64,
    zoom: f64,
}

const STILL: Nudge = Nudge { yaw: 0.0, pitch: 0.0, zoom: 1.0 };

impl Span {
    /// From the first key to the last. Every value holds outside its keys, so a file's own time
    /// only adds a lead-in or a tail: kept, unless it is longer than the motion itself. Then it is
    /// a plain default beside real timestamps, and would leave the slider all but empty.
    fn of(entities: &[Entity], time: f64) -> Span {
        let none = Span { start: f64::INFINITY, end: f64::NEG_INFINITY };
        let keys = entities.iter().fold(none, Span::cover);
        if keys.start > keys.end {
            return Span { start: time, end: time };
        }
        let whole = Span { start: keys.start.min(time), end: keys.end.max(time) };
        let length = keys.end - keys.start;
        if whole.end - whole.start > 2.0 * length { keys } else { whole }
    }

    fn cover(self, e: &Entity) -> Span {
        let Some(data) = e.data() else { return self };
        self.track(data.keyframes.0.as_deref()).track(data.camera_keyframes.0.as_deref())
    }

    fn track<K: Keyed>(self, keys: Option<&[K]>) -> Span {
        let Some([first, .., last] | [first @ last]) = keys else { return self };
        Span { start: self.start.min(first.time()), end: self.end.max(last.time()) }
    }

    /// Not `f64::clamp`: its panic message would link 20 KB of float formatting.
    fn clamp(self, time: f64) -> f64 {
        time.max(self.start).min(self.end)
    }
}

impl Player {
    pub fn open(src: &[u8]) -> Result<Player, String> {
        let world = World::read(src)?;
        let partial = world.is_partial();
        let World { entities, style, time, speed, camera, .. } = world;
        let entities: Vec<Entity> = entities.0.into_iter().map(|(_, entity)| entity).collect();
        let span = Span::of(&entities, time);
        Ok(Player {
            entities,
            style,
            span,
            time: span.clamp(time),
            playing: speed != 0.0 && span.end > span.start,
            canvas: Canvas::default(),
            partial,
            home: camera,
            nudge: STILL,
            speed: if speed == 0.0 { 1.0 } else { speed },
        })
    }

    /// Moves the clock by `seconds` of the viewer's time and stops it at either end.
    pub fn advance(&mut self, seconds: f64) {
        if !self.playing {
            return;
        }
        self.time = self.span.clamp(self.time + seconds * self.speed);
        self.playing = self.time != self.finish();
    }

    /// Pauses at `time`, or at the nearest end.
    pub fn seek(&mut self, time: f64) {
        self.time = self.span.clamp(time);
        self.playing = false;
    }

    /// Pauses, or plays on; from the end it plays again from the other end.
    pub fn toggle(&mut self) {
        let still = self.span.start == self.span.end;
        if !self.playing && !still && self.time == self.finish() {
            self.time = if self.speed > 0.0 { self.span.start } else { self.span.end };
        }
        self.playing = !self.playing && !still;
    }

    fn finish(&self) -> f64 {
        if self.speed > 0.0 { self.span.end } else { self.span.start }
    }

    /// Turns the camera by a drag in CSS pixels.
    pub fn orbit(&mut self, dx: f64, dy: f64) {
        let pitch = self.directed().pitch;
        self.nudge.yaw -= dx * 0.008;
        self.nudge.pitch = (pitch + self.nudge.pitch + dy * 0.008).clamp(-1.54, 1.54) - pitch;
    }

    /// Multiplies the camera distance by `e^amount`.
    pub fn zoom(&mut self, amount: f64) {
        let distance = self.directed().distance;
        self.nudge.zoom = (distance * self.nudge.zoom * amount.exp()).clamp(0.01, 1e7) / distance;
    }

    pub fn reset(&mut self) {
        self.nudge = STILL;
    }

    /// The file's camera now. A directing panel overrides what it has keys for, hidden or not.
    fn directed(&self) -> Camera {
        let track = self.entities.iter().find_map(|e| e.data()?.camera_keyframes.0.as_deref());
        track.map_or(self.home, |keys| self.home.follow(keys, self.time))
    }

    /// The camera now, as the viewer has turned it.
    pub fn camera_now(&self) -> Camera {
        let file = self.directed();
        if self.nudge == STILL {
            return file;
        }
        // The nearly vertical limit is for a viewer's turn: a file may look straight down.
        let turned = (file.pitch + self.nudge.pitch).clamp(-1.54, 1.54);
        Camera {
            yaw: file.yaw + self.nudge.yaw,
            pitch: if self.nudge.pitch == 0.0 { file.pitch } else { turned },
            distance: (file.distance * self.nudge.zoom).clamp(0.01, 1e7),
            target: file.target,
        }
    }

    pub fn draw(&mut self, view: Viewport) {
        let lens = Lens::new(self.camera_now(), view);
        self.canvas.draw(&self.entities, self.style.ink, &lens, self.time);
    }
}
