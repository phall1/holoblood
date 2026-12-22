#![cfg(feature = "renderer")]

use holorune::{
    density::Density,
    model::{Entity, World, validate},
    scene::{Scene, build, observed_position, position},
};
use serde_json::{Value, json};

fn world(entities: Value) -> World {
    let w: World = serde_json::from_value(json!({
        "camera":{"pitch":0,"distance":4}, "entities":entities
    }))
    .unwrap();
    validate(&w).unwrap();
    w
}

fn draw(w: &World) -> Scene {
    build(w, 800, 600)
}

fn picks(scene: &Scene) -> Vec<&str> {
    scene.points.iter().map(|p| p.0.as_str()).collect()
}

fn ink(scene: &Scene) -> Vec<([f32; 3], [f32; 4])> {
    scene.vertices.iter().map(|v| (v.pos, v.color)).collect()
}

#[test]
fn occluded_selection_and_links_leave_no_ink_labels_or_pick_targets() {
    let mut w = world(json!({
        "earth":{"kind":"globe","data":{"land":false}},
        "front":{"kind":"node","position":[0,0,1],"label":"Here","links":["back"]},
        "back":{"kind":"node","position":[0,0,-1],"label":"There","links":["front"]}
    }));
    w.selected = Some("back".into());
    let scene = draw(&w);
    assert_eq!(picks(&scene), ["front"]);
    assert_eq!(scene.labels.len(), 1);
    assert_eq!(scene.labels[0].text, "Here");
    w.entities.get_mut("back").unwrap().hidden = true;
    assert_eq!(ink(&scene), ink(&draw(&w)));
    w.entities.get_mut("back").unwrap().hidden = false;
    w.camera.yaw = std::f32::consts::PI;
    assert_eq!(picks(&draw(&w)), ["back"]);
    w.entities.get_mut("earth").unwrap().hidden = true;
    assert_eq!(picks(&draw(&w)).len(), 2);
}

#[test]
fn translated_globe_uses_perspective_and_allows_elevated_objects_above_limb() {
    let mut w = world(json!({
        "earth":{"kind":"globe","position":[3,1,0],"size":2,"data":{"land":false}},
        "behind":{"kind":"node","position":[3,1,-2]},
        "limb":{"kind":"node","position":[5,1,0]},
        "sat":{"kind":"node","position":[5.6,1,-1]},
        "near":{"kind":"node","position":[3,1,2.1]}
    }));
    w.camera.target = [3., 1., 0.];
    w.camera.distance = 6.;
    assert_eq!(picks(&draw(&w)), ["near", "sat"]);
    for view in ["field", "graph"] {
        w.view = view.into();
        assert_eq!(picks(&draw(&w)).len(), 4);
    }
}

#[test]
fn density_is_a_unit_globe_even_without_a_shell() {
    let mut w = world(json!({"back":{"kind":"node","position":[0,0,-1]}}));
    assert_eq!(picks(&draw(&w)), ["back"]);
    w.density =
        Some(Density::ingest(&b"0,0\n"[..], false, "fixture".into(), "observed".into()).unwrap());
    assert!(draw(&w).points.is_empty());
}

#[test]
fn tracks_hold_only_known_step_fixes_and_graph_only_nodes_have_no_atlas_origin() {
    let mut w = world(json!({
        "ship":{"kind":"track","status":"observed","source":"fixture","position":[0.25,0,0],
            "data":{"samples":[[10,0,0,0],[20,1,0,0]],"interpolation":"step","graph_position":[0,1,0]}},
        "owner":{"kind":"node","links":["ship"],"data":{"graph_only":true,"graph_position":[0,-1,0]}}
    }));
    assert_eq!(observed_position(&w, &w.entities["owner"]), None);
    assert_eq!(observed_position(&w, &w.entities["ship"]), None);
    assert!(draw(&w).vertices.is_empty());
    w.view = "graph".into();
    assert_eq!(picks(&draw(&w)), ["owner"]);
    w.time = 10.;
    assert_eq!(picks(&draw(&w)), ["owner", "ship"]);
    w.view = "atlas".into();
    let first = draw(&w);
    assert_eq!(picks(&first), ["ship"]);
    w.time = 19.;
    assert_eq!(position(&w.entities["ship"], &w), [0.25, 0., 0.]);
    assert_eq!(first.points, draw(&w).points);
    w.time = 20.;
    assert_eq!(
        observed_position(&w, &w.entities["ship"]),
        Some([1.25, 0., 0.])
    );
    assert_eq!(first.vertices.len(), draw(&w).vertices.len());
    w.time = 100.;
    assert_eq!(position(&w.entities["ship"], &w), [1.25, 0., 0.]);
}

#[test]
fn observed_linear_tracks_have_no_future_geometry_and_keep_visible_history() {
    let mut w = world(json!({
        "earth":{"kind":"globe","data":{"land":false}},
        "ship":{"kind":"track","status":"observed","source":"fixture","label":"ship",
            "data":{"samples":[[10,0,0,1],[11,0.6,0,0.8],[12,0,0,-1]]}}
    }));
    let empty = draw(&w);
    w.time = 9.;
    assert_eq!(ink(&draw(&w)), ink(&empty));
    w.time = 10.;
    assert_eq!(picks(&draw(&w)), ["ship"]);
    w.time = 10.5;
    assert_eq!(
        observed_position(&w, &w.entities["ship"]),
        Some([0.3, 0., 0.9])
    );
    w.time = 12.;
    let history = draw(&w);
    assert!(history.points.is_empty() && history.labels.is_empty());
    assert!(history.vertices.len() > empty.vertices.len());
}

#[test]
fn explicit_missing_and_invalid_observations_never_generate_fallback_geometry() {
    let mut w = world(json!({
        "known":{"kind":"node","status":"observed","source":"fixture","links":["unknown"]},
        "unknown":{"kind":"node","data":{"properties":{"missing":true}}}
    }));
    let scene = draw(&w);
    assert_eq!(picks(&scene), ["known"]);
    for (kind, data) in [
        ("track", json!({"samples":[]})),
        ("surface", json!({"values":[[1,2],[null,3]]})),
        ("surface", Value::Null),
        ("node", json!({"missing":true})),
    ] {
        w.entities.insert(
            "unknown".into(),
            Entity {
                kind: kind.into(),
                status: "observed".into(),
                source: "fixture".into(),
                data,
                ..Default::default()
            },
        );
        assert_eq!(ink(&scene), ink(&draw(&w)));
    }
}

#[test]
fn uncertainty_requires_an_explicit_valid_radius_and_preserves_picking() {
    let mut w = world(json!({
        "earth":{"kind":"globe","data":{"land":false}},
        "fix":{"kind":"node","position":[0,0,1],"confidence":0.01,"data":{}}
    }));
    let baseline = draw(&w);
    for value in [json!(null), json!(0), json!(-1), json!("10"), json!(99999)] {
        w.entities.get_mut("fix").unwrap().data = json!({"uncertainty_km":value});
        assert_eq!(ink(&baseline), ink(&draw(&w)));
    }
    w.entities.get_mut("fix").unwrap().data = json!({"properties":{"uncertainty_km":1000}});
    let ring = draw(&w);
    assert_eq!(ring.points, baseline.points);
    assert_eq!(ring.vertices.len(), baseline.vertices.len() + 64 * 6);
    w.camera.yaw = std::f32::consts::PI;
    let back = draw(&w);
    w.entities.remove("fix");
    assert_eq!(ink(&back), ink(&draw(&w)));
}

#[test]
fn globe_grid_and_large_mesh_fills_do_not_show_through_the_near_cap() {
    let mut w = world(json!({
        "earth":{"kind":"globe","color":"#0000ff","data":{"land":false,"graticule":true}},
        "mesh":{"kind":"mesh","color":"#ff0000","data":{"points":[[-4,-2,-2],[4,-2,-2],[0,3,-2]]}}
    }));
    let scene = draw(&w);
    assert!(scene.vertices.iter().any(|v| v.color[2] == 1.));
    // At distance four the tangent circle lies at z=1/4, camera depth 3.75.
    assert!(
        scene
            .vertices
            .iter()
            .filter(|v| v.color[2] == 1.)
            .all(|v| v.pos[2] <= 1. - 0.001 / 3.75 + 1e-6)
    );
    let has_fill = |s: &Scene| {
        s.vertices
            .iter()
            .any(|v| v.color[0] > 0. && v.color[2] == 0. && v.color[3] == 1.)
    };
    assert!(!has_fill(&scene));
    w.entities.get_mut("earth").unwrap().hidden = true;
    assert!(has_fill(&draw(&w)));
}

#[test]
fn a_path_crossing_behind_the_globe_is_split_even_when_both_ends_are_visible() {
    let w = world(json!({
        "earth":{"kind":"globe","color":"#0000ff","data":{"land":false}},
        "route":{"kind":"path","color":"#ff0000","data":{"points":[[-2,0,-1],[2,0,-1]]}}
    }));
    let scene = draw(&w);
    let route: Vec<_> = scene
        .vertices
        .iter()
        .filter(|v| v.color[0] == 1. && v.color[3] == 0.72)
        .collect();
    assert_eq!(route.len(), 12);
    let limb = 735. / 15_f32.sqrt() / 400.;
    for tri in route.chunks(3) {
        assert!(
            tri.iter().all(|v| v.pos[0] >= limb - 1e-5)
                || tri.iter().all(|v| v.pos[0] <= -limb + 1e-5)
        );
    }
}
