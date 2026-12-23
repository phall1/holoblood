//! Keyframes: what a track says at one moment.
//!
//! Keys are sparse. Each property has its own neighbours on the same track, holds its first and
//! last value outside its own keys, and eases by the key it departs from.
use crate::json::{Given, names, record};
use crate::values::{Rgb, Xyz};
use crate::world::{Camera, Data, Entity, angle, camera_distance, size_in_range};
use glam::Vec3;

names! {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Ease { Linear = "linear", Smooth = "smooth", In = "in", Out = "out", Step = "step", }
}

record! {
    pub struct Key: refuse {
        pub time: f64,
        pub ease: Ease = Ease::Linear,
        pub position: Given<Xyz> = Given(None),
        pub size: Given<f64> = Given(None),
        pub color: Given<Rgb> = Given(None),
        pub points: Given<Vec<Xyz>> = Given(None),
    }
}

record! {
    pub struct CameraKey: refuse {
        pub time: f64,
        pub ease: Ease = Ease::Linear,
        pub yaw: Given<f64> = Given(None),
        pub pitch: Given<f64> = Given(None),
        pub distance: Given<f64> = Given(None),
        pub target: Given<Xyz> = Given(None),
    }
}

/// A key on any track.
pub trait Keyed {
    fn time(&self) -> f64;
    fn ease(&self) -> Ease;
    /// At least one property, each within range.
    fn is_valid(&self) -> bool;
}

impl Keyed for Key {
    fn time(&self) -> f64 {
        self.time
    }
    fn ease(&self) -> Ease {
        self.ease
    }
    fn is_valid(&self) -> bool {
        let any =
            self.position.0.is_some() || self.size.0.is_some() || self.color.0.is_some() || self.points.0.is_some();
        any && self.size.0.is_none_or(size_in_range)
    }
}

impl Keyed for CameraKey {
    fn time(&self) -> f64 {
        self.time
    }
    fn ease(&self) -> Ease {
        self.ease
    }
    fn is_valid(&self) -> bool {
        let any =
            self.yaw.0.is_some() || self.pitch.0.is_some() || self.distance.0.is_some() || self.target.0.is_some();
        let turned = self.yaw.0.is_none_or(angle) && self.pitch.0.is_none_or(angle);
        any && turned && self.distance.0.is_none_or(camera_distance)
    }
}

/// A value that can sit between two keys.
pub trait Tween: Copy {
    fn mix(self, to: Self, t: f64) -> Self;
}

impl Tween for f64 {
    fn mix(self, to: f64, t: f64) -> f64 {
        self * (1.0 - t) + to * t
    }
}

impl Tween for Xyz {
    fn mix(self, to: Xyz, t: f64) -> Xyz {
        Xyz { x: self.x.mix(to.x, t), y: self.y.mix(to.y, t), z: self.z.mix(to.z, t) }
    }
}

impl Tween for Rgb {
    fn mix(self, to: Rgb, t: f64) -> Rgb {
        Rgb(std::array::from_fn(|i| f64::from(self.0[i]).mix(f64::from(to.0[i]), t).round() as u8))
    }
}

impl Ease {
    pub fn at(self, t: f64) -> f64 {
        match self {
            Ease::Linear => t,
            Ease::Smooth => t * t * (3.0 - 2.0 * t),
            Ease::In => t * t,
            Ease::Out => t * (2.0 - t),
            Ease::Step => 0.0,
        }
    }
}

/// The two keys around a moment and how far between them it is, already eased.
struct Segment<'a, K> {
    from: &'a K,
    to: &'a K,
    t: f64,
}

/// The keys around `time` among those `has` accepts, or `None` when it accepts none.
fn segment<K: Keyed>(keys: &[K], time: f64, has: impl Fn(&K) -> bool) -> Option<Segment<'_, K>> {
    let (past, future) = keys.split_at(keys.partition_point(|k| k.time() <= time));
    let before = past.iter().rfind(|k| has(k));
    let after = future.iter().find(|k| has(k));
    match (before, after) {
        (None, None) => None,
        (Some(only), None) | (None, Some(only)) => Some(Segment { from: only, to: only, t: 0.0 }),
        (Some(from), Some(to)) => {
            let t = (time - from.time()) / (to.time() - from.time());
            Some(Segment { from, to, t: from.ease().at(t) })
        }
    }
}

/// One property of a track at `time`, or `None` when no key sets it.
pub fn sample<K: Keyed, V: Tween>(keys: &[K], time: f64, get: impl Fn(&K) -> Option<V>) -> Option<V> {
    let s = segment(keys, time, |k| get(k).is_some())?;
    Some(get(s.from)?.mix(get(s.to)?, s.t))
}

/// Where an entity is and how it looks at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Xyz,
    pub size: f64,
    pub color: Option<Rgb>,
}

impl Entity {
    pub fn pose(&self, time: f64) -> Pose {
        let keys = self.data().and_then(|d| d.keyframes.0.as_deref()).unwrap_or_default();
        Pose {
            position: sample(keys, time, |k| k.position.0).unwrap_or(self.position),
            size: sample(keys, time, |k| k.size.0).unwrap_or(self.size),
            color: sample(keys, time, |k| k.color.0).or_else(|| Rgb::parse(&self.color)),
        }
    }
}

impl Camera {
    /// This camera with every property its track sets replaced by the track's value at `time`.
    pub fn follow(self, keys: &[CameraKey], time: f64) -> Camera {
        Camera {
            yaw: sample(keys, time, |k| k.yaw.0).unwrap_or(self.yaw),
            pitch: sample(keys, time, |k| k.pitch.0).unwrap_or(self.pitch),
            distance: sample(keys, time, |k| k.distance.0).unwrap_or(self.distance),
            target: sample(keys, time, |k| k.target.0).unwrap_or(self.target),
        }
    }
}

/// An entity's vertices at one moment, mixed on read from the two shapes around it.
#[derive(Clone, Copy)]
pub struct Shape<'a> {
    from: &'a [Xyz],
    to: &'a [Xyz],
    t: f64,
}

impl<'a> Shape<'a> {
    pub fn points(self) -> impl Iterator<Item = Vec3> + 'a {
        self.from.iter().zip(self.to).map(move |(a, b)| a.mix(*b, self.t).vec3())
    }

    pub fn faces(self) -> impl Iterator<Item = [Vec3; 3]> + 'a {
        let (from, to) = (self.from.as_chunks::<3>().0, self.to.as_chunks::<3>().0);
        from.iter().zip(to).map(move |(a, b)| std::array::from_fn(|i| a[i].mix(b[i], self.t).vec3()))
    }
}

impl Data {
    pub fn shape(&self, time: f64) -> Shape<'_> {
        let keys = self.keyframes.0.as_deref().unwrap_or_default();
        let morph = segment(keys, time, |k| k.points.0.is_some());
        let morph = morph
            .and_then(|s| Some(Shape { from: s.from.points.0.as_deref()?, to: s.to.points.0.as_deref()?, t: s.t }));
        morph.unwrap_or(Shape { from: self.points(), to: self.points(), t: 0.0 })
    }
}
