use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

struct Lab(tempfile::TempDir);

impl Lab {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn run(&self, args: &[&str], input: &str, ok: bool) -> Value {
        let mut child = Command::new(env!("CARGO_BIN_EXE_holo"))
            .arg("--root")
            .arg(self.0.path())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert_eq!(result.status.success(), ok, "{args:?}: {result:?}");
        serde_json::from_slice(if ok { &result.stdout } else { &result.stderr }).unwrap()
    }
    fn cmd(&self, args: &[&str]) -> Value {
        self.run(args, "", true)
    }
}

#[test]
fn agent_session_round_trip() {
    let lab = Lab::new();
    assert_eq!(lab.cmd(&["demo"])["entities"], 46);
    lab.run(&["demo"], "", false);
    lab.cmd(&["snapshot", "before"]);
    let before = lab.cmd(&["export"]);
    for code in [
        "world.remove('earth'); throw Error('stop')",
        "world.graph('ghost',{links:['missing']})",
        "world.put('bad',{kind:'surface',data:{values:[[1,2],[3]]}})",
        "world.put('bad',{kind:'node',status:'observed'})",
        "world.camera({distance:-1})",
    ] {
        lab.run(&["script"], code, false);
    }
    lab.run(&["script", "--dry-run"], "world.remove('earth')", true);
    assert_eq!(lab.cmd(&["export"]), before);
    lab.cmd(&["script", "demo/check.js"]);
    for file in ["graph", "field", "investigation", "room"] {
        lab.cmd(&["script", &format!("demo/{file}.js")]);
        assert!(
            lab.cmd(&["inspect"])["viewport"]["triangles"]
                .as_u64()
                .unwrap()
                > 100
        );
    }
    lab.cmd(&["branch", "copy", "--from", "before"]);
    assert_eq!(lab.cmd(&["-s", "copy", "export"]), before);
    lab.run(
        &["-s", "imported", "import", "-"],
        &before.to_string(),
        true,
    );
    assert_eq!(lab.cmd(&["-s", "imported", "export"]), before);
    lab.cmd(&["restore", "before"]);
    assert_eq!(lab.cmd(&["query", r#"{"kind":"node"}"#])["count"], 18);
}

#[test]
fn ncsx_goal_object_scene() {
    let lab = Lab::new();
    lab.cmd(&["open"]);
    let receipt = lab.cmd(&["script", "demo/ncsx.js"]);
    assert_eq!(receipt["result"]["coils"], 18);
    assert_eq!(receipt["result"]["coil_triangles"], 9216);
    assert_eq!(receipt["result"]["plasma_triangles"], 1728);
    assert_eq!(lab.cmd(&["inspect"])["entities"], 19);
    assert_eq!(lab.cmd(&["query", r#"{"kind":"mesh"}"#])["count"], 19);
    // Re-running replaces its own entities instead of duplicating them.
    lab.cmd(&["script", "demo/ncsx.js"]);
    assert_eq!(lab.cmd(&["inspect"])["entities"], 19);
}

#[test]
fn live_telemetry_measure_and_undo() {
    let lab = Lab::new();
    lab.cmd(&["open"]);
    let batch = json!({"source":"test","tracks":{"a":[[0,0,0,0],[2,2,0,0]],"b":[[0,0,0,0]]}});
    lab.run(&["stream"], &batch.to_string(), true);
    lab.cmd(&["timeline", "--time", "1"]);
    assert_eq!(lab.cmd(&["measure", "a", "b"])["distance"], 1.);
    assert_eq!(lab.cmd(&["timeline", "--time", "1"])["revision"], 2);
    assert_eq!(lab.cmd(&["restore"])["time"], 0.);
    lab.cmd(&["ingest", "demo/quakes.geojson"]);
    assert_eq!(lab.cmd(&["watch", "--once"])["entities"], 4);
}

#[test]
fn rejects_unreadable_nested_data() {
    let lab = Lab::new();
    lab.cmd(&["open"]);
    let mut props = json!({});
    for _ in 0..80 {
        props = json!({"data":props});
    }
    let input = json!({"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[0,0]},"properties":props}]});
    lab.run(&["ingest"], &input.to_string(), false);
    assert_eq!(lab.cmd(&["open"])["revision"], 0);
}

#[test]
fn earth_observations_and_predictions() {
    let lab = Lab::new();
    lab.cmd(&["open"]);
    for file in ["weather", "orbits"] {
        lab.cmd(&["script", &format!("demo/earth/{file}.js")]);
    }
    assert_eq!(lab.cmd(&["query", r#"{"status":"predicted"}"#])["count"], 2);
    assert_eq!(lab.cmd(&["query", r#"{"status":"observed"}"#])["count"], 12);
}
#[test]
#[ignore = "requires a wgpu adapter"]
fn mcp_preview_is_a_png_from_the_active_session() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let lab = Lab::new();
    lab.cmd(&["demo"]);
    let request = json!({"jsonrpc":"2.0","id":42,"method":"tools/call","params":{"name":"preview","arguments":{"width":341,"height":192}}});
    let response = lab.run(&["mcp"], &format!("{request}\n"), true);
    assert_eq!(response["id"], 42);
    let image = &response["result"]["content"][0];
    assert_eq!(image["mimeType"], "image/png");
    let bytes = STANDARD.decode(image["data"].as_str().unwrap()).unwrap();
    let reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    assert_eq!(reader.info().size(), (341, 192));
}

#[test]
fn layout_and_section_are_reversible() {
    let lab = Lab::new();
    lab.cmd(&["demo"]);
    lab.cmd(&["script", "demo/graph.js"]);
    let before = lab.cmd(&["export"]);
    lab.cmd(&["snapshot", "map"]);
    lab.cmd(&["layout"]);
    let depths = |world: Value| {
        world["world"]["entities"]
            .as_object()
            .unwrap()
            .values()
            .filter_map(|e| e["data"]["graph_position"][2].as_f64())
            .collect::<Vec<_>>()
    };
    assert!(depths(lab.cmd(&["export"])).iter().any(|&z| z.abs() > 0.01));
    lab.cmd(&["layout", "--planar"]);
    assert!(depths(lab.cmd(&["export"])).iter().all(|&z| z == 0.));
    lab.cmd(&["slice", "x", "-0.4", "0.4"]);
    lab.cmd(&["explode", "1.5"]);
    lab.cmd(&["restore", "map"]);
    assert_eq!(
        lab.cmd(&["export"])["world"]["entities"],
        before["world"]["entities"]
    );
}
#[test]
fn density_session_shares_counts_between_scripts_and_cli() {
    let lab = Lab::new();
    lab.run(&["density", "--source", "fixture"], "20,30\n20,30\n", true);
    let cell = lab.cmd(&["cell", "20", "30"]);
    assert_eq!(cell["count"], 2);
    assert_eq!(lab.cmd(&["open"])["density"]["nodes"], 2);
    let result = lab.run(
        &["script"],
        "world.select('earth');return world.cell(20,30)",
        true,
    );
    // JavaScript serializes integral doubles as integers.
    for key in ["lon", "lat", "count", "west", "east", "north", "south"] {
        assert_eq!(
            result["result"][key].as_f64().unwrap(),
            cell[key].as_f64().unwrap()
        );
    }
    assert_eq!(lab.cmd(&["inspect"])["density"]["nodes"], 2);
    lab.run(&["locate", "0"], "", false);
    lab.run(
        &["-s", "bad", "density", "--source", "fixture"],
        "20,30\n20,91\n",
        false,
    );
    assert_eq!(lab.cmd(&["list"]), json!(["default"]));
    assert_eq!(lab.cmd(&["branch", "copy"])["density"]["nodes"], 2);
}
