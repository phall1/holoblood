//! A single optimistic transaction shared by native applications, CLI and MCP.
//! All steps run against one in-memory revision. Reads see earlier writes.
use crate::{
    analysis, feed, maritime,
    model::{self, World},
    script, spatial,
    store::Store,
    terrain, traversal, volume,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

pub const GUIDE: &str = r#"holo run FILE (or - for stdin), MCP run {plan}. No implicit file access inside a plan.
{"expect":0,"dry_run":true,"steps":[{"op":"query","input":{"status":"observed"}}]}
create:true requires a new session. Otherwise opens the existing one. expect checks its revision.
1..64 steps, each {"op":name,"input":value}. Run path, nearby, query, measure against the
workspace, or edit via ingest, maritime, terrain, volume, script (source string), timeline,
layout, style, project, case and view. Use describe TOPIC for input contracts. measure:{a,b}, timeline:{time,speed?},
layout:{steps,planar?}, view:"atlas"|"graph"|"field". Writes commit once if all steps succeed.
CLI --maritime DIR prepends a snapshot import. --stream reads one complete plan per line.
Returned results are in step order. Output exceeding the transport budget aborts before commit.
Evaluation has a 30 second cumulative limit checked between steps; individual native calls run to completion."#;

#[derive(Deserialize)]
#[serde(try_from = "serde_json::Map<String, Value>")]
pub struct Plan {
    pub create: bool,
    pub dry_run: bool,
    expect: Option<u64>,
    steps: Vec<Step>,
}

impl TryFrom<serde_json::Map<String, Value>> for Plan {
    type Error = anyhow::Error;
    fn try_from(mut map: serde_json::Map<String, Value>) -> Result<Self> {
        let create = map
            .remove("create")
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or(false);
        let dry_run = map
            .remove("dry_run")
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or(false);
        let expect = map
            .remove("expect")
            .map(serde_json::from_value)
            .transpose()?;
        let Value::Array(rows) = map.remove("steps").context("missing steps")? else {
            anyhow::bail!("expected steps array")
        };
        ensure!(map.is_empty(), "unknown plan field");
        ensure!(rows.len() <= 64, "too many steps");
        let mut steps = Vec::with_capacity(rows.len());
        for row in rows {
            ensure!(
                row.is_object() && row.get("input").is_some(),
                "expected step with op and input"
            );
            if matches!(
                row["op"].as_str(),
                Some("timeline" | "layout" | "measure" | "project" | "style" | "case")
            ) {
                ensure!(row["input"].is_object(), "expected object input");
            }
            steps.push(serde_json::from_value(row)?);
        }
        Ok(Self {
            create,
            dry_run,
            expect,
            steps,
        })
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "op",
    content = "input",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Step {
    Style(Value),
    Project(Value),
    Case(Value),
    Path(Value),
    Nearby(Value),
    Query(Value),
    Measure {
        a: String,
        b: String,
    },
    Ingest(Value),
    Maritime(Value),
    Terrain(Value),
    Volume(Value),
    Script(String),
    Timeline {
        time: f64,
        speed: Option<f64>,
    },
    View(String),
    Layout {
        steps: u32,
        #[serde(default)]
        planar: bool,
    },
}

impl Step {
    fn apply(self, w: &mut World) -> Result<Value> {
        match self {
            Self::Style(request) => crate::style::apply(w, request),
            Self::Project(request) => crate::projection::apply(w, request),
            Self::Case(request) => crate::case::apply(w, request),
            Self::Path(request) => traversal::query(w, request),
            Self::Nearby(request) => spatial::query(w, request),
            Self::Query(filter) => analysis::query(w, &filter),
            Self::Measure { a, b } => crate::instruments::measure(w, &a, &b),
            Self::Ingest(batch) => Ok(json!({"ingested":feed::ingest(w,&batch)?})),
            Self::Maritime(data) => maritime::apply(w, data),
            Self::Terrain(request) => terrain::apply(w, request),
            Self::Volume(request) => volume::apply(w, request),
            Self::Script(code) => {
                let (mut next, result) = script::execute(w, &code)?;
                next.revision = w.revision;
                *w = next;
                Ok(result)
            }
            Self::Timeline { time, speed } => {
                w.time = time;
                w.speed = speed.unwrap_or(w.speed);
                Ok(json!({"time":time,"speed":w.speed}))
            }
            Self::View(view) => {
                w.view = view;
                Ok(json!({"view":w.view}))
            }
            Self::Layout { steps, planar } => arrange(w, steps, planar),
        }
    }
}

pub fn arrange(w: &mut World, steps: u32, planar: bool) -> Result<Value> {
    if planar {
        analysis::planar(w, steps)?;
    } else {
        analysis::layout(w, steps)?;
    }
    w.view = "graph".into();
    Ok(json!({"view":w.view,"steps":steps,"planar":planar}))
}

impl Plan {
    pub fn prepend_maritime(&mut self, data: Value) {
        self.steps.insert(0, Step::Maritime(data));
    }

    fn start(&self, store: &Store, name: &str) -> Result<World> {
        ensure!((1..=64).contains(&self.steps.len()), "expected 1..64 steps");
        if self.create {
            ensure!(
                self.expect.is_none(),
                "create cannot specify an existing revision"
            );
            store.check_available(name)?;
            return Ok(World::default());
        }
        let w = store.load(name)?;
        if let Some(expected) = self.expect {
            ensure!(
                expected == w.revision,
                "revision conflict: expected {expected}, found {}",
                w.revision
            );
        }
        Ok(w)
    }
}

fn evaluate(w: &mut World, steps: Vec<Step>, budget: usize) -> Result<Vec<Value>> {
    let start = std::time::Instant::now();
    let mut results = Vec::with_capacity(steps.len());
    let mut bytes = 0;
    for (i, step) in steps.into_iter().enumerate() {
        let context = || format!("step {}", i + 1);
        let read = matches!(
            step,
            Step::Path(_) | Step::Nearby(_) | Step::Query(_) | Step::Measure { .. }
        );
        let value = step.apply(w).with_context(context)?;
        if !read {
            model::validate(w).with_context(context)?;
        }
        bytes += serde_json::to_vec(&value)?.len();
        ensure!(start.elapsed().as_secs() < 30, "plan exceeded 30 seconds");
        ensure!(
            bytes <= budget,
            "result exceeds {budget} bytes at step {}",
            i + 1
        );
        results.push(value);
    }
    Ok(results)
}

pub fn run(store: &Store, name: &str, plan: Plan, budget: usize) -> Result<Value> {
    run_checked(store, name, plan, budget, |_| Ok(()))
}

pub(crate) fn run_checked(
    store: &Store,
    name: &str,
    plan: Plan,
    budget: usize,
    check: impl FnOnce(&Value) -> Result<()>,
) -> Result<Value> {
    let before = plan.start(store, name)?;
    let mut world = before.clone();
    let results = evaluate(&mut world, plan.steps, budget)?;
    let changed = plan.create || before != world;
    let committed = changed && !plan.dry_run;
    let receipt = receipt(
        before.revision,
        changed,
        committed,
        plan.create,
        results,
        budget,
    )?;
    check(&receipt)?;
    match (committed, plan.create) {
        (false, _) => {}
        (true, true) => store.create(name, &world)?,
        (true, false) => {
            store.commit(name, before.revision, &world)?;
        }
    }
    Ok(receipt)
}

fn receipt(
    current: u64,
    changed: bool,
    committed: bool,
    create: bool,
    results: Vec<Value>,
    budget: usize,
) -> Result<Value> {
    let revision = current
        .checked_add(u64::from(committed && !create))
        .context("revision overflow")?;
    let mut value = json!({"revision":revision,"changed":changed,"committed":committed});
    value["results"] = Value::Array(results);
    ensure!(
        serde_json::to_vec(&value)?.len() <= budget,
        "receipt exceeds {budget} bytes"
    );
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_plan_shape() {
        for invalid in [
            json!([true, false, null, []]),
            json!({"expect":null,"steps":[]}),
            json!({"steps":[["view","graph"]]}),
            json!({"steps":[{"op":"layout","input":[1,true]}]}),
        ] {
            assert!(serde_json::from_value::<Plan>(invalid).is_err());
        }
    }
    fn execute(store: &Store, value: Value) -> Result<Value> {
        run(store, "work", serde_json::from_value(value)?, 4096)
    }
    #[test]
    fn style_projection_and_case_share_a_transaction() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::new(dir.path().into());
        let plan = json!({"create":true,"steps":[
            {"op":"style","input":{"preset":"paper"}},
            {"op":"script","input":"world.graph('a',{confidence:0.8,observed_at:42}); return world.style({marker_scale:2});"},
            {"op":"project","input":{"axes":["observed_at",{"field":"confidence","domain":[0,0.8]}]}},
            {"op":"case","input":{"action":"add","kind":"annotation","case":"test","id":"note","at":43,"text":"Test note","source":"test","cites":["a"]}},
            {"op":"script","input":"return world.case({action:'report',case:'test'}).records.length;"}
        ]});
        let mut bad = plan.clone();
        bad["steps"][3]["input"]["cites"] = json!(["missing"]);
        assert!(execute(&store, bad).is_err());
        assert!(store.list()?.is_empty());
        let receipt = execute(&store, plan)?;
        assert_eq!(receipt["results"][2]["projected"], 1);
        assert_eq!(receipt["results"][4].as_f64(), Some(1.));
        let saved = store.load("work")?;
        assert!(saved.style.paper);
        assert_eq!(saved.style.marker_scale, 2.);
        assert_eq!(saved.entities["a"].data["graph_position"][1], 1.);
        Ok(())
    }
    #[test]
    fn reads_see_writes_and_failures_publish_nothing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::new(dir.path().into());
        let mut plan = json!({"create":true,"steps":[
            {"op":"ingest","input":{"source":"sensor","samples":[{"id":"a","time":10,"position":[1,0,0]}]}},
            {"op":"query","input":{"id":"a"}}
        ]});
        plan["dry_run"] = json!(true);
        let receipt = execute(&store, plan.clone())?;
        assert_eq!(receipt["results"][1]["count"], 1);
        assert!(store.list()?.is_empty());
        plan["dry_run"] = json!(false);
        execute(&store, plan.clone())?;
        assert!(execute(&store, plan).is_err());
        let mut edit = json!({"expect":0,"steps":[
            {"op":"timeline","input":{"time":9}},
            {"op":"view","input":"bad"}
        ]});
        assert!(execute(&store, edit.clone()).is_err());
        assert_eq!(store.load("work")?.time, 0.);
        edit["steps"][1]["input"] = json!("atlas");
        assert_eq!(execute(&store, edit.clone())?["revision"], 1);
        assert!(execute(&store, edit).is_err());
        assert_eq!(store.read_snapshot("work", "previous")?.time, 0.);
        Ok(())
    }
    #[test]
    fn output_budget_fails_before_creation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::new(dir.path().into());
        let plan =
            serde_json::from_value(json!({"create":true,"steps":[{"op":"view","input":"atlas"}]}))?;
        assert!(run(&store, "small", plan, 1).is_err());
        assert!(store.list()?.is_empty());
        Ok(())
    }
}
