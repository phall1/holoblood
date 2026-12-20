use super::*;
use crate::scene::Label;

fn example() -> World {
    serde_json::from_value(json!({"time":9,"entities":{
        "a":{"kind":"node","position":[3,4,0],"label":"Port","source":"radar",
            "status":"observed","confidence":0.5,"observed_at":10,"links":["b"],"data":{"key":1}},
        "b":{"kind":"node","hidden":true},
        "c":{"kind":"globe"}
    }}))
    .unwrap()
}

#[test]
fn combines_inclusive_spatial_temporal_and_evidence_filters() {
    let world = example();
    let result = query(
        &world,
        &json!({"near":[0,0,0],"radius":5,"bounds":[[3,4,0],[3,4,0]],
        "since":10,"until":10,"source":"radar","min_confidence":0.5,"status":"observed",
        "text":"PORT","linked_to":"b","hidden":false}),
    )
    .unwrap();
    assert_eq!(result["ids"], json!(["a"]));
    assert_eq!(result["entities"]["a"]["label"], "Port");
    assert_eq!(
        query(&world, &json!({})).unwrap()["ids"],
        json!(["a", "b", "c"])
    );
    for filter in [
        json!({"since":11}),
        json!({"until":9}),
        json!({"min_confidence":0.51}),
        json!({"radius":4,"near":[0,0,0],"kind":"node","hidden":false}),
    ] {
        assert_eq!(query(&world, &filter).unwrap()["count"], 0);
    }
}

#[test]
fn fractional_positions_match_exact_bounds() {
    let mut world = example();
    world.entities.get_mut("a").unwrap().position = [0.1, 0., 0.];
    let filter = json!({"near":[0.1,0,0],"radius":0,"bounds":[[0,0,0],[0.1,0,0]]});
    assert_eq!(query(&world, &filter).unwrap()["ids"], json!(["a"]));
}

#[test]
fn rejects_invalid_filters() {
    for filter in [
        json!([]),
        json!({"unknown":1}),
        json!({"kind":null}),
        json!({"since":2,"until":1}),
        json!({"near":[1,2,3]}),
        json!({"radius":1}),
        json!({"near":[0,0,0],"radius":-1}),
        json!({"bounds":[[0,0,0],[1,-1,1]]}),
        json!({"min_confidence":2}),
    ] {
        assert!(query(&example(), &filter).is_err(), "{filter}");
    }
}

#[test]
fn deterministic_layout_preserves_world_coordinates_and_metadata() {
    let mut w = example();
    layout(&mut w, 50).unwrap();
    let a = &w.entities["a"];
    assert_eq!(a.position, [3., 4., 0.]);
    assert_eq!(a.data["key"], 1);
    assert_ne!(
        a.data["graph_position"],
        w.entities["b"].data["graph_position"]
    );
    assert!(w.entities["c"].data.is_null());
    crate::model::validate(&w).unwrap();
    let first = w.clone();
    layout(&mut w, 50).unwrap();
    assert_eq!(w, first);
    w.entities.get_mut("b").unwrap().data = json!([1]);
    let before = w.clone();
    assert!(layout(&mut w, 2).is_err());
    assert_eq!(w, before);
}

#[test]
fn graph_projection_separates_coincident_nodes_without_moving_atlas_anchors() {
    let mut w = example();
    w.entities.get_mut("a").unwrap().position = [0.; 3];
    w.entities.get_mut("b").unwrap().hidden = false;
    let atlas = crate::scene::build(&w, 800, 600).points;
    layout(&mut w, 40).unwrap();
    assert_eq!(crate::scene::build(&w, 800, 600).points, atlas);
    w.view = "graph".into();
    let scene = crate::scene::build(&w, 800, 600);
    let report = inspect(&w, &scene, 800, 600);
    assert_eq!(report["viewport"]["visible"], json!(["a", "b"]));
    assert_eq!(report["viewport"]["unprojected"], json!(["c"]));
    let [(_, x, y), (_, u, v)] = scene.points.as_slice() else {
        panic!("expected two graph anchors")
    };
    assert!((x - u).hypot(y - v) > 10.);
}

#[test]
fn diff_tracks_fields_and_settings() {
    let before = example();
    let mut after = before.clone();
    after.time = 12.;
    after.entities.get_mut("a").unwrap().confidence = None;
    let c = after.entities.remove("c").unwrap();
    after.entities.insert("d".into(), c);
    let delta = diff(&before, &after);
    assert_eq!(
        delta["changed"]["a"]["confidence"],
        json!({"before":0.5,"after":null})
    );
    assert_eq!(delta["settings"]["time"]["after"], 12.);
    assert_eq!(delta["removed"], json!(["c"]));
    assert_eq!(delta["added"], json!(["d"]));
}

#[test]
fn diagnostics_identify_clipping_overlap_and_provenance() {
    let label = |id: &str, x| Label {
        id: id.into(),
        text: "Port".into(),
        x,
        y: 5.,
    };
    let scene = Scene {
        points: vec![("a".into(), 10., 10.), ("c".into(), 100., 10.)],
        labels: vec![label("a", 70.), label("c", 75.)],
        ..Scene::default()
    };
    let report = inspect(&example(), &scene, 100, 100);
    assert_eq!(report["hidden"], json!(["b"]));
    assert_eq!(report["viewport"]["offscreen"], json!(["c"]));
    assert_eq!(report["viewport"]["labels"]["clipped"], json!(["c"]));
    assert_eq!(
        report["viewport"]["labels"]["overlaps"],
        json!([["a", "c"]])
    );
    assert_eq!(report["provenance"]["sources"]["radar"], 1);
    assert_eq!(report["provenance"]["future"], json!(["a"]));
}
