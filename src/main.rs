use anyhow::{Context, Result, ensure};
use clap::{Args, Parser, Subcommand};
use holorune::{
    analysis, api, baku, feed, instruments, mcp,
    model::{World, validate},
    room, scene, script,
    store::Store,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
    time::Duration,
};

mod artifact;
mod observatory;
mod plan;
mod player;
mod sequence;
mod term;

#[derive(Parser)]
#[command(version, about = "HoloRune • programmable visual computing engine")]
struct Cli {
    #[arg(long, default_value = ".holorune", global = true)]
    root: PathBuf,
    #[arg(long, short, default_value = "default", global = true)]
    session: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Execute a native analysis and editing plan atomically. See `holo describe run`.
    Run(plan::Args),
    /// Validate maritime evidence, trace a path, or export the interactive observatory.
    Observe(observatory::Args),
    /// Compile data and linked .holo views into one offline interactive page.
    Compose(artifact::Compose),
    /// Evaluate a portable .holo program without creating a session.
    Eval(artifact::Eval),
    /// Stateful .holo runtime: one JSON request per line over stdio.
    Live,
    /// Play an x/y/z program in Rune and hot-reload saved edits.
    Play {
        file: PathBuf,
        #[arg(long, default_value = "{}", value_parser=artifact::parse_inputs)]
        inputs: holorune::Inputs,
    },
    /// Play an x/y/z program inside a terminal (Kitty graphics), e.g. a phux
    /// pane. Hot-reloads saved edits; JSON objects on piped stdin set inputs.
    Term {
        file: PathBuf,
        #[arg(long, default_value = "{}", value_parser=artifact::parse_inputs)]
        inputs: holorune::Inputs,
        #[arg(long, default_value_t = 20.)]
        fps: f64,
        /// Longest frame side in pixels; the terminal scales it to the pane.
        #[arg(long, default_value_t = 640)]
        max: u32,
    },
    #[command(flatten)]
    Sessions(Sessions),
    #[command(flatten)]
    Edit(Edit),
    #[command(flatten)]
    Readout(Readout),
    /// Count lon,lat CSV or little-endian f32 pairs into a fresh atlas.
    Density {
        #[arg(default_value = "-")]
        file: String,
        #[arg(long)]
        source: String,
        #[arg(long, default_value = "observed")]
        status: String,
        #[arg(long)]
        binary: bool,
    },
    /// Run the live native Rune viewer.
    Show {
        /// Link the atlas and relationship graph side by side.
        #[arg(long)]
        linked: bool,
    },
    /// Capture the full Rune application including the inspector.
    Capture {
        file: PathBuf,
        /// Capture linked atlas and graph panes.
        #[arg(long)]
        linked: bool,
    },
    /// Serve a session over MCP stdio.
    Mcp,
    /// Ingest one JSON batch per line from stdin; emit a receipt per commit.
    Stream,
    /// Emit an NDJSON summary when the session revision changes.
    Watch {
        #[arg(long)]
        once: bool,
    },
}

#[derive(Subcommand)]
enum Sessions {
    /// Create an empty session or resume it without resetting.
    Open,
    List,
    /// Create the Situation Room demo in a fresh session.
    Demo {
        #[arg(long)]
        nodes: Option<u32>,
        #[arg(long, default_value_t = 42, requires = "nodes")]
        seed: u32,
    },
    Snapshot {
        key: String,
    },
    Restore {
        #[arg(default_value = "previous")]
        key: String,
    },
    /// Copy current or saved state to a new independent session.
    Branch {
        name: String,
        #[arg(long)]
        from: Option<String>,
    },
    /// Create a session from a holorune.world/1 JSON file.
    Import {
        file: String,
    },
}

#[derive(Subcommand)]
enum Edit {
    /// Run Psychoscript from a file or stdin (-).
    Script {
        #[arg(default_value = "-")]
        file: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Import a GeoJSON or telemetry batch.
    Ingest {
        #[arg(default_value = "-")]
        file: String,
    },
    /// Read evaluated geometry from a local Baku session.
    Baku {
        source: String,
        #[arg(long)]
        stream: bool,
    },
    Layout {
        #[arg(long)]
        planar: bool,
        #[arg(long, default_value_t = 48)]
        steps: u32,
    },
    Timeline {
        #[arg(long, allow_hyphen_values = true)]
        time: Option<f64>,
        #[arg(long, allow_hyphen_values = true)]
        speed: Option<f64>,
    },
    #[command(allow_negative_numbers = true)]
    Slice {
        axis: String,
        min: f32,
        max: f32,
    },
    Explode {
        factor: f32,
    },
}

#[derive(Args)]
struct Frame {
    #[arg(long, default_value_t = 1600)]
    width: u32,
    #[arg(long, default_value_t = 900)]
    height: u32,
    #[arg(long)]
    time: Option<f64>,
}

#[derive(Subcommand)]
enum Readout {
    /// Read one full-resolution cell in degrees.
    #[command(allow_negative_numbers = true)]
    Cell {
        lon: f64,
        lat: f64,
    },
    /// Reconstruct a simulated node by zero-based ID.
    Locate {
        id: u32,
    },
    /// Render timestamped PNGs from one session revision on one GPU device.
    Frames(sequence::Args),
    Guide,
    Search {
        term: String,
    },
    Describe {
        topic: String,
    },
    Inspect {
        #[command(flatten)]
        frame: Frame,
    },
    Query {
        #[arg(default_value = "{}")]
        filter: String,
    },
    Measure {
        a: String,
        b: String,
    },
    Diff {
        #[arg(default_value = "previous")]
        key: String,
    },
    /// Print portable world JSON to stdout.
    Export,
    /// Save a GPU-rendered PNG.
    Render {
        /// Omit the screen-space labels and header.
        #[arg(long)]
        clean: bool,
        file: PathBuf,
        #[command(flatten)]
        frame: Frame,
    },
}

fn input(file: &str) -> Result<String> {
    let reader: Box<dyn Read> = if file == "-" {
        Box::new(io::stdin())
    } else {
        Box::new(fs::File::open(file).with_context(|| file.to_owned())?)
    };
    let mut data = String::new();
    reader
        .take(32 * 1024 * 1024 + 1)
        .read_to_string(&mut data)?;
    ensure!(data.len() <= 32 * 1024 * 1024, "input exceeds 32 MiB");
    Ok(data)
}

fn summary(name: &str, w: &World) -> Value {
    let mut report = json!({"session":name,"revision":w.revision,"entities":w.entities.len(),"time":w.time,"speed":w.speed,"view":w.view,"selected":w.selected});
    if let Some(d) = &w.density {
        report["density"] = d.summary();
    }
    report
}

fn branch(store: &Store, name: &str, dest: &str, from: Option<String>) -> Result<Value> {
    let world = match from {
        Some(key) => store.read_snapshot(name, &key)?,
        None => store.load(name)?,
    };
    store.create(dest, &world)?;
    Ok(summary(dest, &store.load(dest)?))
}

fn import(store: &Store, name: &str, file: &str) -> Result<()> {
    let data: Value = serde_json::from_str(&input(file)?)?;
    ensure!(data["format"] == api::FORMAT, "unsupported world format");
    store.create(name, &serde_json::from_value(data["world"].clone())?)
}

fn open(store: &Store, name: &str) -> Result<()> {
    if !store.list()?.iter().any(|s| s == name) {
        store.create(name, &World::default())?;
    }
    Ok(())
}

fn sessions(store: &Store, name: &str, cmd: Sessions) -> Result<Value> {
    match cmd {
        Sessions::Open => open(store, name)?,
        Sessions::List => return Ok(json!(store.list()?)),
        Sessions::Demo { nodes, seed } => return demo(store, name, nodes, seed),
        Sessions::Snapshot { key } => store.snapshot(name, &key)?,
        Sessions::Restore { key } => return Ok(summary(name, &store.restore(name, &key)?)),
        Sessions::Branch { name: dest, from } => return branch(store, name, &dest, from),
        Sessions::Import { file } => import(store, name, &file)?,
    }
    Ok(summary(name, &store.load(name)?))
}

fn ingest(store: &Store, name: &str, batch: &str) -> Result<Value> {
    let mut w = store.load(name)?;
    let count = feed::ingest(&mut w, &serde_json::from_str(batch)?)?;
    let saved = store.commit(name, w.revision, &w)?;
    Ok(json!({"ingested":count,"revision":saved.revision}))
}

fn edit(store: &Store, name: &str, cmd: Edit) -> Result<Value> {
    let mut w = store.load(name)?;
    match cmd {
        Edit::Script { file, dry_run } => return api::apply(store, name, &input(&file)?, dry_run),
        Edit::Ingest { file } => return ingest(store, name, &input(&file)?),
        Edit::Baku { source, .. } => {
            baku::import(&mut w, &source)?;
        }
        Edit::Layout { steps, planar } => {
            holorune::operations::arrange(&mut w, steps, planar)?;
        }
        Edit::Timeline { time, speed } => {
            w.time = time.unwrap_or(w.time);
            w.speed = speed.unwrap_or(w.speed);
        }
        Edit::Slice { axis, min, max } => {
            instruments::slice(&mut w, &axis, min, max)?;
        }
        Edit::Explode { factor } => {
            instruments::explode(&mut w, factor)?;
        }
    }
    Ok(summary(name, &store.commit(name, w.revision, &w)?))
}

fn frame_world(store: &Store, name: &str, f: &Frame) -> Result<World> {
    api::check_size(f.width, f.height)?;
    let mut w = store.load(name)?;
    w.time = f.time.unwrap_or(w.time);
    validate(&w)?;
    Ok(w)
}

fn render(store: &Store, name: &str, file: PathBuf, f: Frame, clean: bool) -> Result<Value> {
    let w = frame_world(store, name, &f)?;
    let bytes = api::png_frame(&w, f.width, f.height, !clean)?;
    let mut out = fs::File::create_new(&file).context("choose a new PNG path")?;
    out.write_all(&bytes)?;
    Ok(json!({"file":file,"revision":w.revision,"width":f.width,"height":f.height,"time":w.time}))
}

fn readout(store: &Store, name: &str, cmd: Readout) -> Result<Value> {
    match cmd {
        Readout::Cell { lon, lat } => holorune::density::cell(&store.load(name)?, lon, lat),
        Readout::Locate { id } => locate(store, name, id),
        Readout::Frames(args) => sequence::render(store, name, args),
        Readout::Guide => Ok(api::guide()),
        Readout::Search { term } => {
            let mut guide = api::guide();
            let needle = term.to_lowercase();
            guide.as_object_mut().unwrap().retain(|k, v| {
                k.contains(&needle) || v.to_string().to_lowercase().contains(&needle)
            });
            Ok(guide)
        }
        Readout::Describe { topic } => api::guide()
            .get(topic)
            .cloned()
            .context("unknown topic; run holo guide"),
        Readout::Inspect { frame: f } => {
            let w = frame_world(store, name, &f)?;
            Ok(analysis::inspect(
                &w,
                &scene::build(&w, f.width, f.height),
                f.width,
                f.height,
            ))
        }
        Readout::Render { file, frame, clean } => render(store, name, file, frame, clean),
        Readout::Query { filter } => {
            analysis::query(&store.load(name)?, &serde_json::from_str(&filter)?)
        }
        Readout::Measure { a, b } => instruments::measure(&store.load(name)?, &a, &b),
        Readout::Diff { key } => {
            let (before, current) = store.comparison(name, &key)?;
            Ok(analysis::diff(&before, &current))
        }
        Readout::Export => Ok(json!({"format":api::FORMAT,"world":store.load(name)?})),
    }
}

fn emit(value: &Value) -> Result<()> {
    writeln!(io::stdout().lock(), "{value}")?;
    Ok(())
}

fn stream(store: &Store, name: &str) -> Result<()> {
    let mut reader = io::stdin().lock();
    loop {
        let mut line = String::new();
        let n = reader
            .by_ref()
            .take(8 * 1024 * 1024 + 1)
            .read_line(&mut line)?;
        if n == 0 {
            return Ok(());
        }
        ensure!(n <= 8 * 1024 * 1024, "batch exceeds 8 MiB");
        emit(&ingest(store, name, &line)?)?;
    }
}

fn watch(store: &Store, name: &str, once: bool) -> Result<()> {
    let mut cursor = holorune::store::Cursor::default();
    loop {
        if let Some(w) = cursor.read(store, name)? {
            emit(&summary(name, &w))?;
        }
        if once {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn demo(store: &Store, name: &str, nodes: Option<u32>, seed: u32) -> Result<Value> {
    let (mut world, _) = script::execute(&World::default(), include_str!("../demo/room.js"))?;
    let start = std::time::Instant::now();
    if let Some(count) = nodes {
        world.density = Some(holorune::density::Density::synthetic(count, seed)?);
        world
            .entities
            .get_mut("earth")
            .context("missing globe")?
            .data = json!({"land":false});
        world.selected = None;
    }
    save_atlas(store, name, &world, start)
}

fn save_atlas(store: &Store, name: &str, w: &World, start: std::time::Instant) -> Result<Value> {
    let elapsed = start.elapsed().as_secs_f64();
    store.create(name, w)?;
    let mut report = summary(name, w);
    if w.density.is_some() {
        report["aggregation_seconds"] = json!(elapsed);
    }
    Ok(report)
}

fn load_density(
    store: &Store,
    name: &str,
    file: &str,
    source: String,
    status: String,
    binary: bool,
) -> Result<Value> {
    let input: Box<dyn Read> = if file == "-" {
        Box::new(io::stdin())
    } else {
        Box::new(fs::File::open(file)?)
    };
    let start = std::time::Instant::now();
    let layer = holorune::density::Density::ingest(
        io::BufReader::with_capacity(1 << 20, input),
        binary,
        source,
        status,
    )?;
    let (mut w, _) = script::execute(
        &World::default(),
        "world.globe('earth',{color:'#237491',data:{land:false}});world.view('atlas');",
    )?;
    w.density = Some(layer);
    save_atlas(store, name, &w, start)
}

fn locate(store: &Store, name: &str, id: u32) -> Result<Value> {
    store
        .load(name)?
        .density
        .context("no density layer")?
        .locate(id)
}

fn run(cli: Cli) -> Result<()> {
    let store = Store::new(cli.root.clone());
    let name = &cli.session;
    let value = match cli.command {
        Command::Eval(args) => artifact::eval(args)?,
        Command::Compose(args) => artifact::compose(args)?,
        Command::Observe(args) => observatory::run(args)?,
        Command::Run(args) => return plan::run(&store, name, args),
        Command::Live => return artifact::live(),
        Command::Play { file, inputs } => return player::play(file, inputs),
        Command::Term {
            file,
            inputs,
            fps,
            max,
        } => return term::term(file, inputs, fps, max),
        Command::Density {
            file,
            source,
            status,
            binary,
        } => load_density(&store, name, &file, source, status, binary)?,
        Command::Sessions(c) => sessions(&store, name, c)?,
        Command::Edit(Edit::Baku {
            source,
            stream: true,
        }) => return baku::stream(&store, name, &source, io::stdin().lock()),
        Command::Edit(c) => edit(&store, name, c)?,
        Command::Readout(c) => readout(&store, name, c)?,
        Command::Show { linked: false } => return room::run(cli.root, cli.session),
        Command::Show { linked: true } => return room::run_linked(cli.root, cli.session),
        Command::Capture { file, linked } => return capture(cli.root, cli.session, file, linked),
        Command::Mcp => return mcp::serve(cli.root, cli.session),
        Command::Stream => return stream(&store, name),
        Command::Watch { once } => return watch(&store, name, once),
    };
    emit(&value)
}

fn capture(root: PathBuf, session: String, file: PathBuf, linked: bool) -> Result<()> {
    ensure!(!file.try_exists()?, "choose a new capture path");
    if linked {
        room::capture_linked(root, session, file)
    } else {
        room::capture(root, session, file)
    }
}

fn main() -> std::process::ExitCode {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("{}", json!({"error":format!("{e:#}")}));
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
