//! Compile record projections to ordinary portable HoloRune programs.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use holorune_core::{Engine, Inputs, summarize};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Row = BTreeMap<String, Value>;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    title: String,
    #[serde(default)]
    subtitle: String,
    source: String,
    id: String,
    label: String,
    metric: Option<String>,
    clock: Option<String>,
    #[serde(default)]
    links: Vec<[String; 2]>,
    rows: Vec<Row>,
    views: Vec<View>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct View {
    name: String,
    globe: Option<[String; 2]>,
    xyz: Option<[Value; 3]>,
    #[serde(default)]
    axes: Vec<String>,
    radius: Option<Value>,
    tone: Option<Value>,
}

pub fn guide() -> Value {
    json!({
        "cli":"holo compose RECIPE.json [--data ROWS.json] [-o interactive.html]. Without -o: validate only. Use - for stdin. Every supplied field is included in the offline page.",
        "example":{"title":"Depth","source":"USGS snapshot","id":"id","label":"place","metric":"mag","clock":"time",
            "rows":[{"id":"one","place":"Japan","lon":142,"lat":38,"depth":20,"mag":5,"time":0}],
            "views":[{"name":"Earth","globe":["lon","lat"]},{"name":"Section","xyz":[["unit","lon"],["neg",["unit","depth"]],0],"axes":["longitude","depth"]}]},
        "fields":"1..16384 flat JSON records. Unique nonempty string id field; label string. Optional metric numeric filter and clock numeric playback field. Optional links [[id,id]]. For math only, replace rows, id and label with count (1..16384); provides index and u fields.",
        "views":"1..8 named views. globe [lonField,latField] in degrees OR xyz [expr,expr,expr] centered around +/-1. Optional axes strings, radius in pixels [1,14], tone [0,1].",
        "expression":"Number, numeric field name, [\"unit\",field] scaled to [-1,1], or prefix [op,...args] using .holo math, [\"index\"], [\"u\"], [\"time\"] (playhead 0..1). Scalars broadcast. Programs follow artifact limits."
    })
}

fn numeric(row: &Row, key: &str) -> Result<f64> {
    let n = row
        .get(key)
        .and_then(Value::as_f64)
        .with_context(|| format!("expected numeric field {key:?}"))?;
    ensure!(
        n.abs() <= 9_007_199_254_740_991.,
        "{key:?} exceeds safe numeric range"
    );
    Ok(n)
}

fn string<'a>(row: &'a Row, key: &str) -> Result<&'a str> {
    row.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("expected nonempty string field {key:?}"))
}

impl Recipe {
    fn validate_row<'a>(&self, row: &'a Row) -> Result<&'a str> {
        for value in row.values() {
            ensure!(
                !value.is_array() && !value.is_object(),
                "expected flat record"
            );
            if let Some(n) = value.as_f64() {
                ensure!(
                    n.abs() <= 9_007_199_254_740_991.,
                    "number exceeds safe range; encode long IDs as strings"
                );
            }
        }
        string(row, &self.label)?;
        for key in [&self.metric, &self.clock].into_iter().flatten() {
            numeric(row, key)?;
        }
        string(row, &self.id)
    }
    fn validate(&self) -> Result<Vec<[usize; 2]>> {
        ensure!(
            !self.title.trim().is_empty() && !self.source.trim().is_empty(),
            "title and source required"
        );
        ensure!(
            (1..=16384).contains(&self.rows.len()),
            "expected 1..16384 rows"
        );
        ensure!((1..=8).contains(&self.views.len()), "expected 1..8 views");
        ensure!(self.links.len() <= 32768, "too many links");
        let mut ids = BTreeMap::new();
        for (i, row) in self.rows.iter().enumerate() {
            let id = self.validate_row(row).with_context(|| format!("row {i}"))?;
            ensure!(ids.insert(id, i).is_none(), "duplicate record ID {id:?}");
        }
        let index = |id: &String| {
            ids.get(id.as_str())
                .copied()
                .with_context(|| format!("unknown link endpoint {id:?}"))
        };
        self.links
            .iter()
            .map(|[a, b]| Ok([index(a)?, index(b)?]))
            .collect()
    }
}

#[derive(Default)]
struct Graph<'a> {
    rows: &'a [Row],
    nodes: BTreeMap<String, Value>,
    fields: BTreeMap<(String, bool), String>,
    bytes: usize,
}

impl Graph<'_> {
    fn push(&mut self, node: Value) -> Result<String> {
        self.bytes += serde_json::to_vec(&node)?.len();
        ensure!(
            self.nodes.len() < 512 && self.bytes <= 1 << 20,
            "view exceeds .holo limits"
        );
        let id = format!("n{}", self.nodes.len());
        self.nodes.insert(id.clone(), node);
        Ok(id)
    }

    fn field(&mut self, key: &str, unit: bool) -> Result<String> {
        let cache = (key.to_owned(), unit);
        if let Some(id) = self.fields.get(&cache) {
            return Ok(id.clone());
        }
        let mut values = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| numeric(row, key).with_context(|| format!("row {i}")))
            .collect::<Result<Vec<_>>>()?;
        if unit {
            let low = values.iter().copied().fold(f64::INFINITY, f64::min);
            let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            for v in &mut values {
                *v = if low == high {
                    0.
                } else {
                    2. * ((*v - low) / (high - low)) - 1.
                };
            }
        }
        let id = self.push(json!({"op":"data","values":values}))?;
        self.fields.insert(cache, id.clone());
        Ok(id)
    }

    fn expr(&mut self, v: &Value) -> Result<String> {
        match v {
            Value::String(key) => self.field(key, false),
            Value::Number(_) => self.push(json!({"op":"const","value":v})),
            Value::Array(args) => self.operation(args),
            _ => bail!("expected a field, number or [op,...args]"),
        }
    }

    fn operation(&mut self, expr: &[Value]) -> Result<String> {
        let op = expr
            .first()
            .and_then(Value::as_str)
            .context("expected operator")?;
        if op == "unit" {
            ensure!(expr.len() == 2, "unit expects a field name");
            return self.field(expr[1].as_str().context("unit expects a field name")?, true);
        }
        ensure!(expr.len() <= 4, "operators accept up to three arguments");
        let args = expr[1..]
            .iter()
            .map(|v| self.expr(v))
            .collect::<Result<Vec<_>>>()?;
        self.push(json!({"op":op,"args":args}))
    }

    fn globe(&self, lon: &str, lat: &str) -> Result<[Value; 3]> {
        for (i, row) in self.rows.iter().enumerate() {
            ensure!(
                numeric(row, lon)?.abs() <= 180. && numeric(row, lat)?.abs() <= 90.,
                "row {i}: invalid geographic coordinates"
            );
        }
        let radians = std::f64::consts::PI / 180.;
        let a = json!(["mul", lon, radians]);
        let b = json!(["mul", lat, radians]);
        Ok([
            json!(["mul", ["cos", b], ["sin", a]]),
            json!(["sin", b]),
            json!(["mul", ["cos", b], ["cos", a]]),
        ])
    }

    fn program(mut self, view: &View) -> Result<String> {
        ensure!(
            !view.name.trim().is_empty() && view.axes.len() <= 3,
            "expected a name and up to three axes"
        );
        let coords = match (&view.globe, &view.xyz) {
            (Some([lon, lat]), None) => self.globe(lon, lat)?,
            (None, Some(xyz)) => xyz.clone(),
            _ => bail!("provide exactly one of globe or xyz"),
        };
        let mut outputs = BTreeMap::new();
        for (key, expr) in ["x", "y", "z"].into_iter().zip(&coords) {
            outputs.insert(key, self.expr(expr)?);
        }
        for (key, expr) in [("radius", &view.radius), ("tone", &view.tone)] {
            if let Some(v) = expr {
                outputs.insert(key, self.expr(v)?);
            }
        }
        Ok(serde_json::to_string(
            &json!({"version":1,"size":self.rows.len(),"nodes":self.nodes,"outputs":outputs}),
        )?)
    }
}

fn check(program: &str) -> Result<Value> {
    let mut engine = Engine::default();
    let receipt = engine.load_str(program).map_err(anyhow::Error::msg)?;
    let mut stats = Value::Null;
    for t in [0., 0.5, 1.] {
        let frame = engine
            .frame(t, &Inputs::new())
            .map_err(anyhow::Error::msg)?;
        for (key, values) in &frame {
            let bounds = match key.as_str() {
                "tone" => 0.0..=1.0,
                "radius" => 1.0..=14.0,
                _ => -1e4..=1e4,
            };
            ensure!(
                values.iter().all(|x| bounds.contains(x)),
                "{key} outside {bounds:?} at time {t}"
            );
        }
        stats = summarize(&frame);
    }
    Ok(json!({"receipt":receipt,"outputs":stats}))
}

pub struct Package {
    payload: Value,
    report: Value,
}

fn expand(mut input: Value) -> Result<Value> {
    let object = input.as_object_mut().context("expected recipe object")?;
    if let Some(value) = object.remove("count") {
        let count = value.as_u64().context("count must be an integer")?;
        ensure!((1..=16384).contains(&count), "count must be in 1..16384");
        ensure!(
            ["rows", "id", "label"]
                .iter()
                .all(|key| !object.contains_key(*key)),
            "count replaces rows, id and label"
        );
        let denominator = (count - 1).max(1) as f64;
        let rows = (0..count)
            .map(|i| json!({"id":format!("Sample {i}"),"index":i,"u":i as f64/denominator}))
            .collect();
        object.insert("rows".into(), Value::Array(rows));
        object.insert("id".into(), json!("id"));
        object.insert("label".into(), json!("id"));
    }
    Ok(input)
}

pub fn compile(input: Value) -> Result<Package> {
    let input = expand(input)?;
    let spec: Recipe = serde_json::from_value(input)?;
    let edges = spec.validate()?;
    let mut programs = vec![];
    let mut views = BTreeMap::new();
    for view in &spec.views {
        let graph = Graph {
            rows: &spec.rows,
            ..Default::default()
        };
        let program = graph
            .program(view)
            .with_context(|| format!("view {:?}", view.name))?;
        let summary = check(&program).with_context(|| format!("view {:?}", view.name))?;
        ensure!(
            views.insert(&view.name, summary).is_none(),
            "duplicate view name"
        );
        programs.push(program);
    }
    let report = json!({"rows":spec.rows.len(),"links":edges.len(),"views":views});
    let payload = json!({"spec":spec,"edges":edges,"programs":programs});
    Ok(Package { payload, report })
}

impl Package {
    pub fn report(&self) -> Value {
        self.report.clone()
    }

    /// All untrusted strings travel as base64 data, never as executable source.
    pub fn html(&self) -> Result<String> {
        let payload = STANDARD.encode(serde_json::to_vec(&self.payload)?);
        let wasm = STANDARD.encode(include_bytes!("../site/holorune_bg.wasm"));
        let bindings = include_str!("../site/holorune.js");
        let stage = include_str!("../compose/stage.js");
        let host = include_str!("../compose/host.js");
        let land = include_str!("../site/land.json");
        let module = format!(
            r#"<script type="module">
{bindings}
{stage}
{host}
boot("{payload}","{wasm}",{land}).catch(showFailure);
</script>"#
        );
        Ok(include_str!("../compose/page.html").replace("<!--HOLO-->", &module))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_compile_and_preserve_identity() {
        let mut recipe: Value =
            serde_json::from_str(include_str!("../demo/seismic.compose.json")).unwrap();
        recipe["rows"] = serde_json::from_str(include_str!("../demo/seismic.rows.json")).unwrap();
        recipe["links"] = json!([[recipe["rows"][1]["id"], recipe["rows"][0]["id"]]]);
        let page = compile(recipe).unwrap();
        assert_eq!(page.payload["edges"], json!([[1, 0]]));
        assert_eq!(page.report["views"]["Section"]["outputs"]["y"]["len"], 928);
        let math =
            compile(serde_json::from_str(include_str!("../demo/harmonics.compose.json")).unwrap())
                .unwrap();
        assert_eq!(math.report["rows"], 4096);
        assert_eq!(math.payload["spec"]["rows"][4095]["u"], 1.);
    }

    #[test]
    fn rejects_bad_data_and_expressions() {
        let example = &guide()["example"];
        for patch in [
            json!({"links":[["one","missing"]]}),
            json!({"rows":[example["rows"][0],example["rows"][0]]}),
            json!({"count":2}),
            json!({"views":[{"name":"A","xyz":[0,0,"missing"]}]}),
            json!({"views":[{"name":"A","xyz":[0,0,0],"tone":2}]}),
            json!({"views":[{"name":"A","xyz":[0,0,["sin"]]}]}),
            json!({"views":[{"name":"A","globe":["lat","lon"]}]}),
        ] {
            let mut spec = example.clone();
            spec.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            assert!(compile(spec).is_err(), "{patch}");
        }
    }

    #[test]
    fn untrusted_text_never_enters_script_source() {
        let mut spec = guide()["example"].clone();
        let attack = "</script><script>alert(42)</script>";
        spec["title"] = json!(attack);
        let html = compile(spec).unwrap().html().unwrap();
        assert!(!html.contains(attack));
        assert_eq!(html.matches("</script>").count(), 1);
    }
}
