//! The `holorune.world/1` file: its shape, and the rules a file must meet to be played.
use crate::json::{self, Given, Json, Loose, Members, Reader, Skipped, names, record};
use crate::motion::{CameraKey, Key, Keyed};
use crate::values::{Rgb, Xyz};
use std::collections::BTreeSet;

pub const FORMAT: &str = "holorune.world/1";
/// Largest coordinate, in either direction.
pub const REACH: f64 = 1e7;
/// Limit over the whole world for vertices plus links, and again for keys plus morph targets.
pub const MAX_ELEMENTS: usize = 500_000;

record! {
    struct File: refuse {
        format: String,
        world: World,
    }
}

record! {
    #[expect(dead_code, reason = "some keys are only checked for type")]
    pub struct World: refuse {
        pub style: Style = Style::default(),
        /// This player draws no density layer, so anything but `null` is refused.
        density: Option<Skipped> = None,
        revision: u64 = 0,
        pub entities: Members<Entity> = Members(Vec::new()),
        pub camera: Camera = Camera::default(),
        pub time: f64 = 0.0,
        pub speed: f64 = 0.0,
        selected: Option<String> = None,
        view: String = String::new(),
    }
}

names! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Status {
        None = "",
        Observed = "observed",
        Simulated = "simulated",
        Inferred = "inferred",
        Predicted = "predicted",
    }
}

record! {
    #[derive(Clone, Copy)]
    #[expect(dead_code, reason = "some keys are only checked for type")]
    pub struct Style: refuse {
        paper: bool = false,
        pub background: Rgb = Rgb([0x18, 0x1a, 0x1d]),
        accent: Rgb = Rgb([0xff, 0x99, 0x55]),
        pub ink: Rgb = Rgb([0xb5, 0xd9, 0xc2]),
        bloom: f64 = 0.0,
        marker_scale: f64 = 1.0,
        graticule: bool = false,
        motion: bool = false,
    }
}

record! {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Camera: refuse {
        pub yaw: f64 = 0.0,
        pub pitch: f64 = 0.18,
        pub distance: f64 = 4.0,
        pub target: Xyz = Xyz::default(),
    }
}

names! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        Globe = "globe",
        Node = "node",
        Ring = "ring",
        Particles = "particles",
        Surface = "surface",
        Path = "path",
        Mesh = "mesh",
        Panel = "panel",
        Track = "track",
        Grid = "grid",
    }
}

impl Kind {
    /// Kinds the field view leaves out.
    fn is_geographic(self) -> bool {
        matches!(self, Kind::Globe | Kind::Ring | Kind::Particles)
    }
}

record! {
    #[expect(dead_code, reason = "some keys are only checked for type")]
    pub struct Entity: refuse {
        pub kind: Kind,
        pub label: String = String::new(),
        pub position: Xyz = Xyz::default(),
        pub color: String = String::new(),
        pub size: f64 = 0.0,
        links: Vec<String> = Vec::new(),
        source: String = String::new(),
        confidence: Option<f64> = None,
        observed_at: Option<f64> = None,
        status: Status = Status::None,
        pub hidden: bool = false,
        data: Body = Body(None),
    }
}

record! {
    /// The keys of `data` that change what this player draws. Others are free-form and skipped.
    pub struct Data: ignore {
        points: Loose<Vec<Xyz>> = Loose(Ok(Vec::new())),
        opacity: Loose<f64> = Loose(Err(None)),
        wireframe: Loose<bool> = Loose(Err(None)),
        missing: Loose<bool> = Loose(Err(None)),
        graph_only: Loose<bool> = Loose(Err(None)),
        properties: Loose<Properties> = Loose(Err(None)),
        pub keyframes: Given<Vec<Key>> = Given(None),
        pub camera_keyframes: Given<Vec<CameraKey>> = Given(None),
    }
}

record! {
    struct Properties: ignore {
        missing: Loose<bool> = Loose(Err(None)),
    }
}

/// An entity's `data`. Only an object holds anything this player reads.
struct Body(Option<Data>);

impl Json for Body {
    fn read(r: &mut Reader) -> json::Result<Self> {
        match r.next() {
            Some(b'{') => Data::read(r).map(|data| Body(Some(data))),
            _ => Skipped::read(r).map(|_| Body(None)),
        }
    }
}

impl Data {
    pub fn points(&self) -> &[Xyz] {
        self.points.ok().map(Vec::as_slice).unwrap_or_default()
    }

    pub fn opacity(&self) -> f32 {
        self.opacity.ok().map_or(1.0, |x| x.clamp(0.0, 1.0) as f32)
    }

    pub fn wireframe(&self) -> bool {
        self.wireframe.ok() == Some(&true)
    }

    /// Whether it names no place in the scene: a missing measurement, or part of the graph view.
    fn absent(&self) -> bool {
        let property = self.properties.ok().and_then(|p| p.missing.ok());
        [self.missing.ok(), self.graph_only.ok(), property].contains(&Some(&true))
    }
}

/// Fails with a formatted reason, for the person who opened the file, unless `ok`.
macro_rules! ensure {
    ($ok:expr, $($why:tt)+) => {
        if !$ok {
            return Err(format!($($why)+));
        }
    };
}

impl World {
    /// Checks what the types can't say and returns the world, ready to sample at any time.
    pub fn read(src: &[u8]) -> Result<World, String> {
        let File { format, world } =
            json::decode(src).map_err(|bad| format!("This is not a valid {FORMAT} file. {}.", bad.describe(src)))?;
        ensure!(format == FORMAT, "This player opens {FORMAT} files, not \"{format}\".");
        world.check()?;
        let (mut shape, mut motion) = (0, 0);
        let mut directed = false;
        for (id, entity) in &world.entities.0 {
            let seen = entity.shown() && !(world.view == "field" && entity.kind.is_geographic());
            shape += entity.check(id, seen, src)? + entity.links.len();
            motion += entity.check_motion(id)?;
            ensure!(shape <= MAX_ELEMENTS, "The world has more than {MAX_ELEMENTS} points and links.");
            ensure!(motion <= MAX_ELEMENTS, "The world has more than {MAX_ELEMENTS} keys and morph points.");
            if entity.data().is_some_and(|d| d.camera_keyframes.0.is_some()) {
                ensure!(!directed, "Only one panel can have camera_keyframes.");
                directed = true;
            }
        }
        ensure!(world.entities.0.len() <= 100_000, "The world has more than 100000 entities.");
        world.check_references()?;
        Ok(world)
    }

    /// Whether the file asks for links, glow or decorative motion, which this player leaves out.
    pub fn is_partial(&self) -> bool {
        let linked = self.entities.0.iter().any(|(_, e)| e.shown() && !e.links.is_empty());
        linked || self.style.bloom > 0.0 || self.style.motion
    }

    fn check_references(&self) -> Result<(), String> {
        let named: Vec<&String> = self.entities.0.iter().flat_map(|(_, e)| &e.links).chain(&self.selected).collect();
        if named.is_empty() {
            return Ok(());
        }
        let ids: BTreeSet<&String> = self.entities.0.iter().map(|(id, _)| id).collect();
        let lost = named.into_iter().find(|id| !ids.contains(id));
        lost.map_or(Ok(()), |id| Err(format!("The world links to or selects \"{id}\", which isn't in it.")))
    }

    fn check(&self) -> Result<(), String> {
        ensure!(
            (0.25..=4.0).contains(&self.style.marker_scale),
            "The style's marker_scale must be between 0.25 and 4."
        );
        ensure!((0.0..=1.0).contains(&self.style.bloom), "The style's bloom must be between 0 and 1.");
        ensure!(self.density.is_none(), "This player can't draw a density layer.");
        ensure!(self.view != "graph", "This player can't draw the graph view.");
        ensure!(matches!(&*self.view, "" | "atlas" | "field"), "Unknown view \"{}\".", self.view);
        ensure!(within(self.time, 1e13) && within(self.speed, 1e6), "The world's time or speed is out of range.");
        ensure!(angle(self.camera.yaw) && angle(self.camera.pitch), "The camera's yaw or pitch is out of range.");
        ensure!(camera_distance(self.camera.distance), "The camera distance must be between 0.01 and 1e7.");
        Ok(())
    }
}

impl Entity {
    /// Whether this belongs in the picture at all.
    pub fn shown(&self) -> bool {
        !self.hidden && self.data().is_none_or(|d| !d.absent())
    }

    pub fn data(&self) -> Option<&Data> {
        self.data.0.as_ref()
    }

    fn check_metadata(&self, id: &str) -> Result<(), String> {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"._:-".contains(&b);
        ensure!(
            (1..=96).contains(&id.len()) && id.bytes().all(plain),
            "\"{id}\" is not a valid id: use 1 to 96 letters, digits, `.`, `_`, `:` or `-`."
        );
        let sourced = self.status != Status::Observed || !self.source.trim().is_empty();
        ensure!(sourced, "\"{id}\" is marked observed but names no source.");
        let short = self.label.chars().count() <= 128 && self.source.len() <= 2048;
        ensure!(short, "\"{id}\": its label or source is too long.");
        let confident = self.confidence.is_none_or(|c| (0.0..=1.0).contains(&c));
        ensure!(confident, "\"{id}\": confidence must be between 0 and 1.");
        Ok(())
    }

    /// Whether this player can draw its kind.
    pub fn is_drawable(&self) -> bool {
        matches!(self.kind, Kind::Mesh | Kind::Path)
    }

    /// Checks one entity's shape and returns how many points it has.
    fn check(&self, id: &str, seen: bool, src: &[u8]) -> Result<usize, String> {
        self.check_metadata(id)?;
        let drawable = self.is_drawable();
        ensure!(drawable || !seen, "\"{id}\" has kind \"{}\"; this player draws only mesh and path.", self.kind.name());
        ensure!(self.color.is_empty() || Rgb::parse(&self.color).is_some(), "\"{id}\": color must be #rrggbb.");
        ensure!(size_in_range(self.size), "\"{id}\": size must be between 0 and 1e5.");
        if let (true, Some(Data { points: Loose(Err(Some(bad))), .. })) = (drawable, self.data()) {
            return Err(format!("\"{id}\": data.points is not a list of points. {}.", bad.describe(src)));
        }
        let points = self.data().map_or(0, |d| d.points().len());
        ensure!(!drawable || points > 0, "\"{id}\" has no data.points.");
        ensure!(
            self.kind != Kind::Mesh || points.is_multiple_of(3),
            "\"{id}\": a mesh needs three points per triangle."
        );
        Ok(if drawable { points } else { 0 })
    }

    /// Checks one entity's tracks and returns how many keys and morph points they hold.
    fn check_motion(&self, id: &str) -> Result<usize, String> {
        let Some(data) = self.data() else { return Ok(0) };
        let points = data.points().len();
        let mut total = 0;
        if let Some(keys) = &data.keyframes.0 {
            total += check_track(id, keys)?;
            for morph in keys.iter().filter_map(|k| k.points.0.as_ref()) {
                ensure!(self.is_drawable() && morph.len() == points, "\"{id}\": a morph must keep the vertex count.");
                total += points;
            }
        }
        if let Some(keys) = &data.camera_keyframes.0 {
            ensure!(self.kind == Kind::Panel, "\"{id}\": camera_keyframes need a panel.");
            total += check_track(id, keys)?;
        }
        Ok(total)
    }
}

fn check_track<K: Keyed>(id: &str, keys: &[K]) -> Result<usize, String> {
    ensure!(!keys.is_empty(), "\"{id}\" has an empty keyframe list.");
    let mut last = f64::NEG_INFINITY;
    for (i, key) in keys.iter().enumerate() {
        ensure!(within(key.time(), 1e13) && key.time() > last, "\"{id}\", key {i}: times must increase.");
        ensure!(key.is_valid(), "\"{id}\", key {i}: it needs at least one property, each within range.");
        last = key.time();
    }
    Ok(keys.len())
}

pub fn within(x: f64, limit: f64) -> bool {
    x.abs() <= limit
}

/// An angle the renderer's 32-bit numbers can hold.
pub fn angle(x: f64) -> bool {
    within(x, f64::from(f32::MAX))
}

pub fn size_in_range(x: f64) -> bool {
    (0.0..=1e5).contains(&x)
}

pub fn camera_distance(x: f64) -> bool {
    (0.01..=1e7).contains(&x)
}
