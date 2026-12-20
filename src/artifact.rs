use anyhow::Result;
use clap::Args;
use holorune::{Engine, Inputs, api, materialize, summarize};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
};

#[derive(Args)]
pub struct Compose {
    /// JSON recipe or - for stdin.
    file: String,
    /// Separate JSON array of records (instead of inline rows).
    #[arg(long)]
    data: Option<String>,
    /// Create this offline HTML file. Omit to validate and inspect only.
    #[arg(short, long)]
    out: Option<PathBuf>,
}

pub fn compose(args: Compose) -> Result<Value> {
    let read = |file: &str| -> Result<Value> {
        Ok(holorune::parse_unique(super::input(file)?.as_bytes())?)
    };
    let mut value = read(&args.file)?;
    if let Some(file) = args.data {
        anyhow::ensure!(
            value.is_object() && value.get("rows").is_none(),
            "use either inline rows or --data"
        );
        value["rows"] = read(&file)?;
    }
    let package = holorune::compose::compile(value)?;
    let mut report = package.report();
    if let Some(path) = args.out {
        let html = package.html()?;
        report["bytes"] = json!(html.len());
        report["file"] = json!(path);
        write_exports(vec![(path, html.into_bytes())])?;
    }
    Ok(report)
}

#[derive(Args)]
pub struct Eval {
    #[arg(default_value = "-")]
    file: String,
    #[arg(long, default_value_t = 0.)]
    time: f64,
    /// JSON object of named scalar values.
    #[arg(long, default_value = "{}", value_parser=parse_inputs)]
    inputs: Inputs,
    #[arg(long)]
    png: Option<PathBuf>,
    #[arg(long)]
    wav: Option<PathBuf>,
    /// Include structural addresses, clock and state in the receipt.
    #[arg(long)]
    inspect: bool,
}

pub fn parse_inputs(source: &str) -> Result<Inputs, String> {
    holorune::parse_unique(source.as_bytes()).map_err(|e| e.to_string())
}

pub fn eval(args: Eval) -> Result<Value> {
    let mut engine = Engine::default();
    let receipt = engine
        .load_str(&super::input(&args.file)?)
        .map_err(anyhow::Error::msg)?;
    let outputs = engine
        .frame(args.time, &args.inputs)
        .map_err(anyhow::Error::msg)?;
    let mut report = json!({"receipt":receipt,"outputs":summarize(&outputs)});
    if args.inspect {
        report["inspect"] = engine.inspect().map_err(anyhow::Error::msg)?;
    }
    export(&outputs, args.png, args.wav, &mut report)?;
    Ok(report)
}

fn export(
    outputs: &holorune::Outputs,
    png: Option<PathBuf>,
    wav: Option<PathBuf>,
    report: &mut Value,
) -> Result<()> {
    let mut files = vec![];
    if let Some(path) = png {
        let scene = materialize::scene(outputs, 1600, 1000)?;
        report["truncated"] = json!(scene.truncated);
        files.push((path, api::scene_png(&scene, 1600, 1000)?));
    }
    if let Some(path) = wav {
        files.push((path, materialize::wav(outputs, 48000)?));
    }
    write_exports(files)
}

pub(super) fn write_exports(files: Vec<(PathBuf, Vec<u8>)>) -> Result<()> {
    let mut opened = Vec::new();
    for (path, bytes) in files {
        match File::create_new(&path) {
            Ok(file) => opened.push((path, file, bytes)),
            Err(err) => {
                for (created, _, _) in opened {
                    let _ = std::fs::remove_file(created);
                }
                return Err(err.into());
            }
        }
    }
    for (_, file, bytes) in &mut opened {
        if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
            for (created, _, _) in opened {
                let _ = std::fs::remove_file(created);
            }
            return Err(error.into());
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Load {
        revision: u64,
        program: Value,
    },
    Patch {
        edit: Value,
    },
    Checkpoint,
    Sample {
        #[serde(default)]
        time: f64,
        #[serde(default)]
        inputs: Inputs,
        #[serde(default)]
        advance: bool,
    },
    Inspect,
    Export,
    Guide,
}

fn handle(engine: &mut Engine, line: &str) -> Result<Value> {
    let request: Request = holorune::parse_unique(line.as_bytes())?;
    Ok(match request {
        Request::Guide => holorune::guide(),
        Request::Patch { edit } => json!(engine.patch(&edit).map_err(anyhow::Error::msg)?),
        Request::Checkpoint => {
            serde_json::from_str(&engine.checkpoint().map_err(anyhow::Error::msg)?)?
        }
        Request::Load { revision, program } => json!(
            engine
                .replace(revision, &program.to_string())
                .map_err(anyhow::Error::msg)?
        ),
        Request::Inspect => engine.inspect().map_err(anyhow::Error::msg)?,
        Request::Export => serde_json::from_str(&engine.export().map_err(anyhow::Error::msg)?)?,
        Request::Sample {
            time,
            inputs,
            advance,
        } => return sample(engine, time, inputs, advance),
    })
}

fn sample(engine: &mut Engine, time: f64, inputs: Inputs, advance: bool) -> Result<Value> {
    let outputs = if advance {
        engine.step(time, &inputs)
    } else {
        engine.frame(time, &inputs)
    }
    .map_err(anyhow::Error::msg)?;
    Ok(
        json!({"revision":engine.revision(),"evaluated":engine.evaluated(),"outputs":summarize(&outputs),"state":engine.state()}),
    )
}

pub fn live() -> Result<()> {
    let mut engine = Engine::default();
    let mut reader = io::stdin().lock();
    let mut out = io::stdout().lock();
    loop {
        let mut line = String::new();
        let bytes = reader.by_ref().take(1_100_001).read_line(&mut line)?;
        if bytes == 0 {
            return Ok(());
        }
        let result = if bytes > 1_100_000 {
            if !line.ends_with('\n') {
                reader.skip_until(b'\n')?;
            }
            Err(anyhow::anyhow!("oversized live request"))
        } else {
            handle(&mut engine, &line)
        };
        let response =
            result.unwrap_or_else(|e| json!({"error":e.to_string(),"revision":engine.revision()}));
        writeln!(out, "{response}")?;
        out.flush()?;
    }
}
