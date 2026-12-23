//! Files that must be refused, each with a reason worth reading, and files that must not panic.
use super::{Dice, TRIANGLE, world};
use crate::player::Player;
use crate::scene::Viewport;
use crate::values::Rgb;
use crate::world::{Camera, World};

/// A path called `a` with `keys` as its keyframes.
fn track(keys: &str) -> String {
    world(&format!(r#""a":{{"kind":"path","data":{{"points":{TRIANGLE},"keyframes":{keys}}}}}"#))
}

/// Why `src` is refused, or `""` when it plays.
fn refusal(src: &str) -> String {
    World::read(src.as_bytes()).err().unwrap_or_default()
}

#[test]
fn a_small_world_is_accepted_with_its_defaults() {
    let src = world(&format!(r#""a":{{"kind":"mesh","data":{{"points":{TRIANGLE},"note":[1,{{"any":null}}]}}}}"#));
    let w = World::read(src.as_bytes()).unwrap();
    assert_eq!(w.entities.0.len(), 1);
    assert_eq!(w.camera, Camera::default());
    assert_eq!(w.style.background, Rgb([0x18, 0x1a, 0x1d]));
}

#[test]
fn refusals_say_what_is_wrong() {
    let path = |rest: &str| world(&format!(r#""a":{{"kind":"path",{rest}}}"#));
    for (src, why) in [
        (String::new(), "valid"),
        (r#"{"format":"#.into(), "valid"),
        (r#"{"format":"holorune.world/2","world":{}}"#.into(), "opens holorune.world/1"),
        (
            "{\"format\":\"holorune.world/1\",\n\"world\":{\"tempo\":1}}".into(),
            "Line 2, column 10: expected a known key in \"tempo\"",
        ),
        (r#"{"format":"holorune.world/1","world":{"view":"graph"}}"#.into(), "graph"),
        (r#"{"format":"holorune.world/1","world":{"camera":{"distance":0}}}"#.into(), "camera distance"),
        (world(r#""a":{"kind":"globe"}"#), "only mesh and path"),
        (world(r#""a":{"kind":"blob"}"#), "kind"),
        (world(r#""a":{"kind":"mesh"}"#), "no data.points"),
        (world(r#""a":{"kind":"mesh","data":{"points":[[0,0,0]]}}"#), "three points"),
        (
            world(r#""a":{"kind":"mesh","data":{"points":[[0,0]]}}"#),
            "\"a\": data.points is not a list of points. Line 1, column 92: expected [x, y, z]",
        ),
        (path(r#""data":{"points":[[0,0,1e8]]}"#), "within 1e7"),
        (path(&format!(r#""color":"red","data":{{"points":{TRIANGLE}}}"#)), "#rrggbb"),
        (
            world(r#""a":{"kind":"node","hidden":true,"data":{"camera_keyframes":[{"time":0,"yaw":1}]}}"#),
            "need a panel",
        ),
    ] {
        assert!(refusal(&src).contains(why), "{src}: {}", refusal(&src));
    }
}

#[test]
fn bad_tracks_are_refused() {
    for keys in [
        r#"[]"#,
        r#"{}"#,
        r#"[{"time":1}]"#,
        r#"[{"size":1}]"#,
        r#"[{"time":0,"size":2},{"time":0,"size":3}]"#,
        r#"[{"time":0,"size":-1}]"#,
        r##"[{"time":0,"color":"#+12345"}]"##,
        r#"[{"time":0,"position":[1,2]}]"#,
        r#"[{"time":0,"siz":2}]"#,
        r#"[{"time":0,"ease":"bogus","size":1}]"#,
        r#"[{"time":0,"points":[[0,1,2]]}]"#,
    ] {
        assert_ne!(refusal(&track(keys)), "", "{keys}");
    }
    assert_eq!(refusal(&track(r#"[{"time":0,"size":2}]"#)), "");
}

#[test]
fn one_panel_directs_the_camera_hidden_or_not() {
    let panel = r#"{"kind":"panel","hidden":true,"data":{"camera_keyframes":[{"time":0,"yaw":2}]}}"#;
    let p = Player::open(world(&format!(r#""a":{panel}"#)).as_bytes()).unwrap();
    assert_eq!(p.camera_now().yaw, 2.0);
    assert!(refusal(&world(&format!(r#""a":{panel},"b":{panel}"#))).contains("Only one panel"));
}

#[test]
fn a_damaged_file_is_refused_or_played_never_a_panic() {
    let good = track(r##"[{"time":0,"position":[0,1,2]},{"time":1.5,"color":"#a0b0c0","ease":"in"}]"##).into_bytes();
    let mut dice = Dice(2);
    for _ in 0..5000 {
        let mut src = good.clone();
        for _ in 0..dice.roll(1, 4) {
            let at = dice.roll(0, src.len() as u64 - 1) as usize;
            src[at] = if dice.roll(0, 1) == 1 {
                dice.roll(0, 255) as u8
            } else {
                b"[]{},:\"0-9e."[dice.roll(0, 11) as usize]
            };
        }
        src.truncate(dice.roll(0, src.len() as u64) as usize);
        match Player::open(&src) {
            Ok(mut p) => {
                p.seek(0.7);
                p.draw(Viewport { width: 100.0, height: 60.0 });
            }
            Err(why) => assert!(!why.is_empty()),
        }
    }
}

/// Whether each file plays must match `model::validate` and `motion::validate` in the engine.
#[test]
fn free_form_data_is_left_alone_and_bad_evidence_is_refused() {
    let mesh =
        |rest: &str, data: &str| world(&format!(r#""a":{{"kind":"mesh"{rest},"data":{{"points":{TRIANGLE}{data}}}}}"#));
    for src in [
        mesh("", r#","wireframe":null,"opacity":"0.5","missing":"n/a","properties":7"#),
        mesh(r#","status":"observed","source":"survey","confidence":1,"links":["a"]"#, ""),
        world(r#""n":{"kind":"node","hidden":true,"data":{"points":12}}"#),
        world(r#""n":{"kind":"node","hidden":true,"data":[1,2]}"#),
    ] {
        assert_eq!(refusal(&src), "", "{src}");
    }
    for (src, why) in [
        (mesh(r#","status":"guess""#, ""), "status"),
        (mesh(r#","status":"observed""#, ""), "no source"),
        (mesh(r#","links":["zz"]"#, ""), "isn't in it"),
        (mesh(r#","confidence":7"#, ""), "confidence"),
        (mesh("", r#","keyframes":null"#), "keyframes"),
        (mesh("", r#","keyframes":[{"time":0,"size":1,"position":null}]"#), "position"),
        (mesh("", "").replace("\"a\"", "\"a b\""), "valid id"),
        (world(r#""a":{"kind":"mesh","data":{"points":12}}"#), "data.points"),
    ] {
        assert!(refusal(&src).contains(why), "{src}: {}", refusal(&src));
    }
}

#[test]
fn what_has_no_place_in_the_scene_is_not_drawn() {
    for flag in [r#""missing":true"#, r#""properties":{"missing":true}"#, r#""graph_only":true"#] {
        let src = world(&format!(r#""a":{{"kind":"mesh","label":"M","data":{{"points":{TRIANGLE},{flag}}}}}"#));
        let mut p = Player::open(src.as_bytes()).unwrap();
        p.draw(Viewport { width: 100.0, height: 60.0 });
        assert_eq!((p.canvas.vertices.len(), p.canvas.labels.len()), (0, 0), "{flag}");
    }
}

#[test]
fn kinds_the_engine_would_not_draw_here_do_not_stop_a_file() {
    let mesh = format!(r#""m":{{"kind":"mesh","data":{{"points":{TRIANGLE}}}}}"#);
    assert_eq!(refusal(&world(&format!(r#"{mesh},"n":{{"kind":"node","data":{{"graph_only":true}}}}"#))), "");
    let globe = world(&format!(r#"{mesh},"g":{{"kind":"globe","data":{{}}}}"#));
    assert!(refusal(&globe).contains("globe"));
    let field = world(r#""g":{"kind":"globe","label":"G","data":{"points":[[0,0,0],[1,0,0]]}}"#)
        .replace(r#""entities""#, r#""view":"field","entities""#);
    let mut p = Player::open(field.as_bytes()).unwrap();
    p.draw(Viewport { width: 100.0, height: 60.0 });
    assert_eq!((p.canvas.vertices.len(), p.canvas.labels.len()), (0, 0));
}

#[test]
fn shape_and_motion_have_a_limit_each_and_angles_fit_the_renderer() {
    let points = |n: usize| format!("[{}[0,0,0]]", "[0,0,0],".repeat(n - 1));
    let moving = |n: usize| {
        let (p, q) = (points(n), points(n));
        world(&format!(r#""a":{{"kind":"mesh","data":{{"points":{p},"keyframes":[{{"time":0,"points":{q}}}]}}}}"#))
    };
    assert_eq!(refusal(&moving(300_000)), "");
    assert!(refusal(&moving(500_001)).contains("points and links"));
    assert!(
        refusal(
            &moving(499_999 / 3 * 3)
                .replace("[{\"time\":0,", "[{\"time\":-9,\"size\":1},{\"time\":-8,\"size\":1},{\"time\":0,")
        )
        .contains("morph points")
    );
    let turned = world("").replace(r#""entities""#, r#""camera":{"yaw":1e39},"entities""#);
    assert!(refusal(&turned).contains("yaw"));
}
