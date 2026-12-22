use super::*;
use serde_json::json;

fn particles(count: u32) -> Entity {
    Entity {
        kind: "particles".into(),
        data: json!({"compute":true, "count":count}),
        ..Default::default()
    }
}

#[test]
fn bounded_in_id_order() {
    let mut w = World::default();
    for i in 0..100 {
        w.entities.insert(format!("p{i:02}"), particles(1));
    }
    assert_eq!(clouds(&w, 1, 1).len(), MAX_CLOUDS);
    w.entities.insert("p01".into(), particles(u32::MAX));
    let batch = clouds(&w, 1, 1);
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[1].end, MAX_PARTICLES - 1);
    assert_ne!(batch[0].seed, batch[1].seed);
    w.selected = Some("p01".into());
    let selected = clouds(&w, 1, 1);
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].end, MAX_PARTICLES);
}

#[test]
fn atlas_only_and_opt_in() {
    let mut w = World::default();
    let mut cloud = particles(1);
    cloud.hidden = true;
    w.entities.insert("hidden".into(), cloud);
    let mut cpu = particles(2);
    cpu.data["compute"] = json!("true");
    w.entities.insert("cpu".into(), cpu);
    w.entities.insert("gpu".into(), particles(3));
    w.style.ink = [0.25, 0.4, 0.1];
    let batch = clouds(&w, 640, 480);
    assert_eq!(batch[0].color_phase[..3], w.style.ink);
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].end, 3);
    assert!(clouds(&w, 0, 480).is_empty());
    for view in ["graph", "field"] {
        w.view = view.into();
        assert!(clouds(&w, 640, 480).is_empty());
    }
}

#[test]
#[cfg(feature = "cli")]
fn demo_seeks_repeatably() -> anyhow::Result<()> {
    let (mut w, _) =
        crate::script::execute(&World::default(), include_str!("../../demo/vortex.js"))?;
    crate::model::validate(&w)?;
    let start = clouds(&w, 640, 480);
    assert_eq!(start.len(), 2);
    assert_eq!(start[0].seed, 17);
    assert_eq!(start[0].end, 65536);
    assert_eq!(start[1].mode, 1);
    w.time = 2.;
    assert_ne!(clouds(&w, 640, 480)[0].color_phase, start[0].color_phase);
    w.time = 0.;
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&start),
        bytemuck::cast_slice::<_, u8>(&clouds(&w, 640, 480))
    );
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn animated_gpu_triangles_reach_scene() -> anyhow::Result<()> {
    let mut w = World::default();
    let render = |w: &World| crate::gpu::render(&crate::scene::build(w, 257, 192), 257, 192);
    let empty = render(&w)?;
    w.entities.insert("a".into(), particles(1025));
    w.entities.insert("b".into(), particles(512));
    let first = render(&w)?;
    assert_ne!(first, empty);
    w.time = 1.;
    assert_ne!(first, render(&w)?);
    w.time = 0.;
    assert_eq!(first, render(&w)?);
    w.camera.distance = 0.01;
    for e in w.entities.values_mut() {
        e.size = 0.002;
    }
    assert!(render(&w)? != empty, "visible inside the old 0.025 cutoff");
    w.camera.pitch = 0.;
    for e in w.entities.values_mut() {
        e.position[2] = 0.02;
    }
    assert!(
        render(&w)? == empty,
        "behind-camera particles must be culled"
    );
    Ok(())
}
#[test]
#[ignore = "requires a wgpu adapter"]
#[cfg(feature = "cli")]
fn assembly_morph_is_seekable() -> anyhow::Result<()> {
    let (mut world, _) =
        crate::script::execute(&World::default(), include_str!("../../demo/assembly.js"))?;
    crate::model::validate(&world)?;
    world.entities.retain(|id, _| id == "assembly");
    world.entities.get_mut("assembly").unwrap().data["speed"] = json!(0);
    let mut at = |time| {
        world.time = time;
        let scene = crate::scene::build(&world, 320, 180);
        assert_eq!(scene.clouds[0].count(), 100000);
        crate::gpu::render(&scene, 320, 180)
    };
    let start = at(1.)?;
    let middle = at(3.5)?;
    assert_ne!(start, middle);
    assert_ne!(middle, at(6.)?);
    assert_eq!(start, at(11.)?);
    Ok(())
}
