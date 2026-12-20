use crate::model::{Camera, Entity, World};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::borrow::Cow;

pub const GUIDE: &str = r##"Motion (seconds, sampled at world.time)
world.put("pulse", {kind:"node", data:{keyframes:[
  {time:0, position:[-1,0,0], size:3, color:"#20ddff", ease:"smooth"},
  {time:2, position:[1,0,0], size:9, color:"#ff8030"}
]}});
world.put("shot", {kind:"panel", hidden:true, data:{camera_keyframes:[
  {time:0, yaw:0, pitch:0.2, distance:4, target:[0,0,0]},
  {time:2, yaw:1, distance:3}
]}});
world.timeline({time:0, speed:1}); // pause: speed 0; reverse: speed -1
Use strictly increasing times. Each property holds its first and last value
outside its own keys. Omitted properties keep their base values if never keyed.
Outgoing ease: linear (default), smooth (smoothstep), in/out (quadratic), step.
Colors interpolate in #rrggbb channels. Camera angles are unwrapped radians.
Only one panel can direct the camera; hidden panels still direct it.
Mesh/path keys can include points with the same vertex order and count as
data.points. Remove the track field to restore the underlying values.
"##;

const ENTITY: &[&str] = &["position", "size", "color", "points"];
const CAMERA: &[&str] = &["yaw", "pitch", "distance", "target"];

fn rgb(value: &Value) -> Option<u32> {
    let hex = value.as_str()?.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn coordinate(v: &Value) -> bool {
    v.as_array().is_some_and(|a| {
        a.len() == 3 && a.iter().all(|x| x.as_f64().is_some_and(|n| n.abs() <= 1e7))
    })
}

fn check_points(e: &Entity, value: &Value) -> Result<usize> {
    ensure!(
        matches!(e.kind.as_str(), "mesh" | "path"),
        "points require a mesh or path"
    );
    let base = e.data["points"].as_array().context("missing base points")?;
    let rows = value.as_array().context("expected points array")?;
    ensure!(rows.len() == base.len(), "morph must preserve vertex count");
    ensure!(rows.iter().all(coordinate), "invalid morph coordinates");
    Ok(rows.len())
}

fn valid_property(name: &str, v: &Value) -> bool {
    match name {
        "position" | "target" => coordinate(v),
        "size" => v.as_f64().is_some_and(|n| (0.0..=1e5).contains(&n)),
        "color" => rgb(v).is_some(),
        "yaw" | "pitch" => v.as_f64().is_some_and(|n| (n as f32).is_finite()),
        "distance" => v.as_f64().is_some_and(|n| (0.01..=1e7).contains(&n)),
        _ => false,
    }
}

fn check_fields(e: &Entity, frame: &Value, allowed: &[&str]) -> Result<usize> {
    let fields = frame.as_object().context("expected keyframe object")?;
    let mut count = 0;
    let mut points = 0;
    for (name, value) in fields {
        match name.as_str() {
            "time" => continue,
            "ease" => {
                ensure!(
                    matches!(
                        value.as_str(),
                        Some("linear" | "smooth" | "in" | "out" | "step")
                    ),
                    "invalid ease"
                );
                continue;
            }
            name => {
                ensure!(allowed.contains(&name), "unknown property {name}");
                if name == "points" {
                    points = check_points(e, value)?;
                } else {
                    ensure!(valid_property(name, value), "invalid {name}");
                }
                count += 1;
            }
        }
    }
    ensure!(count > 0, "keyframe needs a property");
    Ok(points)
}

fn check_track(e: &Entity, track: &Value, allowed: &[&str]) -> Result<usize> {
    let frames = track.as_array().context("expected keyframe array")?;
    ensure!(!frames.is_empty(), "empty keyframe array");
    let mut previous = f64::NEG_INFINITY;
    let mut elements = frames.len();
    for (i, frame) in frames.iter().enumerate() {
        let time = frame["time"]
            .as_f64()
            .context("expected numeric keyframe time")?;
        ensure!(
            time.abs() <= 1e13 && time > previous,
            "key {i}: times must increase within ±1e13"
        );
        previous = time;
        elements += check_fields(e, frame, allowed).with_context(|| format!("key {i}"))?;
    }
    Ok(elements)
}

pub fn validate(world: &World) -> Result<()> {
    let mut directed = false;
    let mut elements = 0;
    for (id, e) in &world.entities {
        if let Some(track) = e.data.get("keyframes") {
            elements += check_track(e, track, ENTITY).with_context(|| format!("{id}.keyframes"))?;
        }
        if let Some(track) = e.data.get("camera_keyframes") {
            ensure!(e.kind == "panel", "{id}: camera_keyframes require a panel");
            ensure!(!directed, "only one panel can have camera_keyframes");
            directed = true;
            elements +=
                check_track(e, track, CAMERA).with_context(|| format!("{id}.camera_keyframes"))?;
        }
        ensure!(
            elements <= 500_000,
            "keyframe and morph vertex limit exceeded"
        );
    }
    Ok(())
}

fn ease(mode: &Value, t: f64) -> f64 {
    match mode.as_str() {
        Some("smooth") => t * t * (3. - 2. * t),
        Some("in") => t * t,
        Some("out") => t * (2. - t),
        Some("step") => 0.,
        _ => t,
    }
}

struct Segment<'a> {
    a: &'a Value,
    b: &'a Value,
    t: f64,
}

// Sparse properties have independent neighbors, even on the same track.
fn segment<'a>(frames: &'a [Value], time: f64, name: &str) -> Option<Segment<'a>> {
    let split = frames.partition_point(|f| f["time"].as_f64().unwrap_or_default() <= time);
    let before = frames[..split].iter().rev().find(|f| f.get(name).is_some());
    let after = frames[split..].iter().find(|f| f.get(name).is_some());
    let a = before.or(after)?;
    let b = after.unwrap_or(a);
    let start = a["time"].as_f64()?;
    let end = b["time"].as_f64()?;
    let t = if end > start {
        ease(&a["ease"], (time - start) / (end - start))
    } else {
        0.
    };
    Some(Segment {
        a: &a[name],
        b: &b[name],
        t,
    })
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a * (1. - t) + b * t
}

fn vector(a: &Value, b: &Value, t: f64) -> [f64; 3] {
    std::array::from_fn(|i| {
        mix(
            a[i].as_f64().unwrap_or_default(),
            b[i].as_f64().unwrap_or_default(),
            t,
        )
    })
}

impl Segment<'_> {
    fn scalar(&self) -> f32 {
        mix(
            self.a.as_f64().unwrap_or_default(),
            self.b.as_f64().unwrap_or_default(),
            self.t,
        ) as f32
    }

    fn xyz(&self) -> [f32; 3] {
        vector(self.a, self.b, self.t).map(|v| v as f32)
    }

    fn color(&self) -> Option<String> {
        let a = rgb(self.a)?.to_be_bytes();
        let b = rgb(self.b)?.to_be_bytes();
        let bytes = std::array::from_fn(|i| mix(a[i] as f64, b[i] as f64, self.t).round() as u8);
        Some(format!("#{:06x}", u32::from_be_bytes(bytes)))
    }

    fn points(&self) -> Option<Value> {
        let rows = self.a.as_array()?.iter().zip(self.b.as_array()?);
        Some(Value::Array(
            rows.map(|(a, b)| Value::from(vector(a, b, self.t)))
                .collect(),
        ))
    }
}

fn camera(c: &mut Camera, frames: &[Value], time: f64) {
    for (name, dst) in [
        ("yaw", &mut c.yaw),
        ("pitch", &mut c.pitch),
        ("distance", &mut c.distance),
    ] {
        if let Some(s) = segment(frames, time, name) {
            *dst = s.scalar();
        }
    }
    if let Some(s) = segment(frames, time, "target") {
        c.target = s.xyz();
    }
}

fn entity(e: &mut Entity, frames: &[Value], time: f64) {
    if let Some(s) = segment(frames, time, "position") {
        e.position = s.xyz();
    }
    if let Some(s) = segment(frames, time, "size") {
        e.size = s.scalar();
    }
    if let Some(color) = segment(frames, time, "color").and_then(|s| s.color()) {
        e.color = color;
    }
    if let Some(points) = segment(frames, time, "points").and_then(|s| s.points()) {
        e.data["points"] = points;
    }
}

pub fn sample(world: &World) -> Cow<'_, World> {
    let mut out = Cow::Borrowed(world);
    for (id, e) in &world.entities {
        if let Some(frames) = e.data["keyframes"].as_array()
            && let Some(dst) = out.to_mut().entities.get_mut(id)
        {
            entity(dst, frames, world.time);
        }
        if let Some(frames) = e.data["camera_keyframes"].as_array() {
            camera(&mut out.to_mut().camera, frames, world.time);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn with_data(kind: &str, data: Value) -> World {
        let mut w = World::default();
        w.entities.insert(
            "item".into(),
            Entity {
                kind: kind.into(),
                data,
                ..Default::default()
            },
        );
        w
    }

    #[test]
    fn static_world_is_borrowed() {
        let w = with_data("node", Value::Null);
        assert!(matches!(sample(&w), Cow::Borrowed(_)));
    }

    #[test]
    fn sparse_keys_hold_and_step_at_exact_times() {
        let mut w = with_data(
            "node",
            json!({"keyframes":[
                {"time":-1,"size":2,"color":"#FF0000","ease":"step"},
                {"time":0,"position":[0,0,0],"ease":"in"},
                {"time":1,"size":9,"color":"#0000ff"},
                {"time":2,"position":[4,8,12]}
            ]}),
        );
        validate(&w).unwrap();
        for (time, size, x) in [(3., 9., 4.), (-2., 2., 0.), (1., 9., 1.), (0., 2., 0.)] {
            w.time = time;
            let result = sample(&w);
            let item = &result.entities["item"];
            assert_eq!(item.size, size);
            assert_eq!(item.position, [x, 2. * x, 3. * x]);
            assert_eq!(item.color, if time < 1. { "#ff0000" } else { "#0000ff" });
        }
    }

    #[test]
    fn easing_uses_the_departing_key() {
        for (mode, expected) in [
            ("linear", 16.),
            ("smooth", 10.),
            ("in", 4.),
            ("out", 28.),
            ("step", 0.),
        ] {
            let mut w = with_data(
                "panel",
                json!({"camera_keyframes":[
                    {"time":0,"yaw":0,"ease":mode}, {"time":4,"yaw":64}
                ]}),
            );
            validate(&w).unwrap();
            w.time = 1.;
            assert_eq!(sample(&w).camera.yaw, expected, "{mode}");
        }
    }

    #[test]
    #[cfg(feature = "cli")]
    fn demo_replays_identically_in_reverse() {
        let (mut w, _) =
            crate::script::execute(&World::default(), include_str!("../demo/morph.js")).unwrap();
        crate::model::validate(&w).unwrap();
        validate(&w).unwrap();
        w.time = 2.;
        let forward = sample(&w).into_owned();
        assert_eq!(forward.entities["tip"].color, "#9abaa8");
        assert_eq!(forward.entities["tip"].size, 7.);
        assert_eq!(forward.camera.target, [0., 0.1, 0.]);
        assert_eq!(forward.camera.distance, 4.4);
        assert!((forward.camera.yaw + 0.05).abs() < 1e-6);
        assert!((forward.camera.pitch - 0.49).abs() < 1e-6);
        let mesh = &forward.entities["fold"].data["points"];
        assert_eq!(mesh[0], forward.entities["rim"].data["points"][0]);
        assert_eq!(mesh[0][1], 0.3);
        assert_eq!(
            mesh[2][1].as_f64().unwrap() as f32,
            forward.entities["tip"].position[1]
        );
        w.time = 4.;
        assert_eq!(sample(&w).entities["tip"].size, 10.);
        w.speed = -1.;
        w.time = 2.;
        let reverse = sample(&w);
        assert_eq!(forward.camera, reverse.camera);
        assert_eq!(forward.entities, reverse.entities);
        assert_eq!(w.entities["tip"].size, 0.);
    }

    #[test]
    fn rejects_bad_tracks() {
        for frames in [
            json!([]),
            json!({}),
            json!([{"time":1}]),
            json!([{"time":0,"size":2},{"time":0,"size":3}]),
            json!([{"time":0,"size":-1}]),
            json!([{"time":0,"color":"#+12345"}]),
            json!([{"time":0,"position":[1,2]}]),
            json!([{"time":0,"siz":2}]),
            json!([{"time":0,"ease":"bogus","size":1}]),
            json!([{"time":0,"points":[[0,1,2]]}]),
        ] {
            let w = with_data(
                "path",
                json!({"points":[[0,0,0],[1,0,0]], "keyframes":frames}),
            );
            assert!(validate(&w).is_err(), "{frames}");
        }
        let data = json!({"camera_keyframes":[{"time":0,"distance":3}]});
        assert!(validate(&with_data("node", data.clone())).is_err());
        let mut w = with_data("panel", data);
        w.entities
            .insert("second".into(), w.entities["item"].clone());
        assert!(validate(&w).is_err());
        assert!(
            validate(&with_data(
                "panel",
                json!({"camera_keyframes":[{"time":0,"distance":0}]})
            ))
            .is_err()
        );
    }
}
