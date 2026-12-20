use super::*;

#[test]
fn positional_arrays_never_replace_live_definitions() -> Result<(), String> {
    let mut e = Engine::default();
    e.load_str(LIVE)?;
    let before = e.inspect()?;
    assert!(
        e.load_str(r#"[1,1,{"a":{"op":"u"}},{"x":"a"},{}]"#)
            .is_err()
    );
    let edit = json!({"expect":{"lobes":before["definitions"]["lobes"]},
        "nodes":{"lobes":["const",[],3,null,null]}});
    assert!(e.patch(&edit).is_err());
    assert_eq!(e.inspect()?, before);
    Ok(())
}
#[test]
fn rejects_escaped_duplicate_aliases_and_retains_signed_zero() -> Result<(), String> {
    let mut e = Engine::default();
    let src =
        r#"{"version":1,"size":1,"nodes":{"x":{"op":"const","value":-0.0}},"outputs":{"v":"x"}}"#;
    assert!(
        e.load_str(&src.replace("\"v\":\"x\"", r#""v":"x","\u0076":"x""#))
            .is_err()
    );
    e.load_str(src)?;
    assert!(e.frame(0., &Inputs::new())?["v"][0].is_sign_negative());
    assert_eq!(e.load_str(&src.replace("-0.0", "0.0"))?.revision, 2);
    assert!(e.frame(0., &Inputs::new())?["v"][0].is_sign_positive());
    Ok(())
}
#[test]
fn data_flows_between_independent_programs() -> Result<(), String> {
    let mut source = Engine::default();
    source.load_str(&guide()["example"].to_string())?;
    let signal = source.frame(0., &Inputs::new())?;
    let mut p = json!({"version":1,"size":64,"nodes":{"a":{"op":"data","values":signal["signal"]},"b":{"op":"neg","args":["a"]}},"outputs":{"y":"b"}});
    let mut consumer = Engine::default();
    consumer.load_str(&p.to_string())?;
    assert_eq!(consumer.frame(0., &Inputs::new())?["y"][63], -1f64.sin());
    p["size"] = json!(65);
    assert!(consumer.load_str(&p.to_string()).is_err());
    Ok(())
}
const LIVE: &str = include_str!("../../demo/feedback.holo");

#[test]
fn inspection_traces_only_committed_samples() -> Result<(), String> {
    let mut e = Engine::default();
    e.load_str(include_str!("../../demo/portrait.holo"))?;
    let inputs = Inputs::from([("speed".into(), 0.125)]);
    let initial = e.inspect()?;
    assert_eq!(initial["recomputed"], json!([]));
    e.step(0., &inputs)?;
    assert_eq!(e.inspect()?["recomputed"], initial["order"]);
    e.frame(0., &inputs)?;
    let trace = e.inspect()?;
    let ran = trace["recomputed"].as_array().unwrap();
    assert!(ran.contains(&json!("phase")));
    assert!(!ran.contains(&json!("angle")));
    assert!(e.frame(0., &Inputs::new()).is_err());
    assert_eq!(e.inspect()?, trace);
    Ok(())
}

#[test]
fn inspection_isolates_an_edit_at_fixed_rotation() -> Result<(), String> {
    let mut e = Engine::default();
    e.load_str(include_str!("../../demo/portrait.holo"))?;
    let inputs = Inputs::from([("speed".into(), 0.125)]);
    e.frame(0., &inputs)?;
    let initial = e.inspect()?;
    e.patch(&json!({"expect":{"lobes":initial["definitions"]["lobes"]},
                    "nodes":{"lobes":{"op":"const","value":7}}}))?;
    assert_eq!(e.inspect()?["recomputed"], json!([]));
    e.frame(0., &inputs)?;
    let trace = e.inspect()?;
    let ran = trace["recomputed"].as_array().unwrap();
    assert_eq!(ran.len(), 8);
    assert_eq!(ran[0], "lobes");
    assert!(!ran.contains(&json!("phase")));
    e.frame(0., &inputs)?;
    assert_eq!(e.inspect()?["recomputed"], json!([]));
    Ok(())
}

#[test]
fn concurrent_edits_and_portable_branch_point() -> Result<(), String> {
    let mut e = Engine::default();
    e.load_str(LIVE)?;
    let start = e.inspect()?["definitions"].clone();
    let inputs = Inputs::from([("speed".into(), 0.125)]);
    e.step(0., &inputs)?;
    let patch = |id: &str, value| json!({"expect":{(id):start[id]},"nodes":{(id):{"op":"const","value":value}}});
    e.patch(&patch("lobes", 7))?;
    e.patch(&patch("base", 4))?;
    assert!(e.patch(&patch("lobes", 6)).is_err());
    assert!(e.patch(&patch("angle", 1)).is_err());
    assert_eq!(e.revision(), 3);
    let mut fork = Engine::default();
    fork.load_str(&e.checkpoint()?)?;
    assert_eq!(fork.state()["angle"], 0.125);
    assert_eq!(fork.frame(0., &inputs)?, e.frame(0., &inputs)?);
    Ok(())
}

#[test]
fn editing_the_graph_preserves_running_state_and_branches() -> Result<(), String> {
    let mut e = Engine::default();
    let inputs = Inputs::from([("speed".into(), 0.5)]);
    e.load_str(LIVE)?;
    assert_eq!(e.step(0., &inputs)?["phase"], [0.]);
    assert_eq!(e.state()["angle"], 0.5);
    let prior = e.frame(0., &inputs)?;
    let mut branch = e.clone();
    let mut p: Value = serde_json::from_str(LIVE).unwrap();
    p["nodes"]["lobes"]["value"] = json!(9);
    let edit = e.replace(1, &p.to_string())?;
    assert_eq!(edit.revision, 2);
    assert!(edit.reused > 0);
    let after = e.frame(0., &inputs)?;
    assert_eq!(e.evaluated(), edit.changed);
    assert_ne!(prior["x"], after["x"]);
    assert_eq!(after["phase"], [0.5]);
    assert_eq!(prior, branch.step(0., &inputs)?);
    assert_eq!(e.state()["angle"], 0.5);
    assert_eq!(branch.state()["angle"], 1.);
    assert!(e.replace(1, LIVE).is_err());
    assert_eq!(e.frame(0., &inputs)?, after);
    assert_eq!(e.evaluated(), 0);
    Ok(())
}

#[test]
fn structural_identity_ignores_aliases_and_checks_changed_inputs() -> Result<(), String> {
    let mut e = Engine::default();
    let src = r#"{"version":1,"size":8,"nodes":{"a":{"op":"time"},"b":{"op":"time"},"c":{"op":"sin","args":["a"]}},"outputs":{"y":"c"}}"#;
    e.load_str(src)?;
    let inputs = Inputs::new();
    e.frame(0., &inputs)?;
    assert_eq!(e.evaluated(), 2);
    let info = e.inspect()?;
    assert_eq!(info["recomputed"].as_array().unwrap().len(), 3);
    let renamed = src.replace("\"a\"", "\"new\"");
    assert_eq!(e.load_str(&renamed)?.changed, 0);
    assert_eq!(e.inspect()?["definitions"]["new"], info["definitions"]["a"]);
    e.frame(0., &inputs)?;
    assert_eq!(e.evaluated(), 0);
    assert_eq!(e.frame(1., &inputs)?["y"], [1f64.sin()]);
    assert_eq!(e.evaluated(), 2);
    let export = e.export()?;
    assert_eq!(e.load_str(&export)?.revision, 2);
    Ok(())
}

#[test]
fn failed_samples_dont_poison_cache_or_advance_state() -> Result<(), String> {
    let mut e = Engine::default();
    let src = r#"{"version":1,"size":1,"nodes":{"x":{"op":"state","name":"a","value":1},"y":{"op":"input","name":"b"},"v":{"op":"div","args":["x","y"]}},"outputs":{"x":"v"},"next":{"a":"v"}}"#;
    e.load_str(src)?;
    let inputs = |v| Inputs::from([("b".into(), v)]);
    e.frame(0., &inputs(2.))?;
    for bad in [0., f64::NAN, f64::INFINITY] {
        assert!(e.step(0., &inputs(bad)).is_err());
    }
    assert_eq!(e.state()["a"], 1.);
    assert_eq!(e.step(0., &inputs(2.))?["x"], [0.5]);
    assert_eq!(e.evaluated(), 0);
    assert_eq!(e.state()["a"], 0.5);
    Ok(())
}

#[test]
fn reject_malformed_or_excessive_graphs_without_replacing_live_program() -> Result<(), String> {
    let mut e = Engine::default();
    e.load_str(LIVE)?;
    let intact = e.export()?;
    for bad in [
        LIVE.replace("\"speed\"", "\"\""),
        LIVE.replace("\"advance\"}", "\"x\"}"),
        LIVE.replace("\"a\",\"lobes\"", "\"angle\",\"lobes\""),
        LIVE.replace("\"mul\"", "\"shell\""),
        LIVE.replace("4096", "1048576"),
        LIVE.replace("\"cos\"", "\"add\""),
        LIVE.replace("\"phase\",\"speed\"", "\"missing\",\"speed\""),
    ] {
        assert!(e.load_str(&bad).is_err(), "{bad}");
        assert_eq!(e.export()?, intact);
        assert_eq!(e.revision(), 1);
    }
    Ok(())
}
