use anyhow::{Result, ensure};
use holorune::{
    analysis, gpu,
    model::{Entity, World, validate},
    scene,
};
use serde_json::{Value, json};
use std::{hint::black_box, time::Instant};

#[cfg(target_os = "macos")]
mod metal;

const W: u32 = 1280;
const H: u32 = 720;
const STEPS: u32 = 8;
const RUNS: usize = 21;

fn node(name: &Value, source: &Value) -> Entity {
    Entity {
        kind: "node".into(),
        label: name.as_str().unwrap().into(),
        source: source.as_str().unwrap().into(),
        status: "observed".into(),
        ..Default::default()
    }
}

fn xyz(lon: &Value, lat: &Value) -> [f32; 3] {
    let (x, z) = lon.as_f64().unwrap().to_radians().sin_cos();
    let (y, r) = lat.as_f64().unwrap().to_radians().sin_cos();
    [(r * x) as f32, y as f32, (r * z) as f32]
}

fn atlas() -> Result<(World, [f64; 2])> {
    let ports: Value = serde_json::from_str(include_str!("../maritime/data/ports.json"))?;
    let ais: Value = serde_json::from_str(include_str!("../maritime/data/ais.json"))?;
    let mut world = World {
        view: "atlas".into(),
        ..Default::default()
    };
    for p in ports["ports"].as_array().unwrap() {
        let id = p["id"].as_str().unwrap().to_owned();
        let mut port = node(&p["name"], &ports["source"]);
        port.position = xyz(&p["lon"], &p["lat"]);
        ensure!(world.entities.insert(id, port).is_none(), "duplicate port");
    }
    let mut start = f64::INFINITY;
    let mut end = f64::NEG_INFINITY;
    for v in ais["vessels"].as_array().unwrap() {
        let id = format!("ais:{}", v["mmsi"].as_str().unwrap());
        let mut track = node(&v["name"], &ais["source"]);
        track.kind = "track".into();
        let mut samples = Vec::new();
        for point in v["points"].as_array().unwrap() {
            let t = point[0].as_f64().unwrap();
            start = start.min(t);
            end = end.max(t);
            let [x, y, z] = xyz(&point[1], &point[2]);
            samples.push([t, x.into(), y.into(), z.into()]);
        }
        track.data = json!({"samples":samples});
        ensure!(world.entities.insert(id, track).is_none(), "duplicate MMSI");
    }
    ensure!(end > start, "missing AIS time range");
    // At the last report every track has a real fix.
    world.time = end;
    Ok((world, [start, end]))
}

fn registry() -> Result<World> {
    let data: Value = serde_json::from_str(include_str!("../maritime/data/registry.json"))?;
    let mut world = World {
        view: "graph".into(),
        ..Default::default()
    };
    for edge in data["edges"].as_array().unwrap() {
        let company = format!("company:{}", edge["company_id"].as_str().unwrap());
        let vessel = format!("imo:{}", edge["imo"].as_str().unwrap());
        world
            .entities
            .entry(company.clone())
            .or_insert_with(|| node(&edge["company"], &data["source"]));
        let ship = world
            .entities
            .entry(vessel)
            .or_insert_with(|| node(&edge["name"], &data["source"]));
        ensure!(!ship.links.contains(&company), "duplicate registry edge");
        ship.links.push(company);
    }
    analysis::layout(&mut world, STEPS)?;
    Ok(world)
}

// Discard a warm-up. Drop the returned value outside each timed interval.
fn measure<T>(mut op: impl FnMut(usize) -> Result<T>) -> Result<Value> {
    black_box(op(0)?);
    let mut ms = Vec::with_capacity(RUNS);
    for i in 0..RUNS {
        let start = Instant::now();
        let result = black_box(op(i)?);
        ms.push(start.elapsed().as_secs_f64() * 1000.);
        drop(result);
    }
    ms.sort_by(f64::total_cmp);
    Ok(json!({"p50_ms":ms[RUNS/2], "p95_ms":ms[(RUNS*95).div_ceil(100)-1]}))
}

fn profile(mut world: World, range: Option<[f64; 2]>) -> Result<Value> {
    validate(&world)?;
    let bytes = serde_json::to_vec(&world)?;
    ensure!(
        serde_json::from_slice::<World>(&bytes)? == world,
        "snapshot mismatch"
    );
    let build = || scene::build(&world, W, H);
    let scene = build();
    ensure!(
        !scene.truncated && !scene.vertices.is_empty(),
        "incomplete scene"
    );
    let pixels = gpu::render(&scene, W, H)?;
    ensure!(
        pixels.len() == (W * H * 4) as usize
            && pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel != &pixels[..4]),
        "missing or uniform readback"
    );
    let mut report = json!({
        "entities":world.entities.len(),
        "links":world.entities.values().map(|e| e.links.len()).sum::<usize>(),
        "points":scene.points.len(),
        "triangles":scene.vertices.len()/3,
        "snapshot_bytes":bytes.len(),
        "encode":measure(|_| Ok(serde_json::to_vec(&world)?))?,
        "decode":measure(|_| Ok(serde_json::from_slice::<World>(&bytes)?))?,
        "projection":measure(|_| Ok(build()))?,
        "render":measure(|_| gpu::render(&scene,W,H))?,
        "frame":measure(|_| gpu::render(&build(),W,H))?,
    });
    #[cfg(target_os = "macos")]
    {
        report["metal"] = metal::sample(|| gpu::render(&scene, W, H))?;
    }
    let mut renderer = gpu::Headless::new()?;
    ensure!(
        renderer.render(&scene, W, H)? == pixels,
        "reused renderer mismatch"
    );
    report["reused_render"] = measure(|_| renderer.render(&scene, W, H))?;
    report["reused_frame"] = measure(|_| renderer.render(&build(), W, H))?;
    if let Some([start, end]) = range {
        let mut seek = |i: usize| {
            // Visit the entire range in non-sequential order.
            world.time = start + (end - start) * ((i * 11) % RUNS) as f64 / (RUNS - 1) as f64;
            scene::build(&world, W, H)
        };
        report["seek_to_scene"] = measure(|i| Ok(seek(i)))?;
        report["seek_to_frame"] = measure(|i| gpu::render(&seek(i), W, H))?;
        report["reused_seek_to_frame"] = measure(|i| renderer.render(&seek(i), W, H))?;
    } else {
        // The solver reseeds from sorted IDs on every call.
        report["layout"] = measure(|_| analysis::layout(&mut world, STEPS))?;
        ensure!(serde_json::to_vec(&world)? == bytes, "layout drift");
    }
    Ok(report)
}

pub fn run() -> Result<()> {
    let (world, range) = atlas()?;
    let report = json!({
        "runs":RUNS, "size":[W,H], "layout_steps":STEPS,
        "atlas":profile(world,Some(range))?,
        "registry":profile(registry()?,None)?,
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
