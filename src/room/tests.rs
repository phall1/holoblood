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
fn density_counts_keep_all_digits() {
    assert_eq!(ui::grouped(0), "0");
    assert_eq!(ui::grouped(123_456), "123,456");
    assert_eq!(ui::grouped(1_000_000_000), "1,000,000,000");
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
