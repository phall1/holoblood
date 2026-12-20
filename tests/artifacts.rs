#![cfg(feature = "cli")]

use serde_json::Value;
use std::{
    fs,
    io::{Cursor, Write},
    process::{Command, Output, Stdio},
};

const ORBIT: &str = "demo/orbit.holo";

#[test]
fn live_rejects_stale_writes_and_retains_phase_after_a_patch() {
    let program: Value = serde_json::from_str(include_str!("../demo/feedback.holo")).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_holo"))
        .arg("live")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let requests = [
        serde_json::json!({"op":"load","revision":0,"program":program}),
        serde_json::json!({"op":"sample","inputs":{"speed":1},"advance":true}),
        serde_json::json!({"op":"load","revision":0,"program":program}),
        serde_json::json!({"op":"patch","edit":{"expect":{"new":null},"nodes":{"new":{"op":"const","value":4}}}}),
        serde_json::json!({"op":"checkpoint"}),
        serde_json::json!({"op":"sample","inputs":{"speed":1}}),
    ];
    let mut stdin = child.stdin.take().unwrap();
    for request in requests {
        writeln!(stdin, "{request}").unwrap();
    }
    drop(stdin);
    let reply = child.wait_with_output().unwrap();
    assert!(reply.status.success());
    let rows: Vec<Value> = serde_json::Deserializer::from_slice(&reply.stdout)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(rows[0]["revision"], 1);
    assert_eq!(rows[1]["state"]["angle"], 1.);
    assert!(rows[2]["error"].as_str().unwrap().contains("stale"));
    assert_eq!(rows[3]["revision"], 2);
    assert_eq!(rows[4]["nodes"]["phase"]["value"], 1.);
    assert_eq!(rows[5]["outputs"]["phase"]["min"], 1.);
}
const RESONANCE: &str = "demo/resonance.holo";
const PROGRAM: &str = r#"{
    "version":1, "size":8,
    "nodes":{
        "x":{"op":"input","name":"foo"},
        "u":{"op":"u"},
        "v":{"op":"mul","args":["x","u"]}
    },
    "outputs":{"y":"v"}
}"#;

fn run(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_holo"))
        .arg("eval")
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
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn eval(args: &[&str], stdin: &str) -> Value {
    let out = run(args, stdin);
    assert!(out.status.success(), "{args:?}: {out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn orbit_reports_receipt_and_coordinates() {
    let result = eval(&[ORBIT, "--time", "0"], "");
    for key in ["revision", "changed", "reused"] {
        assert!(!result["receipt"][key].is_null(), "missing {key}");
    }
    for axis in ["x", "y", "z"] {
        let summary = &result["outputs"][axis];
        assert_eq!(summary["len"], 4096);
        assert!(summary["min"].as_f64().unwrap() < 0.0);
        assert!(summary["max"].as_f64().unwrap() > 0.0);
    }
    let later = eval(&[ORBIT, "--time", "1"], "");
    assert_ne!(result["outputs"]["z"]["max"], later["outputs"]["z"]["max"]);
}

#[test]
fn stdin_scalar_scales_output() {
    let peak = |inputs| {
        let result = eval(&["-", "--inputs", inputs], PROGRAM);
        let y = &result["outputs"]["y"];
        assert_eq!(y["len"], 8);
        y["max"].as_f64().unwrap()
    };
    let unit = peak(r#"{"foo":1}"#);
    assert!(unit > 0.0);
    assert_eq!(peak(r#"{"foo":0.5}"#), unit * 0.5);
}

#[test]
fn stdin_rejects_invalid_programs_and_non_scalar_inputs() {
    let args = ["-", "--inputs", r#"{"foo":1}"#];
    let dangling = PROGRAM.replace(r#""y":"v""#, r#""y":"missing""#);
    for invalid in ["{", "{}", &dangling] {
        assert!(!run(&args, invalid).status.success(), "{invalid}");
    }
    for inputs in ["[]", r#"{"foo":[1]}"#, r#"{"foo":"1"}"#] {
        assert!(
            !run(&["-", "--inputs", inputs], PROGRAM).status.success(),
            "{inputs}"
        );
    }
}

#[test]
fn oversized_live_line_resynchronizes_without_applying_its_suffix() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_holo"))
        .arg("live")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(
        stdin,
        "{}{{\"op\":\"guide\"}}\n{{\"op\":\"guide\"}}",
        " ".repeat(1_100_001)
    )
    .unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let rows: Vec<Value> = serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["error"], "oversized live request");
    assert_eq!(rows[1]["format"], ".holo");
}

fn export(program: &str, flag: &str, name: &str) -> (Value, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    let args = [program, flag, path.to_str().unwrap()];
    let result = eval(&args, "");
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, b"keep").unwrap();
    assert!(!run(&args, "").status.success());
    assert_eq!(fs::read(path).unwrap(), b"keep");
    (result, bytes)
}

#[test]
fn resonance_writes_one_second_of_audio() {
    let (result, wav) = export(RESONANCE, "--wav", "sound.wav");
    for channel in ["audio", "x", "y", "z"] {
        assert_eq!(result["outputs"][channel]["len"], 48_000);
    }
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(&wav[8..16], b"WAVEfmt ");
    assert_eq!(&wav[24..28], &48_000u32.to_le_bytes());
    let frame_size = u16::from_le_bytes(wav[32..34].try_into().unwrap()) as usize;
    let data = wav.windows(4).position(|chunk| chunk == b"data").unwrap() + 4;
    let len = u32::from_le_bytes(wav[data..data + 4].try_into().unwrap()) as usize;
    assert_eq!(len, 48_000 * frame_size);
    assert!(wav[data + 4..data + 4 + len].iter().any(|&byte| byte != 0));
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn orbit_renders_headless_png() {
    let (_, bytes) = export(ORBIT, "--png", "orbit.png");
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
}
