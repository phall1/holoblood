//! Newline-delimited MCP for one session selected by the local operator.
use crate::{analysis, api, scene, store::Store};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
};

const MAX_LINE: u64 = 1024 * 1024;
const MAX_SIDE: u32 = 2048;

pub fn serve(root: PathBuf, name: String) -> Result<()> {
    run(
        &Store::new(root),
        &name,
        io::stdin().lock(),
        io::stdout().lock(),
    )
}

fn run(store: &Store, name: &str, mut input: impl BufRead, mut output: impl Write) -> Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = input
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(());
        }
        let reply = if n as u64 > MAX_LINE {
            // Discard the entire frame, including any request-shaped suffix.
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            error(Value::Null, -32600, "Request exceeds 1 MiB")
        } else {
            let Some(reply) = handle(store, name, &line) else {
                continue;
            };
            reply
        };
        serde_json::to_writer(&mut output, &reply)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn handle(store: &Store, session: &str, line: &[u8]) -> Option<Value> {
    let Ok(req) = holorune_core::parse_unique::<Value>(line) else {
        return Some(error(Value::Null, -32700, "Parse error"));
    };
    if req["jsonrpc"] != "2.0" || !req["method"].is_string() {
        return Some(error(Value::Null, -32600, "Invalid request"));
    }
    // Notifications (including initialized and cancelled) never invoke tools.
    let id = req.get("id")?.clone();
    if !matches!(id, Value::String(_) | Value::Number(_)) {
        return Some(error(Value::Null, -32600, "Invalid request id"));
    }
    let params = &req["params"];
    let result = match req["method"].as_str()? {
        "initialize" => initialize(&params["protocolVersion"]),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => match parse_call(params) {
            Ok(call) => invoke(store, session, call, &id).unwrap_or_else(
                |err| json!({"isError":true,"content":[{"type":"text","text":err.to_string()}]}),
            ),
            Err(err) => return Some(error(id, -32602, &err.to_string())),
        },
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn initialize(requested: &Value) -> Value {
    let version = requested
        .as_str()
        .filter(|v| matches!(*v, "2024-11-05" | "2025-03-26" | "2025-06-18"))
        .unwrap_or("2025-11-25");
    json!({
        "protocolVersion":version,
        "capabilities":{"tools":{}},
        "serverInfo":{"name":"holorune","version":env!("CARGO_PKG_VERSION")}
    })
}

fn tools() -> Value {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        json!({"name":name,"description":description,"inputSchema":{
            "type":"object","properties":properties,"required":required,"additionalProperties":false
        }})
    };
    let key = json!({"key":{"type":"string","description":"Snapshot name within this session"}});
    let side = json!({"type":"integer","minimum":1,"maximum":MAX_SIDE});
    let frame = json!({"width":side,"height":side});
    json!([
        tool(
            "guide",
            "Discover the Psychoscript world API and .holo programs.",
            json!({}),
            &[]
        ),
        tool(
            "script",
            "Run Psychoscript in this session. Set dry_run to validate without saving.",
            json!({"code":{"type":"string"},"dry_run":{"type":"boolean","default":false}}),
            &["code"]
        ),
        tool("read", "Read the current world as JSON.", json!({}), &[]),
        tool(
            "run",
            crate::operations::GUIDE,
            json!({"plan":{"type":"object","required":["steps"],"additionalProperties":false,
                "properties":{"steps":{"type":"array","minItems":1,"maxItems":64,"items":{"type":"object","required":["op","input"]}},
                "create":{"type":"boolean"},"expect":{"type":"integer","minimum":0},"dry_run":{"type":"boolean"}}}}),
            &["plan"]
        ),
        tool(
            "inspect",
            "Inspect projected visibility, labels and links (default 960 × 540).",
            frame.clone(),
            &[]
        ),
        tool(
            "query",
            "Find entities matching all filters. See guide for filter syntax.",
            json!({"filter":{"type":"object","default":{}}}),
            &[]
        ),
        tool(
            "diff",
            "Compare a snapshot to the current world. Defaults to the previous revision.",
            json!({"key":{"type":"string","default":"previous","maxLength":100}}),
            &[]
        ),
        tool(
            "snapshot",
            "Save this world under a snapshot key.",
            key.clone(),
            &["key"]
        ),
        tool(
            "restore",
            "Replace this world from a named snapshot.",
            key,
            &["key"]
        ),
        tool(
            "preview",
            "Render this world as an inline PNG (default 960 × 540).",
            frame,
            &[]
        ),
        tool(
            "compose",
            "Compile a linked multi-view recipe with inline rows. Returns validation statistics, and optionally a standalone interactive HTML resource. No filesystem access.",
            json!({"recipe":{"type":"object"},"html":{"type":"boolean","default":false}}),
            &["recipe"]
        ),
        tool(
            "materialize",
            "Evaluate one inline .holo frame without accessing the session. Returns a receipt and summary. Set preview to render x/y/z as a PNG (default 960 × 540).",
            json!({
                "program":{"type":"object","description":"Inline .holo JSON object. Entire request limited to 1 MiB."},
                "inputs":{"type":"object","additionalProperties":{"type":"number"},"default":{}},
                "time":{"type":"number","description":"Time in seconds","default":0},
                "preview":{"type":"boolean","default":false},
                "width":side,"height":side
            }),
            &["program"]
        )
    ])
}

#[derive(Deserialize)]
#[serde(tag = "name", rename_all = "snake_case", deny_unknown_fields)]
enum Call {
    Guide {},
    Script {
        code: String,
        #[serde(default)]
        dry_run: bool,
    },
    Read {},
    Run {
        plan: crate::operations::Plan,
    },
    Inspect(Frame),
    Query {
        #[serde(default)]
        filter: serde_json::Map<String, Value>,
    },
    Diff {
        #[serde(default = "previous")]
        key: String,
    },
    Snapshot {
        key: String,
    },
    Restore {
        key: String,
    },
    Preview(Frame),
    Compose {
        recipe: Value,
        #[serde(default)]
        html: bool,
    },
    Materialize(Materialize),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Materialize {
    program: serde_json::Map<String, Value>,
    #[serde(default)]
    inputs: BTreeMap<String, f64>,
    #[serde(default)]
    time: f64,
    #[serde(default)]
    preview: bool,
    #[serde(default = "default_width")]
    width: u32,
    #[serde(default = "default_height")]
    height: u32,
}

fn previous() -> String {
    "previous".into()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    #[serde(default = "default_width")]
    width: u32,
    #[serde(default = "default_height")]
    height: u32,
}

impl Frame {
    fn dimensions(self) -> Result<(u32, u32)> {
        ensure!(
            (1..=MAX_SIDE).contains(&self.width) && (1..=MAX_SIDE).contains(&self.height),
            "Frame dimensions must be between 1 and {MAX_SIDE}"
        );
        Ok((self.width, self.height))
    }
}

fn default_width() -> u32 {
    960
}

fn default_height() -> u32 {
    540
}

fn parse_call(params: &Value) -> Result<Call> {
    let mut args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    ensure!(
        args.is_object() && args.get("name").is_none(),
        "Invalid tool arguments"
    );
    args["name"] = params["name"].clone();
    Ok(serde_json::from_value(args)?)
}

fn invoke(store: &Store, session: &str, call: Call, id: &Value) -> Result<Value> {
    match call {
        Call::Inspect(frame) => inspect(store, session, frame),
        Call::Query { filter } => query(store, session, Value::Object(filter)),
        Call::Diff { key } => diff(store, session, &key),
        Call::Preview(frame) => preview(store, session, frame),
        Call::Materialize(args) => materialize(args),
        Call::Compose { recipe, html } => compose(recipe, html),
        Call::Guide {} => Ok(text(api::guide())),
        Call::Run { plan } => {
            crate::operations::run_checked(store, session, plan, MAX_LINE as usize, |receipt| {
                let response = json!({"jsonrpc":"2.0","id":id,"result":text(receipt.clone())});
                ensure!(
                    serde_json::to_vec(&response)?.len() < MAX_LINE as usize,
                    "encoded run response exceeds 1 MiB"
                );
                Ok(())
            })
            .map(text)
            .map_err(|e| anyhow::anyhow!("{e:#}"))
        }
        Call::Script { code, dry_run } => api::apply(store, session, &code, dry_run).map(text),
        Call::Read {} => store
            .load(session)
            .map(|world| text(api::describe_world(&world))),
        Call::Snapshot { key } => store
            .snapshot(session, &key)
            .map(|()| text(json!({"snapshot":key}))),
        Call::Restore { key } => store
            .restore(session, &key)
            .map(|world| text(json!({"restored":key,"revision":world.revision}))),
    }
}

fn inspect(store: &Store, session: &str, frame: Frame) -> Result<Value> {
    let (width, height) = frame.dimensions()?;
    let world = store.load(session)?;
    let scene = scene::build(&world, width, height);
    analysis_result(analysis::inspect(&world, &scene, width, height))
}

fn query(store: &Store, session: &str, filter: Value) -> Result<Value> {
    analysis_result(analysis::query(&store.load(session)?, &filter)?)
}

fn diff(store: &Store, session: &str, key: &str) -> Result<Value> {
    let (before, current) = store.comparison(session, key)?;
    analysis_result(analysis::diff(&before, &current))
}

fn preview(store: &Store, session: &str, frame: Frame) -> Result<Value> {
    let (width, height) = frame.dimensions()?;
    let png = api::preview(&store.load(session)?, width, height)?;
    Ok(json!({"content":[image(png)]}))
}

fn image(png: Vec<u8>) -> Value {
    json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(png)})
}

fn compose(recipe: Value, html: bool) -> Result<Value> {
    let package = crate::compose::compile(recipe).map_err(|e| anyhow::anyhow!("{e:#}"))?;
    let mut result = text(package.report());
    if html {
        result["content"].as_array_mut().unwrap().push(json!({
            "type":"resource","resource":{"uri":"holorune://composition/view.html","mimeType":"text/html","text":package.html()?}
        }));
    }
    Ok(result)
}

fn materialize(args: Materialize) -> Result<Value> {
    let (width, height) = Frame {
        width: args.width,
        height: args.height,
    }
    .dimensions()?;
    let program = Value::Object(args.program);
    let mut engine = holorune_core::Engine::default();
    let receipt = engine
        .load_str(&program.to_string())
        .map_err(anyhow::Error::msg)?;
    let outputs = engine
        .frame(args.time, &args.inputs)
        .map_err(anyhow::Error::msg)?;
    let summary = holorune_core::summarize(&outputs);
    let mut report = json!({"receipt":receipt,"outputs":summary});
    let mut images = Vec::new();
    if args.preview {
        let scene = crate::materialize::scene(&outputs, width, height)?;
        report["truncated"] = json!(scene.truncated);
        images.push(image(api::scene_png(&scene, width, height)?));
    }
    let report = report.to_string();
    ensure!(
        report.len() as u64 <= MAX_LINE,
        "Materialization result exceeds 1 MiB"
    );
    let mut content = vec![json!({"type":"text","text":report})];
    content.extend(images);
    Ok(json!({"content":content}))
}

fn analysis_result(value: Value) -> Result<Value> {
    let text = serde_json::to_string(&value)?;
    ensure!(
        text.len() as u64 <= MAX_LINE,
        "Analysis result exceeds 1 MiB; query a smaller subset of entities"
    );
    Ok(json!({"content":[{"type":"text","text":text}]}))
}

fn text(value: Value) -> Value {
    json!({"content":[{"type":"text","text":value.to_string()}]})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::World;

    fn exchange(store: &Store, input: &[u8]) -> Vec<Value> {
        let mut out = Vec::new();
        run(store, "test", input, &mut out).unwrap();
        serde_json::Deserializer::from_slice(&out)
            .into_iter()
            .collect::<serde_json::Result<_>>()
            .unwrap()
    }

    #[test]
    fn resynchronizes_after_bad_frames_and_ignores_notifications() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        let mut input = vec![b' '; MAX_LINE as usize + 1];
        input.extend_from_slice(
            br#"{"jsonrpc":"2.0","id":1,"method":"ping"}
{
{"jsonrpc":"2.0","id":"init","method":"initialize","params":{"protocolVersion":"2025-06-18"}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
"#,
        );
        let replies = exchange(&store, &input);
        assert_eq!(replies.len(), 4);
        assert_eq!(replies[0]["error"]["code"], -32600);
        assert_eq!(replies[1]["error"]["code"], -32700);
        assert_eq!(replies[2]["id"], "init");
        assert_eq!(replies[2]["result"]["protocolVersion"], "2025-06-18");
        let listed = replies[3]["result"]["tools"].as_array().unwrap();
        for name in ["inspect", "query", "diff"] {
            assert!(listed.iter().any(|tool| tool["name"] == name));
        }
        let tool = listed
            .iter()
            .find(|tool| tool["name"] == "materialize")
            .unwrap();
        let schema = &tool["inputSchema"];
        assert_eq!(schema["required"], json!(["program"]));
        assert_eq!(schema["properties"]["program"]["type"], "object");
        assert_eq!(schema["properties"]["preview"]["default"], false);
    }

    fn request(store: &Store, name: &str, args: Value) -> Value {
        let req = json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":name,"arguments":args}});
        exchange(store, req.to_string().as_bytes()).remove(0)
    }

    #[test]
    fn plan_checks_the_encoded_reply_before_publication() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        let mut args = json!({"plan":{"create":true,"steps":[{"op":"script","input":r#"return '"'.repeat(300000);"#}]}});
        let failed = request(&store, "run", args.clone());
        assert!(
            failed["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("encoded run response"),
            "{failed}"
        );
        assert!(store.list().unwrap().is_empty());
        args["plan"]["steps"][0] = json!({"op":"view","input":"graph"});
        let ok = request(&store, "run", args);
        assert!(ok["result"]["isError"].is_null());
        assert_eq!(store.load("test").unwrap().view, "graph");
    }

    #[test]
    fn compose_returns_an_optional_embedded_page() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        let mut args = json!({"recipe":crate::compose::guide()["example"]});
        let reply = request(&store, "compose", args.clone());
        assert_eq!(reply["result"]["content"].as_array().unwrap().len(), 1);
        args["html"] = json!(true);
        let reply = request(&store, "compose", args);
        let resource = &reply["result"]["content"][1]["resource"];
        assert_eq!(resource["mimeType"], "text/html");
        assert!(resource["text"].as_str().unwrap().contains("class Runtime"));
    }

    #[test]
    fn materialize_defaults_to_time_zero_and_no_inputs_or_image() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        let args = json!({"program":{
            "version":1,"size":8,
            "nodes":{"clock":{"op":"time"}},
            "outputs":{"seconds":"clock"}
        }});
        let reply = request(&store, "materialize", args);
        let content = reply["result"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 1);
        let report: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["receipt"]["revision"], 1);
        assert_eq!(report["outputs"]["seconds"]["max"], 0.0);
    }

    #[test]
    fn materialize_summarizes_one_frame_without_a_session() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        let program = json!({
            "version":1,"size":4096,
            "nodes":{
                "bias":{"op":"input","name":"offset"},
                "t":{"op":"time"},
                "value":{"op":"add","args":["bias","t"]},
                "u":{"op":"u"},
                "scaled":{"op":"mul","args":["value","u"]}
            },
            "outputs":{"signal":"scaled"}
        });
        let mut args = json!({"program":program,"time":1.25});
        let missing_input = request(&store, "materialize", args.clone());
        assert_eq!(missing_input["result"]["isError"], true);
        args["inputs"] = json!({"offset":0.5});
        let reply = request(&store, "materialize", args.clone());
        let content = reply["result"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "text");
        let text = content[0]["text"].as_str().unwrap();
        assert!(text.len() < 4096);
        let report: Value = serde_json::from_str(text).unwrap();
        assert!(report["receipt"].is_object());
        assert_eq!(report["outputs"]["signal"]["len"], 4096);
        assert_eq!(report["outputs"]["signal"]["max"], 1.75);

        args["preview"] = json!(true);
        let no_coordinates = request(&store, "materialize", args);
        assert_eq!(no_coordinates["result"]["isError"], true);
        assert_eq!(temp.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn materialize_rejects_invalid_arguments_and_programs() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        for args in [
            json!({}),
            json!({"program":[]}),
            json!({"program":"demo/orbit.holo"}),
            json!({"program":{},"path":"demo/orbit.holo"}),
            json!({"program":{},"inputs":{"speed":[1]}}),
            json!({"program":{},"time":"0"}),
            json!({"program":{},"preview":1}),
        ] {
            assert_eq!(
                request(&store, "materialize", args)["error"]["code"],
                -32602
            );
        }
        let invalid = request(&store, "materialize", json!({"program":{}}));
        assert_eq!(invalid["result"]["isError"], true);
        let oversized = request(
            &store,
            "materialize",
            json!({"program":{},"width":MAX_SIDE+1}),
        );
        assert!(
            oversized["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Frame dimensions")
        );
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn materialize_appends_png_only_when_requested() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        let program: Value = serde_json::from_str(include_str!("../demo/orbit.holo")).unwrap();
        let reply = request(
            &store,
            "materialize",
            json!({
                "program":program,"preview":true,"width":341,"height":192
            }),
        );
        let content = &reply["result"]["content"];
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["mimeType"], "image/png");
        let bytes = STANDARD
            .decode(content[1]["data"].as_str().unwrap())
            .unwrap();
        let reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().size(), (341, 192));
    }

    #[test]
    fn analysis_tools_use_the_selected_session() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        store.create("test", &World::default()).unwrap();
        store.snapshot("test", "empty").unwrap();
        api::apply(&store, "test", r#"world.graph("hub", {});"#, false).unwrap();
        api::apply(&store, "test", r#"world.globe("earth", {});"#, false).unwrap();
        let result = |name: &str, args: Value| -> Value {
            let reply = request(&store, name, args);
            serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
        };
        let report = result("inspect", json!({"width":320}));
        assert_eq!(report["entities"], 2);
        assert_eq!(report["viewport"]["width"], 320);
        assert_eq!(report["viewport"]["height"], 540);
        assert_eq!(
            result("query", json!({"filter":{"kind":"node"}}))["ids"],
            json!(["hub"])
        );
        assert_eq!(result("query", json!({}))["count"], 2);
        assert_eq!(result("diff", json!({}))["added"], json!(["earth"]));
        assert_eq!(result("diff", json!({"key":"previous"}))["from"], 1);
        assert_eq!(
            result("diff", json!({"key":"empty"}))["added"],
            json!(["earth", "hub"])
        );
        assert_eq!(store.load("test").unwrap().revision, 2);
    }

    #[test]
    fn analysis_rejects_invalid_and_oversized_requests() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        store.create("test", &World::default()).unwrap();
        for (name, args) in [
            ("inspect", json!({"height":0})),
            ("inspect", json!({"width":MAX_SIDE+1})),
            ("query", json!({"filter":{"radius":1}})),
            ("diff", json!({"key":"../outside"})),
            ("diff", json!({})),
        ] {
            assert_eq!(
                request(&store, name, args)["result"]["isError"],
                true,
                "{name}"
            );
        }
        assert!(analysis_result(json!("x".repeat(MAX_LINE as usize))).is_err());
    }

    #[test]
    fn tools_are_scoped_and_bounded() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        store.create("test", &World::default()).unwrap();
        let call = |name: &str, args: Value| request(&store, name, args);
        assert_eq!(call("read", json!({"path":"/"}))["error"]["code"], -32602);
        assert_eq!(
            call("preview", json!({"width":null}))["error"]["code"],
            -32602
        );
        assert_eq!(
            call("preview", json!({"height":2049}))["result"]["isError"],
            true
        );
        assert_eq!(
            call("snapshot", json!({"key":"../escape"}))["result"]["isError"],
            true
        );
        let key = json!({"key":"saved"});
        assert!(call("snapshot", key.clone())["result"]["content"].is_array());
        let code = "world.timeline({time:12});";
        let dry = call("script", json!({"code":code,"dry_run":true}));
        assert!(dry["result"]["content"][0]["text"].is_string());
        assert_eq!(store.load("test").unwrap().time, 0.);
        call("script", json!({"code":code}));
        assert_eq!(store.load("test").unwrap().time, 12.);
        assert!(call("restore", key)["result"]["content"].is_array());
        let read = call("read", json!({}));
        let world: World =
            serde_json::from_str(read["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(world.time, 0.);
        assert_eq!(world.revision, 2);
    }
}
