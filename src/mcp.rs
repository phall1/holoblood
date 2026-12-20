//! Newline-delimited MCP for one session selected by the local operator.
use crate::{analysis, api, scene, store::Store};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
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
    let Ok(req) = serde_json::from_slice::<Value>(line) else {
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
            Ok(call) => invoke(store, session, call).unwrap_or_else(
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
            "Discover the Psychoscript world API.",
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

fn invoke(store: &Store, session: &str, call: Call) -> Result<Value> {
    match call {
        Call::Inspect(frame) => inspect(store, session, frame),
        Call::Query { filter } => query(store, session, Value::Object(filter)),
        Call::Diff { key } => diff(store, session, &key),
        Call::Preview(frame) => preview(store, session, frame),
        Call::Guide {} => Ok(text(api::guide())),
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
    Ok(json!({"content":[{"type":"image","mimeType":"image/png","data":STANDARD.encode(png)}]}))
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
    }

    fn request(store: &Store, name: &str, args: Value) -> Value {
        let req = json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":name,"arguments":args}});
        exchange(store, req.to_string().as_bytes()).remove(0)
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
