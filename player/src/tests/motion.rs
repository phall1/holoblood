//! Keyframe sampling: the cases HoloRune's `motion.rs` pins, then a check against a plain scan.
use super::Dice;
use crate::json::{Given, decode};
use crate::motion::{CameraKey, Ease, Key, Pose, sample};
use crate::values::{Rgb, Xyz};
use crate::world::{Camera, Entity};
use glam::Vec3;

fn entity(json: &str) -> Entity {
    decode(json.as_bytes()).unwrap()
}

#[test]
fn sparse_keys_hold_step_and_switch_at_exact_times() {
    let e = entity(
        r##"{"kind":"node","data":{"keyframes":[
          {"time":-1,"size":2,"color":"#FF0000","ease":"step"},
          {"time":0,"position":[0,0,0],"ease":"in"},
          {"time":1,"size":9,"color":"#0000ff"},
          {"time":2,"position":[4,8,12]}
        ]}}"##,
    );
    for (time, size, x) in [(3.0, 9.0, 4.0), (-2.0, 2.0, 0.0), (1.0, 9.0, 1.0), (0.0, 2.0, 0.0)] {
        let color = Rgb::parse(if time < 1.0 { "#ff0000" } else { "#0000ff" });
        assert_eq!(e.pose(time), Pose { position: Xyz { x, y: 2.0 * x, z: 3.0 * x }, size, color });
    }
}

#[test]
fn the_departing_key_sets_the_ease() {
    for (ease, yaw) in [("linear", 16.0), ("smooth", 10.0), ("in", 4.0), ("out", 28.0), ("step", 0.0)] {
        let keys = format!(r#"[{{"time":0,"yaw":0,"ease":"{ease}"}},{{"time":4,"yaw":64}}]"#);
        let keys: Vec<CameraKey> = decode(keys.as_bytes()).unwrap();
        assert_eq!(Camera::default().follow(&keys, 1.0).yaw, yaw, "{ease}");
    }
}

#[test]
fn a_track_leaves_what_it_never_keys_alone() {
    let e = entity(
        r##"{"kind":"mesh","position":[1,2,3],"color":"#102030","size":5,"data":{"keyframes":[{"time":0,"size":7}]}}"##,
    );
    let position = Xyz { x: 1.0, y: 2.0, z: 3.0 };
    assert_eq!(e.pose(9.0), Pose { position, size: 7.0, color: Rgb::parse("#102030") });
}

#[test]
fn colours_mix_per_channel_and_round_to_nearest() {
    let e =
        entity(r##"{"kind":"path","data":{"keyframes":[{"time":0,"color":"#000a64"},{"time":2,"color":"#ff0b00"}]}}"##);
    assert_eq!(e.pose(1.0).color, Rgb::parse("#800b32"));
}

#[test]
fn a_morph_mixes_every_vertex() {
    let e = entity(
        r#"{"kind":"path","data":{"points":[[9,9,9],[9,9,9]],"keyframes":[
          {"time":0,"points":[[0,0,0],[2,4,6]]},{"time":2,"points":[[2,2,2],[4,8,2]]}]}}"#,
    );
    let points: Vec<Vec3> = e.data().unwrap().shape(1.0).points().collect();
    assert_eq!(points, [Vec3::ONE, Vec3::new(3.0, 6.0, 4.0)]);
}

/// `size` at `time` by walking every key, with no search and no shared code but the easing.
fn scan(keys: &[Key], time: f64) -> Option<f64> {
    let mut before: Option<(&Key, f64)> = None;
    for key in keys {
        let Some(size) = key.size.0 else { continue };
        if key.time > time {
            let Some((from, held)) = before else { return Some(size) };
            let t = from.ease.at((time - from.time) / (key.time - from.time));
            return Some(held * (1.0 - t) + size * t);
        }
        before = Some((key, size));
    }
    before.map(|(_, held)| held)
}

#[test]
fn sampling_agrees_with_a_plain_scan_on_any_sparse_track() {
    let mut dice = Dice(1);
    for _ in 0..2000 {
        let mut time = 0.0;
        let keys: Vec<Key> = (0..dice.roll(1, 12))
            .map(|_| {
                time += dice.roll(1, 40) as f64 / 8.0;
                let ease = [Ease::Linear, Ease::Smooth, Ease::In, Ease::Out, Ease::Step][dice.roll(0, 4) as usize];
                let size = (dice.roll(0, 1) == 1).then(|| dice.roll(0, 100) as f64);
                Key { time, ease, position: Given(None), size: Given(size), color: Given(None), points: Given(None) }
            })
            .collect();
        let at = dice.roll(0, (time * 16.0) as u64 + 8) as f64 / 16.0;
        assert_eq!(sample(&keys, at, |k| k.size.0), scan(&keys, at));
    }
}
