use super::*;
use serde_json::json;

#[test]
fn sloping_face_depth_matches_perspective_projection() {
    let f = Frame::new(&Camera::default(), 800, 600, 0.);
    let near = f.eye + f.forward - f.right * 0.25;
    let far = f.eye + f.forward * 4. + f.right;
    // These endpoints project symmetrically. The ray through screen center
    // intersects the edge one fifth of the way along it in world space.
    let mid = f.project(near.lerp(far, 0.2)).unwrap();
    let interpolated = f.project(near).unwrap().lerp(f.project(far).unwrap(), 0.5);
    assert!((mid.z - interpolated.z).abs() <= f32::EPSILON);
    let flat = f.project(f.eye + f.forward * 2.).unwrap();
    assert!(interpolated.z < flat.z);
}

#[test]
fn dense_scenes_retain_the_earth_underlay() {
    let mut w = single("globe", Value::Null);
    let node = Entity {
        kind: "node".into(),
        position: [0., 0., 1.],
        ..Default::default()
    };
    for i in 0..MAX_POINTS {
        w.entities.insert(format!("n{i}"), node.clone());
    }
    let scene = build(&w, 400, 300);
    assert!(scene.truncated && scene.earth.is_some());
}

#[test]
fn budget_preserves_selected_and_omits_undrawn_anchors() {
    let mut w = single("node", Value::Null);
    let node = w.entities["a"].clone();
    for i in 0..MAX_POINTS {
        w.entities.insert(format!("n{i}"), node.clone());
    }
    w.selected = Some("n9999".into());
    let scene = build(&w, 400, 300);
    assert!(scene.truncated);
    assert_eq!(scene.points[0].0, "n9999");
    assert!(scene.points.len() < MAX_POINTS);
    assert_eq!(scene.points.len(), scene.labels.len());
    assert_eq!(scene.vertices.len(), MAX_TRIANGLES * 3);
}

#[test]
fn atlas_position_ignores_graph_override() {
    let mut w = single(
        "track",
        json!({"graph_position":[0,0,0],"samples":[[0,1,0,0],[1,2,0,0]]}),
    );
    w.time = 0.5;
    w.view = "graph".into();
    assert_eq!(position(&w.entities["a"], &w), [1.5, 0., 0.]);
    assert_eq!(anchor(&w.entities["a"], &w), Vec3::ZERO);
}

fn single(kind: &str, data: Value) -> World {
    let entity = Entity {
        kind: kind.into(),
        label: "Target".into(),
        data,
        ..Default::default()
    };
    World {
        entities: [("a".into(), entity)].into(),
        ..Default::default()
    }
}

#[test]
fn primitives_emit_finite_sorted_triangles() {
    let data = json!({"points":[[-1,0,0],[0,1,0],[1,0,0]],"samples":[[0,0,0,0],[1,0,1,0]]});
    for &kind in crate::model::KINDS {
        let w = single(kind, data.clone());
        let scene = build(&w, 1280, 720);
        if kind == "globe" {
            assert!(scene.earth.is_some());
            assert!(scene.vertices.is_empty());
            continue;
        }
        assert!(!scene.vertices.is_empty(), "{kind}");
        assert_eq!(scene.vertices.len() % 3, 0);
        let mut depth = 3.;
        for tri in scene.vertices.as_chunks::<3>().0 {
            let z = tri.iter().map(|v| v.pos[2]).sum::<f32>();
            assert!(z <= depth, "{kind}");
            depth = z;
            for v in tri {
                assert!(v.pos.iter().all(|p| p.is_finite()));
                assert!((0.0..=1.).contains(&v.pos[2]));
                assert!(v.color.iter().all(|c| (0.0..=1.).contains(c)));
            }
        }
    }
}

#[test]
fn graph_positions_and_visibility_control_picking() {
    let mut w = single("node", json!({"graph_position":[1,1,0]}));
    w.camera.pitch = 0.;
    assert_eq!(build(&w, 800, 600).points, vec![("a".into(), 400., 300.)]);
    w.view = "graph".into();
    let scene = build(&w, 800, 600);
    assert!(scene.points[0].1 > 400. && scene.points[0].2 < 300.);
    assert_eq!(scene.labels[0].text, "Target");
    w.entities.get_mut("a").unwrap().hidden = true;
    let scene = build(&w, 800, 600);
    assert!(scene.points.is_empty() && scene.labels.is_empty() && scene.vertices.is_empty());
}

#[test]
fn track_holds_interpolates_and_uses_seconds_at_epoch_precision() {
    let mut w = single(
        "track",
        json!({"samples":[[1800000000,-1,0,0],[1800000001,1,0,0]]}),
    );
    let x = |time| {
        w.time = time;
        build(&w, 800, 600).points[0].1
    };
    let [a, b, c, d, e] = [
        1799999999.,
        1800000000.,
        1800000000.5,
        1800000001.,
        1800000002.,
    ]
    .map(x);
    assert_eq!(a, b);
    assert_eq!(d, e);
    assert!(b < c && c < d);
    assert_eq!(c, 400.);
}

#[test]
fn measured_surface_preserves_heights() {
    let mut w = single(
        "surface",
        json!({"values":[[0,0],[0,100]],"amplitude":0.005}),
    );
    w.view = "field".into();
    let f = Frame::new(&w.camera, 800, 600, 0.);
    let expected = f.project(Vec3::new(1., 0.5, 1.)).unwrap() / f.half.extend(1.);
    assert!(
        build(&w, 800, 600)
            .vertices
            .iter()
            .any(|v| v.pos == expected.to_array())
    );
}

#[test]
fn animated_particles_are_deterministic_and_bounded() {
    let mut w = single("particles", json!({"count":1000000}));
    let render = |w: &World| {
        build(w, 1280, 720)
            .vertices
            .into_iter()
            .map(|v| v.pos)
            .collect::<Vec<_>>()
    };
    let a = render(&w);
    assert!(a.len() <= 4096 * 6);
    assert_eq!(a, render(&w));
    w.time = 1.;
    assert_ne!(a, render(&w));
}

#[test]
fn a_solid_mesh_does_not_hide_its_own_label_but_another_one_does() {
    let slab = |z: f32| json!({"points":[[-1.,-1.,z],[1.,-1.,z],[0.,1.,z]]});
    let solid = |data| Entity {
        kind: "mesh".into(),
        label: "Solid".into(),
        data,
        ..Default::default()
    };
    let mut w = World::default();
    w.camera.pitch = 0.;
    w.entities.insert("a".into(), solid(slab(0.5)));
    let scene = build(&w, 800, 600);
    assert_eq!(scene.labels.len(), 1);
    assert_eq!(scene.points, [("a".into(), 400., 300.)]);
    let mut front = solid(slab(1.));
    front.label.clear();
    w.entities.insert("b".into(), front);
    assert!(build(&w, 800, 600).labels.is_empty());
}
