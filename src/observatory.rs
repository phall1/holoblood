//! Use exactly the same evidence model in the local agent and browser.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

#[derive(clap::Args)]
pub struct Args {
    /// Directory containing ais, ports, registry and sanctions JSON snapshots.
    #[arg(long, default_value = "maritime/data")]
    data: PathBuf,
    /// Create a self-contained HTML workspace.
    #[arg(short, long)]
    out: Option<PathBuf>,
    /// Entity ID to inspect, e.g. imo: followed by seven digits.
    #[arg(long)]
    from: Option<String>,
    /// Find the shortest documentary path to this entity.
    #[arg(long, requires = "from")]
    to: Option<String>,
    /// Restrict path evidence to effective time (Unix seconds).
    #[arg(long)]
    at: Option<i64>,
    /// Require evidence fetched by this time (Unix seconds).
    #[arg(long)]
    known_at: Option<i64>,
    /// Omit these sources from traversal.
    #[arg(long,value_delimiter=',',value_parser=["registry","sanctions"])]
    exclude: Vec<String>,
    /// Allow paths through shared sanctions regimes.
    #[arg(long)]
    include_regimes: bool,
    /// Add derived links to the nearest port within 25 km of each last AIS fix.
    #[arg(long)]
    proximity: bool,
    /// Freeze a prefiltered export; never subscribe to a local feed.
    #[arg(long, requires = "out")]
    offline: bool,
}

const MODEL: &str = concat!(
    include_str!("../maritime/paths.js"),
    "\n",
    include_str!("../maritime/spatial.js"),
    "\n",
    include_str!("../maritime/world.js")
);

fn inspect(bundle: &str) -> Result<Value> {
    let program = format!("{MODEL}\n{}", include_str!("../maritime/query.js"));
    let mut child = Command::new("node")
        .args(["--input-type=module", "-e", &program])
        .env_remove("NODE_OPTIONS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("holo observe requires Node.js 20+ on PATH")?;
    let written = child.stdin.take().unwrap().write_all(bundle.as_bytes());
    let result = child.wait_with_output()?;
    ensure!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr).trim()
    );
    written?;
    Ok(serde_json::from_slice(&result.stdout)?)
}

fn page(bundle: &str) -> String {
    let html = include_str!("../maritime/page.html");
    let land = include_str!("../maritime/coast.json");
    let atlas = include_str!("../maritime/atlas.json");
    let map = include_str!("../maritime/map.js");
    let graph = include_str!("../maritime/graph.js");
    let host = include_str!("../maritime/host.js");
    let data = bundle.replace('<', "\\u003c");
    html.replace(
        "<!--APP-->",
        &format!(
            r#"<script type="application/json" id="bundle">{data}</script>
<script type="module">
{MODEL}
{map}
{graph}
{host}
startObservatory(JSON.parse(document.getElementById("bundle").textContent),{land},{atlas});
</script>"#
        ),
    )
}

pub(super) fn snapshots(directory: &std::path::Path) -> Result<Value> {
    let mut data = json!({});
    for key in ["ais", "registry", "sanctions", "ports"] {
        let path = directory.join(format!("{key}.json"));
        let source = super::input(path.to_str().context("expected UTF-8 data path")?)
            .with_context(|| format!("reading {}", path.display()))?;
        data[key] = holorune::parse_unique(source.as_bytes())
            .with_context(|| format!("parsing {}", path.display()))?;
    }
    Ok(data)
}

pub fn run(args: Args) -> Result<Value> {
    let data = snapshots(&args.data)?;
    let query = json!({"from":args.from,"to":args.to,"time":args.at,"knownAt":args.known_at,
        "excludeSources":args.exclude,"includeRegimes":args.include_regimes,"proximity":args.proximity,"scoped":args.offline});
    let mut bundle = json!({"data":data,"query":query});
    let mut report = inspect(&bundle.to_string())?;
    if let Some(path) = args.out {
        ensure!(
            report["vessels"] != 0 || (args.offline && report["ports"] != 0),
            "no records available for this cutoff"
        );
        for key in ["ais", "registry", "sanctions", "ports"] {
            if report["sources"][key]["withheld"] == true {
                bundle["data"][key] = report["sources"][key].clone();
            }
        }
        let content = page(&bundle.to_string());
        report["file"] = json!(path);
        report["bytes"] = json!(content.len());
        super::artifact::write_exports(vec![(path, content.into_bytes())])?;
    }
    Ok(report)
}
