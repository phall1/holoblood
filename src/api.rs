use crate::{
    analysis, baku, feed, gpu,
    model::{self, World},
    overlay, scene, script,
    store::Store,
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

pub const FORMAT: &str = "holorune.world/1";

pub fn guide() -> Value {
    json!({
        "format":FORMAT,
        "artifact":holorune_core::guide(),
        "compose":crate::compose::guide(),
        "run":crate::operations::GUIDE,
        "style":crate::style::GUIDE,
        "project":crate::projection::GUIDE,
        "case":crate::case::GUIDE,
        "compare":"holo compare RESULT_DIRECTORY -o review.html [--title TITLE --before DATE --after DATE --credit CREDIT]. Run vision/cli.py compare on two authorized images first. The offline review exports annotations to a native run plan.",
        "workspaces":{
            "earth":"npm ci --prefix atlas; node atlas/serve.js WORLD.json. Loopback, remote tiles opt-in.",
            "materials":"npm ci --prefix studio; node studio/render.mjs WORLD.json -o mesh.html",
            "imagery":"uv run --project vision --locked vision/cli.py compare BEFORE AFTER --out DIRECTORY",
            "models":"See perception/README.md for offline OCR, detection, semantic retrieval and research-only segmentation.",
            "landscape":"See geovision/README.md for skyline matching and calibrated pose.",
            "stereo":"See reconstruction/README.md for rectified stereo and the local PLY viewer.",
            "instruments":"uv run instruments/earth.py orbit (or wind) emits a run plan."
        },
        "frames":"holo frames NEW_DIR --times 0,1.5,3 [--width 1600 --height 900 --clean]. A single stored revision, PNGs and manifest.json, one GPU device. holo show --linked or holo capture --linked FILE.png for linked atlas + graph.",
        "path":crate::traversal::GUIDE,
        "nearby":crate::spatial::GUIDE,
        "volume":crate::volume::GUIDE,
        "terrain":crate::terrain::GUIDE,
        "maritime":crate::maritime::GUIDE,
        "observe":{
            "cli":"holo observe [--data maritime/data] [-o page.html [--offline]] [--from ID --to ID] [--exclude registry,sanctions] [--at UNIX_SECONDS] [--known-at UNIX_SECONDS] [--proximity] [--include-regimes]",
            "ids":"imo:NNNNNNN, company:<source id>, port:<source id>, designation:<reference>, regime:<name>. Paths are undirected documentary connections. Shared regime membership is excluded unless --include-regimes.",
            "scope":"Local public records only. A listing is not an AIS fix; proximity is not a port call. Offline by default. See maritime/README.md for feeds, time semantics and limitations."
        },
        "script":script::GUIDE,
        "query":analysis::GUIDE,
        "feed":feed::GUIDE,
        "motion":crate::motion::GUIDE,
        "compute":crate::compute::GUIDE,
        "charts":crate::charts::GUIDE,
        "density":crate::density::GUIDE,
        "baku":baku::GUIDE,
        "views":model::VIEWS,
        "kinds":model::KINDS,
        "evidence":model::STATUSES,
        "entity":model::Entity::default(),
        "camera":model::Camera::default(),
        "coordinates":"Y up, +Z faces camera at yaw 0. Unit globe: [cos(lat)*sin(lon),sin(lat),cos(lat)*cos(lon)]. Timeline seconds. Color #rrggbb.",
        "geometry":"mesh data.points triangle triples; path data.points polyline; track data.samples ordered [seconds,x,y,z]; data.interpolation='step' holds the last fix. data.graph_position [x,y,z] for graph layout. data.graph_only=true excludes physical positions. data.missing=true suppresses unavailable observations; data.uncertainty_km gives an explicit Earth surface radius.",
        "transaction":"Read current session, run one isolated program, validate, compare revision and commit atomically. Use snapshot before larger edits. restore previous undoes one change."
    })
}

/// Agent inspection returns the layer metadata without copying a full binary grid into the VM.
pub fn describe_world(world: &World) -> Value {
    let mut value = json!({"entities":world.entities,"camera":world.camera,"selected":world.selected,"view":world.view,"revision":world.revision,"time":world.time,"speed":world.speed});
    if let Some(d) = &world.density {
        value["density"] = d.summary();
    }
    value["style"] = json!(world.style);
    value
}

pub fn apply(store: &Store, name: &str, code: &str, dry_run: bool) -> Result<Value> {
    let before = store.load(name)?;
    let (mut after, result) = script::execute(&before, code)?;
    after.revision = before.revision;
    model::validate(&after)?;
    let changed = after != before;
    let committed = changed && !dry_run;
    if committed {
        after = store.commit(name, before.revision, &after)?;
    }
    Ok(
        json!({"revision":after.revision,"changed":changed,"committed":committed,"result":result,"diff":analysis::diff(&before,&after)}),
    )
}

pub fn check_size(width: u32, height: u32) -> Result<()> {
    ensure!(
        (1..=8192).contains(&width) && (1..=8192).contains(&height) && width * height <= 16_777_216,
        "invalid frame size (1–8192 per axis, max 16 MP)"
    );
    Ok(())
}

pub fn preview(world: &World, width: u32, height: u32) -> Result<Vec<u8>> {
    png_frame(world, width, height, true)
}

pub fn png_frame(world: &World, width: u32, height: u32, labels: bool) -> Result<Vec<u8>> {
    check_size(width, height)?;
    model::validate(world)?;
    let mut renderer = gpu::Headless::new()?;
    Ok(render_frame(&mut renderer, world, width, height, labels)?.0)
}

/// Render an already validated world. The boolean reports scene truncation.
pub fn render_frame(
    renderer: &mut gpu::Headless,
    world: &World,
    width: u32,
    height: u32,
    labels: bool,
) -> Result<(Vec<u8>, bool)> {
    check_size(width, height)?;
    let scene = scene::build(world, width, height);
    let mut pixels = renderer.render(&scene, width, height)?;
    if labels {
        overlay::paint(&mut pixels, width, height, world, &scene);
    }
    Ok((encode_png(&pixels, width, height)?, scene.truncated))
}

pub fn scene_png(scene: &scene::Scene, width: u32, height: u32) -> Result<Vec<u8>> {
    check_size(width, height)?;
    encode_png(&gpu::render(scene, width, height)?, width, height)
}

fn encode_png(pixels: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    encoder.write_header()?.write_image_data(pixels)?;
    Ok(png)
}
