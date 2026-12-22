use super::*;
use crate::model::Entity;
use rune::{Env, Runtime};

fn sample() -> World {
    let mut world = World::default();
    world.entities.insert(
        "hub".into(),
        Entity {
            kind: "node".into(),
            ..Default::default()
        },
    );
    world
}

#[test]
fn sync_preserves_local_controls_and_recovers_after_a_read_error() {
    let (send, recv) = mpsc::channel();
    let mut room = Room::new("default".into(), sample(), recv);
    room.world.camera.yaw = 0.8;
    room.world.selected = Some("hub".into());
    room.world.time = 4.;
    room.world.view = "graph".into();
    send.send(Err(anyhow::anyhow!("temporarily unavailable")))
        .unwrap();
    assert!(room.sync());
    assert!(room.stale);
    let mut update = sample();
    update.revision = 1;
    update.entities.get_mut("hub").unwrap().label = "New label".into();
    send.send(Ok(update.clone())).unwrap();
    assert!(room.sync());
    assert!(!room.stale);
    assert_eq!(room.world.entities["hub"].label, "New label");
    assert_eq!(room.world.camera.yaw, 0.8);
    assert_eq!(room.world.time, 4.);
    assert_eq!(room.world.view, "graph");
    assert_eq!(room.world.selected.as_deref(), Some("hub"));
    update.revision = 2;
    update.entities.clear();
    update.camera.yaw = -0.4;
    update.time = 20.;
    update.view = "field".into();
    send.send(Ok(update.clone())).unwrap();
    assert!(room.sync());
    assert_eq!(room.world, update);
}

fn click(rt: &mut Runtime<Room>, key: &str) {
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
}

#[test]
fn linked_picks_use_local_pixels_and_share_one_clock() {
    let (send, recv) = mpsc::channel();
    let mut world = sample();
    let hub = world.entities.get_mut("hub").unwrap();
    hub.data = serde_json::json!({"graph_position":[1,0,0]});
    let mut east = hub.clone();
    east.position = [1., 0., 0.];
    east.data["graph_position"] = serde_json::json!([0, 0, 0]);
    world.entities.insert("east".into(), east);
    let mut west = world.entities["east"].clone();
    west.position[0] = -1.;
    west.data["graph_position"] = serde_json::json!([-1, 0, 0]);
    world.entities.insert("west".into(), west);
    let room = Room::new("linked".into(), world.clone(), recv);
    let mut rt = Runtime::new(room, ui::view, (920., 600.), Env::new(true, 2.));
    rt.frame(0.);
    click(&mut rt, "linked");
    click(&mut rt, "stage");
    assert_eq!(rt.state.world.selected.as_deref(), Some("hub"));
    click(&mut rt, "graph-stage");
    assert_eq!(rt.state.world.selected.as_deref(), Some("east"));
    click(&mut rt, "forward");
    click(&mut rt, "zoom-in");
    let graph_distance = {
        let graph = rt.state.graph.as_ref().unwrap().borrow();
        assert_eq!(graph.time, 1.);
        assert_eq!(graph.selected, rt.state.world.selected);
        assert!(graph.camera.distance < rt.state.graph_home.distance);
        graph.camera.distance
    };
    assert_eq!(rt.state.world.camera, world.camera);
    world.revision = 1;
    world.entities.remove("east");
    send.send(Ok(world)).unwrap();
    assert!(rt.state.sync());
    assert!(rt.state.world.selected.is_none());
    assert_eq!(
        rt.state.graph.as_ref().unwrap().borrow().camera.distance,
        graph_distance
    );
    rt.update(|s, tx| {
        assert!(key(
            s,
            &KeyEvent {
                key: Key::Text("l".into()),
                mods: Default::default()
            },
            tx
        ));
    });
    rt.frame(0.);
    assert!(rt.state.graph.is_none());
    assert!(rt.state.graph_projection.borrow().is_none());
    assert!(rt.find("graph-stage").is_none());
}

#[test]
fn inspector_never_reports_origin_before_the_first_fix() {
    let track = Entity {
        kind: "track".into(),
        status: "observed".into(),
        data: serde_json::json!({"samples":[[1,1,2,3]]}),
        ..Default::default()
    };
    let mut world = World::default();
    assert_eq!(ui::coordinates(&track, &world), "No position at this time");
    world.time = 1.;
    assert!(ui::coordinates(&track, &world).contains("1.00   2.00   3.00"));
}

#[test]
fn dense_maritime_panes_preserve_selection_and_budget() {
    let mut data = serde_json::json!({});
    for key in ["ais", "registry", "ports", "sanctions"] {
        let path = format!("{}/maritime/data/{key}.json", env!("CARGO_MANIFEST_DIR"));
        data[key] = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    }
    let mut world = World::default();
    crate::maritime::apply(&mut world, data).unwrap();
    world.style.marker_scale = 1.3;
    let count = world.entities.len();
    let (id, company) = world
        .entities
        .iter()
        .find(|(id, _)| id.starts_with("company:"))
        .unwrap();
    assert!(ui::coordinates(company, &world).starts_with("Graph only"));
    let company_id = id.clone();
    world.selected = Some(company_id.clone());
    let (_tx, rx) = mpsc::channel();
    let mut room = Room::new("sea".into(), world, rx)
        .with_layout(true)
        .unwrap();
    let graph = room.graph.as_ref().unwrap().borrow();
    for pane in [&room.world, &*graph] {
        let p = Projection::build(pane, [1000, 1220], 2.);
        assert_eq!(p.scene.style, pane.style);
        let points = &p.scene.points;
        eprintln!(
            "{}: {} picks of {count}, {} triangles",
            pane.view,
            points.len(),
            p.scene.vertices.len() / 3
        );
        assert!(!p.scene.truncated);
        assert!(p.sampled);
        assert!((10..1800).contains(&points.len()));
        assert_eq!(
            points.iter().any(|(id, _, _)| id == &company_id),
            pane.view == "graph"
        );
        assert_eq!(pane.entities.len(), count);
    }
    drop(graph);
    let port = room
        .world
        .entities
        .iter()
        .find(|(id, e)| id.starts_with("port:") && e.position[2] < -0.5)
        .unwrap()
        .0
        .clone();
    room.select(Some(port.clone()));
    let atlas = Projection::build(&room.world, [1000, 1220], 2.);
    assert!(atlas.scene.points.iter().any(|(id, _, _)| id == &port));
    room.zoom(-100.);
    assert_eq!(room.world.camera.distance, 1.004);
    let camera = room.graph.as_ref().unwrap().borrow().camera.clone();
    room.switch_view("graph");
    assert_eq!(room.world.camera, camera);
    assert_eq!(room.world.selected.as_ref(), Some(&port));
}

#[test]
fn density_counts_keep_all_digits() {
    assert_eq!(ui::grouped(0), "0");
    assert_eq!(ui::grouped(123_456), "123,456");
    assert_eq!(ui::grouped(1_000_000_000), "1,000,000,000");
}

#[test]
fn focus_eases_across_dateline_and_moves_linked_graph_on_same_clock() {
    let (_tx, rx) = mpsc::channel();
    let mut world = sample();
    world.camera.yaw = 179_f32.to_radians();
    let hub = world.entities.get_mut("hub").unwrap();
    let (x, z) = (-179_f32).to_radians().sin_cos();
    hub.position = [x, 0., z];
    hub.data = serde_json::json!({"geo":true,"graph_position":[8,0,0]});
    world.selected = Some("hub".into());
    let mut room = Room::new("linked".into(), world, rx)
        .with_layout(true)
        .unwrap();
    room.begin_focus(3.);
    assert!(room.advance_focus(3.08));
    assert!((room.world.camera.yaw.to_degrees() - 179.3125).abs() < 0.001);
    assert_eq!(room.graph.as_ref().unwrap().borrow().camera.target[0], 1.25);
    room.advance_focus(3.16);
    assert!((room.world.camera.yaw.to_degrees() - 180.).abs() < 0.001);
    assert_eq!(room.graph.as_ref().unwrap().borrow().camera.target[0], 4.);
    room.advance_focus(4.);
    assert!((room.world.camera.yaw.to_degrees() - 181.).abs() < 0.001);
    assert_eq!(room.graph.as_ref().unwrap().borrow().camera.target[0], 8.);
    assert!(room.transition.is_none());
    room.begin_focus(5.);
    assert!(
        room.transition.is_none(),
        "equivalent wrapped yaw is already centered"
    );
}

#[test]
fn focus_is_interruptible_by_camera_selection_layout_and_remote_input() {
    let (_tx, rx) = mpsc::channel();
    let mut world = sample();
    world.entities.get_mut("hub").unwrap().position = [1., 2., 3.];
    world.selected = Some("hub".into());
    let mut room = Room::new("demo".into(), world.clone(), rx);
    room.begin_focus(0.);
    room.advance_focus(0.1);
    let target = room.world.camera.target;
    room.zoom(-0.2);
    assert!(!room.advance_focus(1.));
    assert_eq!(room.world.camera.target, target);
    room.begin_focus(2.);
    room.select(None);
    assert!(!room.advance_focus(3.));
    room.select(Some("hub".into()));
    room.begin_focus(4.);
    room.switch_view("graph");
    assert!(!room.advance_focus(5.));
    room.begin_focus(6.);
    world.revision = 1;
    world.camera.target = [9., 8., 7.];
    room.merge(world);
    assert!(!room.advance_focus(7.));
    assert_eq!(room.world.camera.target, [9., 8., 7.]);
}

#[test]
fn search_submit_animates_far_side_but_ordinary_selection_reveals_immediately() {
    let (_tx, rx) = mpsc::channel();
    let mut world = sample();
    let hub = world.entities.get_mut("hub").unwrap();
    hub.position = [0., 0., -1.];
    hub.data = serde_json::json!({"geo":true});
    let mut rt = Runtime::new(
        Room::new("earth".into(), world, rx),
        ui::view,
        (920., 600.),
        Env::new(true, 1.),
    );
    rt.on_key = Some(key);
    rt.poll = Some(poll);
    rt.frame(0.);
    click(&mut rt, "search");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.);
    assert_eq!(rt.state.world.selected.as_deref(), Some("hub"));
    assert!(rt.state.transition.is_some());
    assert_eq!(rt.state.world.camera.yaw, 0.);
    rt.frame(0.08);
    let partial = rt.state.world.camera.yaw.abs();
    assert!(partial > 0. && partial < std::f32::consts::PI);
    rt.state.select(Some("hub".into()));
    assert!(rt.state.transition.is_none());
    // Either equivalent turn at the antimeridian can round one ULP away.
    assert!((rt.state.world.camera.yaw.abs() - std::f32::consts::PI).abs() <= 2. * f32::EPSILON);
}

#[test]
fn rune_focus_polls_while_paused_and_honors_reduced_motion() {
    let (_tx, rx) = mpsc::channel();
    let mut world = sample();
    world.entities.get_mut("hub").unwrap().position = [1., 0., 0.];
    world.selected = Some("hub".into());
    let mut rt = Runtime::new(
        Room::new("demo".into(), world, rx),
        ui::view,
        (920., 600.),
        Env::new(true, 1.),
    );
    rt.poll = Some(poll);
    rt.frame(0.);
    click(&mut rt, "focus");
    rt.frame(0.08);
    let x = rt.state.world.camera.target[0];
    assert!(x > 0. && x < 1.);
    assert_eq!(rt.state.world.time, 0.);
    let (x, y) = rt.find("stage").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 18., y);
    rt.pointer_up(x + 18., y);
    rt.frame(0.016);
    assert!(rt.state.transition.is_none());
    click(&mut rt, "reset");
    rt.set_system_reduced_motion(true);
    rt.frame(0.);
    click(&mut rt, "focus");
    assert_eq!(rt.state.world.camera.target, [1., 0., 0.]);
    assert!(rt.state.transition.is_none());
}

#[test]
fn graph_only_focus_uses_graph_anchor_without_moving_earth() {
    let (_tx, rx) = mpsc::channel();
    let mut world = sample();
    let hub = world.entities.get_mut("hub").unwrap();
    hub.data = serde_json::json!({"graph_only":true});
    hub.position = [2., 3., 0.];
    let mut room = Room::new("graph".into(), world, rx)
        .with_layout(true)
        .unwrap();
    let original = room.world.camera.clone();
    room.select(Some("hub".into()));
    room.begin_focus(0.);
    room.advance_focus(1.);
    assert_eq!(room.world.camera, original);
    assert_eq!(
        room.graph.as_ref().unwrap().borrow().camera.target,
        [2., 3., 0.]
    );
    room.switch_view("graph");
    room.reset_camera();
    room.begin_focus(1.);
    room.advance_focus(2.);
    assert_eq!(room.world.camera.target, [2., 3., 0.]);
}

#[test]
fn linked_search_uses_graph_edges_and_centers_both_views() {
    let (_tx, rx) = mpsc::channel();
    let mut room = Room::new("relay".into(), meridian(), rx)
        .with_layout(true)
        .unwrap();
    room.select(Some("city.nbo".into()));
    room.related = true;
    room.search.replace_text("DuBAI");
    assert_eq!(room.results().count, 1);
    assert_eq!(room.results().rows[0].0, "city.dxb");
    room.search.replace_text("Cape Town");
    assert_eq!(room.results().rows[0].0, "city.cpt");
    room.begin_focus(0.);
    room.advance_focus(1.);
    let graph = room.graph.as_ref().unwrap().borrow();
    let expected = views::graph_position(&graph.entities["city.nbo"]).unwrap();
    assert_eq!(graph.camera.target, expected.to_array());
    assert!((room.world.camera.yaw.to_degrees() - 36.8147).abs() < 0.001);
    assert!(ui::coordinates(&room.world.entities["city.nbo"], &room.world).contains("° S"));
    drop(graph);
    room.select(None);
    assert!(!room.related);
}

#[test]
fn search_and_chrome_preserve_selection_and_keep_typing_local() {
    let (_tx, rx) = mpsc::channel();
    let room = Room::new("demo".into(), sample(), rx);
    let mut rt = Runtime::new(room, ui::view, (920., 600.), Env::new(true, 1.));
    rt.on_key = Some(key);
    rt.frame(0.);
    click(&mut rt, "search");
    for k in ["h", "u", "b"] {
        rt.key(KeyEvent {
            key: Key::Text(k.into()),
            mods: Default::default(),
        });
        rt.frame(0.);
    }
    assert_eq!(rt.state.search.text.as_str(), "hub");
    assert!(rt.state.chrome);
    click(&mut rt, "item:hub");
    click(&mut rt, "inspector");
    assert!(rt.find("search").is_none());
    click(&mut rt, "hide");
    assert!(rt.find("play").is_none());
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Default::default(),
    });
    rt.frame(0.);
    assert!(rt.find("play").is_some());
    assert_eq!(rt.state.world.selected.as_deref(), Some("hub"));
}

#[test]
fn density_click_at_retina_scale_and_close_zoom() {
    let density = crate::density::Density::ingest(
        &b"0.08,0.08\n0.09,0.09\n"[..],
        false,
        "fixture".into(),
        "observed".into(),
    )
    .unwrap();
    let mut world = World {
        density: Some(density),
        ..World::default()
    };
    world.camera.pitch = 0.08_f32.to_radians();
    world.camera.yaw = world.camera.pitch;
    world.camera.distance = 1.5;
    world.entities.insert(
        "earth".into(),
        Entity {
            kind: "globe".into(),
            ..Entity::default()
        },
    );
    let (_send, recv) = mpsc::channel();
    let room = Room::new("atlas".into(), world, recv);
    let mut rt = Runtime::new(room, ui::view, (920., 600.), Env::new(true, 2.));
    rt.frame(0.);
    click(&mut rt, "stage");
    assert_eq!(rt.state.cell.unwrap().count, 2);
    click(&mut rt, "clear");
    assert!(rt.state.cell.is_none());
    rt.update(|s, _| {
        s.world.entities.extend(sample().entities);
        s.world.entities.get_mut("hub").unwrap().position = [0., 0., 1.01];
    });
    rt.frame(0.);
    click(&mut rt, "stage");
    assert_eq!(rt.state.world.selected.as_deref(), Some("hub"));
    assert!(rt.state.cell.is_none());
    rt.state.zoom(-100.);
    assert_eq!(rt.state.world.camera.distance, 1.004);
    rt.update(|s, _| s.zoom(0.18));
    rt.frame(0.1);
    assert!((1.004..1.005).contains(&rt.state.world.camera.distance));
    let (x, y) = rt.find("stage").unwrap();
    let yaw = rt.state.world.camera.yaw;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 60., y);
    rt.pointer_up(x + 60., y);
    rt.frame(0.016);
    let moved = yaw - rt.state.world.camera.yaw;
    assert!((0.0001..0.001).contains(&moved), "unexpected orbit {moved}");
    rt.state.switch_view("graph");
    rt.state.zoom(-100.);
    assert_eq!(rt.state.world.camera.distance, 0.01);
    rt.state.switch_view("atlas");
    assert_eq!(rt.state.world.camera.distance, 1.004);
}

fn meridian() -> World {
    crate::script::execute(&World::default(), include_str!("../../demo/room.js"))
        .unwrap()
        .0
}

#[test]
fn meridian_buttons_reproject_latest_session_without_saving() {
    let (send, recv) = mpsc::channel();
    let mut world = meridian();
    assert_eq!(
        ui::display_name("city.sfo", &world.entities["city.sfo"]),
        "San Francisco"
    );
    world.entities.get_mut("city.sfo").unwrap().label = "Edited label".into();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().into());
    store.create("demo", &world).unwrap();
    let room = Room::new("demo".into(), store.load("demo").unwrap(), recv);
    let mut rt = Runtime::new(room, ui::view, (920., 600.), Env::new(true, 1.));
    rt.frame(0.);
    click(&mut rt, "graph");
    assert!(rt.state.world.entities["city.nbo"].data["graph_position"].is_array());
    assert!(rt.state.world.entities["earth"].hidden);
    assert_eq!(rt.state.world.selected.as_deref(), Some("city.nbo"));
    click(&mut rt, "field");
    assert_eq!(
        rt.state.world.selected.as_deref(),
        Some("meridian.field.peak")
    );
    world.entities.get_mut("route.nbo.dxb").unwrap().data["latency_ms"] = 225.into();
    world.entities.get_mut("city.lon").unwrap().label = "Updated".into();
    let saved = store.commit("demo", 0, &world).unwrap();
    send.send(Ok(saved.clone())).unwrap();
    assert!(rt.state.sync());
    assert_eq!(
        rt.state.world.entities["meridian.field.peak"].data["latency_ms"],
        225
    );
    click(&mut rt, "atlas");
    assert_eq!(rt.state.world, saved);
    assert_eq!(store.load("demo").unwrap(), saved);
}

#[test]
fn saved_graph_can_show_atlas_and_other_sources_are_untouched() {
    let (_send, recv) = mpsc::channel();
    let (mut graph, _) =
        crate::script::execute(&meridian(), include_str!("../../demo/graph.js")).unwrap();
    graph.entities.get_mut("route.nbo.dxb").unwrap().data["latency_ms"] = 215.into();
    let mut room = Room::new("demo".into(), graph.clone(), recv);
    room.switch_view("atlas");
    assert!(!room.world.entities["earth"].hidden);
    assert_eq!(room.world.entities["route.nbo.dxb"].data["latency_ms"], 215);
    room.switch_view("graph");
    assert_eq!(room.world, graph);
    let mut foreign = meridian();
    foreign.entities.get_mut("route.nbo.dxb").unwrap().source = "another session".into();
    room.merge(foreign.clone());
    room.switch_view("field");
    foreign.view = "field".into();
    assert_eq!(room.world, foreign);
}

#[test]
fn scrub_uses_track_bounds_and_reverse_preserves_rate() {
    let (_send, recv) = mpsc::channel();
    let mut world = sample();
    let hub = world.entities.get_mut("hub").unwrap();
    hub.kind = "track".into();
    hub.data = serde_json::json!({"samples":[[-5,0,0,0],[15,1,0,0]]});
    world.speed = 2.;
    let room = Room::new("track".into(), world, recv);
    let mut rt = Runtime::new(room, ui::view, (920., 600.), Env::new(true, 2.));
    rt.frame(0.);
    let (x, y) = rt.find("scrub").unwrap();
    let (bounds, _) = rt.presented("scrub").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + bounds[2] * 0.25, y);
    rt.pointer_up(x + bounds[2] * 0.25, y);
    rt.frame(0.);
    assert!((rt.state.world.time - 10.).abs() < 0.05);
    assert_eq!(rt.state.world.speed, 0.);
    click(&mut rt, "reverse");
    assert_eq!(rt.state.world.speed, -2.);
    click(&mut rt, "reverse");
    assert_eq!(rt.state.world.speed, 2.);
}

#[test]
fn rune_picks_at_retina_scale_and_routes_controls() {
    let (_send, recv) = mpsc::channel();
    let room = Room::new("default".into(), sample(), recv);
    let mut rt = Runtime::new(room, ui::view, (920., 600.), Env::new(true, 2.));
    rt.poll = Some(poll);
    rt.frame(0.);
    assert!(rt.state.projection.borrow().as_ref().unwrap().size[0] > 1000);
    click(&mut rt, "stage");
    assert_eq!(rt.state.world.selected.as_deref(), Some("hub"));
    let (x, y) = rt.find("stage").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 70., y + 15.);
    rt.pointer_up(x + 70., y + 15.);
    rt.frame(0.);
    assert_ne!(rt.state.world.camera.yaw, 0.);
    click(&mut rt, "reset");
    assert_eq!(rt.state.world.camera, Camera::default());
    click(&mut rt, "graph");
    assert_eq!(rt.state.world.view, "graph");
    click(&mut rt, "play");
    rt.frame(0.05);
    rt.frame(0.05);
    assert!(rt.state.world.time > 0.);
    click(&mut rt, "play");
    let paused = rt.state.world.time;
    rt.frame(0.05);
    assert_eq!(rt.state.world.time, paused);
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn render_room_with_rune() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("room.png");
    let mut world = sample();
    world.entities.get_mut("hub").unwrap().label = "Central hub".into();
    world.selected = Some("hub".into());
    let root = dir.path().to_path_buf();
    Store::new(root.clone()).create("default", &world).unwrap();
    capture(root, "default".into(), path.clone()).unwrap();
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(&bytes[16..20], &2560u32.to_be_bytes());
    assert_eq!(&bytes[20..24], &1600u32.to_be_bytes());
}
#[test]
fn viewer_receives_agent_commit_from_disk() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().into());
    store.create("live", &World::default()).unwrap();
    let (lifetime, stop) = mpsc::channel();
    let updates = watch(Store::new(dir.path().into()), "live".into(), stop).unwrap();
    let receive = || {
        updates
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap()
    };
    assert_eq!(receive().revision, 0);
    crate::api::apply(
        &store,
        "live",
        "world.graph('station',{label:'Remote'});",
        false,
    )
    .unwrap();
    let changed = receive();
    assert_eq!(changed.revision, 1);
    assert_eq!(changed.entities["station"].label, "Remote");
    drop(lifetime);
    assert!(matches!(
        updates.recv_timeout(Duration::from_secs(2)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
}
