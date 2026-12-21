//! Snapshot traversal of the world's declared links.
use crate::model::World;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const GUIDE: &str = r#"Query {"from":"a","to":"b","at":100,"known_at":120,"exclude_sources":["feed"],"directed":false,"max_hops":3}.
Only from is required. With to, path is {ids,edges,hops} or null (default unlimited hops).
Without to, neighbors lists {id,hops} and edges gives evidence encountered within max_hops (default 1).
Links are undirected unless directed is true. Evidence always retains its original from/to.
Set include_regimes:true to traverse sanctions edges with relation "regime" (default false).
Annotate links with data.edges:[{to,relation?,source?,reference?,since?,until?,observed_at?,confidence?}].
Each record is independent; no entity metadata is inferred. Times are integer Unix seconds
except observed_at, which also accepts fractional seconds. Confidence ranges from 0 to 1.
at requires since <= at and, if present, at < until. known_at requires observed_at <= known_at.
Omit unused timestamps. Source exclusions match exact edge sources.
Results over 1 MiB fail; narrow the query instead of relying on partial evidence."#;

const MAX_BYTES: usize = 1024 * 1024;

// Enforce the wire budget before allocating a JSON object per returned edge.
#[derive(Default)]
struct Budget(usize);

impl std::io::Write for Budget {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 += bytes.len();
        if self.0 > MAX_BYTES {
            return Err(std::io::Error::other(
                "graph result exceeds 1 MiB; narrow the query",
            ));
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn report(value: impl Serialize) -> Result<Value> {
    serde_json::to_writer(Budget::default(), &value)?;
    Ok(serde_json::to_value(value)?)
}

// An omitted timestamp is unknown. An explicit null must not disable a cutoff.
fn timestamp<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    let seconds = i64::deserialize(d)?;
    if seconds.unsigned_abs() > 8_640_000_000_000 {
        return Err(serde::de::Error::custom("Unix seconds out of range"));
    }
    Ok(Some(seconds))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    from: String,
    to: Option<String>,
    #[serde(default, deserialize_with = "timestamp")]
    at: Option<i64>,
    #[serde(default, deserialize_with = "timestamp")]
    known_at: Option<i64>,
    #[serde(default)]
    exclude_sources: BTreeSet<String>,
    #[serde(default)]
    directed: bool,
    #[serde(default)]
    include_regimes: bool,
    max_hops: Option<usize>,
}

// Retain integer vs fractional JSON representations when reporting evidence.
#[derive(Deserialize, Serialize, Eq, PartialEq)]
#[serde(transparent)]
struct Number(serde_json::Number);

impl Number {
    fn value(&self) -> f64 {
        self.0.as_f64().expect("finite JSON number")
    }
}

impl Ord for Number {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value()
            .partial_cmp(&other.value())
            .expect("finite JSON numbers")
            .then_with(|| self.0.is_f64().cmp(&other.0.is_f64()))
    }
}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn observation<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Number>, D::Error> {
    let n = Number::deserialize(d)?;
    if n.value().abs() > 8_640_000_000_000. {
        return Err(serde::de::Error::custom("Unix seconds out of range"));
    }
    Ok(Some(n))
}

fn confidence<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Number>, D::Error> {
    let n = Number::deserialize(d)?;
    if !(0.0..=1.0).contains(&n.value()) {
        return Err(serde::de::Error::custom("confidence must be in [0,1]"));
    }
    Ok(Some(n))
}

#[derive(Default, Deserialize, Serialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(deny_unknown_fields)]
struct Evidence<'a> {
    to: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    relation: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<&'a str>,
    #[serde(
        default,
        deserialize_with = "timestamp",
        skip_serializing_if = "Option::is_none"
    )]
    since: Option<i64>,
    #[serde(
        default,
        deserialize_with = "timestamp",
        skip_serializing_if = "Option::is_none"
    )]
    until: Option<i64>,
    #[serde(
        default,
        deserialize_with = "observation",
        skip_serializing_if = "Option::is_none"
    )]
    observed_at: Option<Number>,
    #[serde(
        default,
        deserialize_with = "confidence",
        skip_serializing_if = "Option::is_none"
    )]
    confidence: Option<Number>,
}

impl Evidence<'_> {
    fn allows(&self, q: &Request) -> bool {
        if !q.include_regimes && self.source == Some("sanctions") && self.relation == Some("regime")
        {
            return false;
        }
        if self.source.is_some_and(|s| q.exclude_sources.contains(s)) {
            return false;
        }
        if let Some(at) = q.at
            && (self.since.is_none_or(|s| s > at) || self.until.is_some_and(|u| u <= at))
        {
            return false;
        }
        q.known_at.is_none_or(|k| {
            self.observed_at
                .as_ref()
                .is_some_and(|t| t.value() <= k as f64)
        })
    }
}

#[derive(Serialize, Eq, PartialEq, Ord, PartialOrd)]
struct Edge<'a> {
    from: &'a str,
    #[serde(flatten)]
    evidence: Evidence<'a>,
}

fn annotations(data: &Value) -> Result<Vec<Evidence<'_>>> {
    let Some(value) = data.get("edges") else {
        return Ok(vec![]);
    };
    let array = value.as_array().context("expected edge array")?;
    ensure!(array.iter().all(Value::is_object), "expected edge objects");
    Ok(Vec::<Evidence>::deserialize(value)?)
}

fn edges<'a>(world: &'a World, q: &Request) -> Result<Vec<Edge<'a>>> {
    let mut result = Vec::new();
    for (from, entity) in &world.entities {
        let links: BTreeSet<_> = entity.links.iter().map(String::as_str).collect();
        let mut bare = links.clone();
        let records =
            annotations(&entity.data).with_context(|| format!("invalid {from}.data.edges"))?;
        for record in &records {
            ensure!(
                links.contains(record.to),
                "{from}.data.edges: undeclared link to {}",
                record.to
            );
            ensure!(
                !matches!((record.since, record.until), (Some(s), Some(u)) if s >= u),
                "{from}.data.edges: since must precede until"
            );
            // Even excluded records suppress the unannotated link.
            bare.remove(record.to);
        }
        let plain = bare.into_iter().map(|to| Evidence {
            to,
            ..Default::default()
        });
        for evidence in records.into_iter().chain(plain) {
            ensure!(
                world.entities.contains_key(evidence.to),
                "missing link target {}",
                evidence.to
            );
            if evidence.allows(q) {
                result.push(Edge { from, evidence });
            }
        }
    }
    result.sort_unstable();
    result.dedup();
    Ok(result)
}

type Step<'a> = (&'a str, &'a Edge<'a>);
type Graph<'a> = BTreeMap<&'a str, Vec<Step<'a>>>;

fn graph<'a>(edges: &'a [Edge], directed: bool) -> Graph<'a> {
    let mut graph = Graph::new();
    for edge in edges {
        let (a, b) = (edge.from, edge.evidence.to);
        graph.entry(a).or_default().push((b, edge));
        if !directed && a != b {
            graph.entry(b).or_default().push((a, edge));
        }
    }
    for list in graph.values_mut() {
        list.sort_unstable();
    }
    graph
}

#[derive(Serialize)]
struct Path<'a> {
    ids: Vec<&'a str>,
    edges: Vec<&'a Edge<'a>>,
    hops: usize,
}

#[derive(Serialize)]
struct Neighbor<'a> {
    id: &'a str,
    hops: usize,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Report<'a> {
    Route {
        path: Option<Path<'a>>,
    },
    Neighborhood {
        neighbors: Vec<Neighbor<'a>>,
        edges: BTreeSet<&'a Edge<'a>>,
    },
}

fn path<'a>(mut id: &'a str, previous: &BTreeMap<&'a str, Step<'a>>) -> Path<'a> {
    let mut ids = vec![id];
    let mut edges = vec![];
    while let Some(&(parent, edge)) = previous.get(id) {
        edges.push(edge);
        ids.push(parent);
        id = parent;
    }
    ids.reverse();
    edges.reverse();
    Path {
        ids,
        hops: edges.len(),
        edges,
    }
}

fn search<'a>(graph: &Graph<'a>, q: &'a Request, limit: usize) -> Report<'a> {
    let mut queue = vec![(q.from.as_str(), 0)];
    let mut previous = BTreeMap::new();
    let mut head = 0;
    while let Some(&(id, depth)) = queue.get(head) {
        head += 1;
        if q.to.as_deref() == Some(id) {
            return Report::Route {
                path: Some(path(id, &previous)),
            };
        }
        if depth == limit {
            continue;
        }
        for &(next, edge) in graph.get(id).into_iter().flatten() {
            if next == q.from || previous.contains_key(next) {
                continue;
            }
            previous.insert(next, (id, edge));
            queue.push((next, depth + 1));
        }
    }
    if q.to.is_some() {
        return Report::Route { path: None };
    }
    // Retain parallel evidence and cross-links, including non-tree edges.
    let mut evidence = BTreeSet::new();
    for &(id, _) in queue.iter().take_while(|(_, depth)| *depth < limit) {
        evidence.extend(graph.get(id).into_iter().flatten().map(|(_, edge)| *edge));
    }
    let neighbors: Vec<_> = queue
        .into_iter()
        .skip(1)
        .map(|(id, hops)| Neighbor { id, hops })
        .collect();
    Report::Neighborhood {
        neighbors,
        edges: evidence,
    }
}

pub fn query(world: &World, request: Value) -> Result<Value> {
    ensure!(request.is_object(), "expected graph query object");
    let q: Request = serde_json::from_value(request)?;
    for id in std::iter::once(&q.from).chain(&q.to) {
        ensure!(world.entities.contains_key(id), "unknown entity: {id}");
    }
    let edges = edges(world, &q)?;
    let graph = graph(&edges, q.directed);
    let limit = q
        .max_hops
        .unwrap_or(if q.to.is_some() { usize::MAX } else { 1 });
    report(search(&graph, &q, limit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(feature = "cli")]
    #[test]
    fn native_maritime_records_are_traversable() -> Result<()> {
        let mut data = json!({});
        for key in ["ais", "registry", "ports", "sanctions"] {
            let path = format!("{}/maritime/data/{key}.json", env!("CARGO_MANIFEST_DIR"));
            data[key] = serde_json::from_slice(&std::fs::read(path)?)?;
        }
        let mut world = World::default();
        crate::maritime::apply(&mut world, data)?;
        let route = query(
            &world,
            json!({"from":"company:56398","to":"designation:RUS2187"}),
        )?;
        assert_eq!(
            route["path"]["ids"],
            json!(["company:56398", "imo:9144782", "designation:RUS2187"])
        );
        assert_eq!(route["path"]["edges"][0]["source"], "registry");
        assert_eq!(route["path"]["edges"][1]["source"], "sanctions");
        Ok(())
    }

    #[test]
    fn high_degree_neighborhood_retains_each_target_once() {
        let mut w = World::default();
        let mut hub = crate::model::Entity::default();
        let mut records = vec![];
        for i in (0..4096).rev() {
            let id = format!("node:{i}");
            records.push(json!({"to":id,"source":"test"}));
            hub.links.push(id.clone());
            w.entities.insert(id, Default::default());
        }
        hub.data = json!({"edges": records});
        w.entities.insert("hub".into(), hub);
        let result = query(&w, json!({"from":"hub"})).unwrap();
        assert_eq!(result["neighbors"].as_array().unwrap().len(), 4096);
        assert_eq!(result["edges"].as_array().unwrap().len(), 4096);
    }

    #[test]
    fn fractional_observation_and_confidence_survive_traversal() {
        let mut w = world();
        w.entities.get_mut("a").unwrap().data = json!({"edges":[
            {"to":"b","source":"registry","observed_at":60.125,"confidence":0.5}
        ]});
        let run = |time| query(&w, json!({"from":"b","to":"a","known_at":time})).unwrap();
        assert_eq!(run(60), json!({"path":null}));
        assert_eq!(
            run(61)["path"]["edges"][0],
            json!({
                "from":"a","to":"b","source":"registry","observed_at":60.125,"confidence":0.5
            })
        );
        let neighbors = query(&w, json!({"from":"a","known_at":61})).unwrap();
        assert_eq!(neighbors["edges"], run(61)["path"]["edges"]);
    }

    #[test]
    fn shared_sanctions_regimes_are_opt_in() {
        let mut w = world();
        w.entities.remove("a");
        for id in ["b", "c"] {
            w.entities.get_mut(id).unwrap().data = json!({"edges":[{"to":"d","source":"sanctions",
                "relation":"regime","observed_at":11}]});
        }
        let route = json!({"from":"b","to":"c"});
        assert_eq!(query(&w, route.clone()).unwrap(), json!({"path":null}));
        let mut q = json!({"from":"b","to":"c","include_regimes":true,"known_at":10});
        assert_eq!(query(&w, q.clone()).unwrap(), json!({"path":null}));
        q["known_at"] = json!(11);
        let result = query(&w, q).unwrap();
        assert_eq!(result["path"]["ids"], json!(["b", "d", "c"]));
        assert_eq!(result["path"]["edges"][1]["observed_at"], 11);
        w.entities.get_mut("b").unwrap().data["edges"][0]["source"] = json!("registry");
        w.entities.get_mut("c").unwrap().data["edges"][0]["relation"] = json!("listed");
        assert_eq!(query(&w, route).unwrap()["path"]["hops"], 2);
    }

    #[test]
    fn oversized_evidence_never_returns_a_partial_result() {
        let mut w = world();
        w.entities.get_mut("a").unwrap().data["edges"][1]["reference"] =
            json!("x".repeat(MAX_BYTES));
        for q in [json!({"from":"a"}), json!({"from":"a","to":"b"})] {
            assert!(query(&w, q).unwrap_err().to_string().contains("1 MiB"));
        }
    }

    fn world() -> World {
        serde_json::from_value(json!({"entities":{
            "a":{"source":"entity","observed_at":1,"links":["c","b","b"],"data":{"edges":[
                {"to":"b","source":"z","since":10,"observed_at":18},
                {"to":"b","source":"x","relation":"owns","reference":"doc:4",
                 "since":10,"until":20,"observed_at":15}
            ]}},
            "b":{"links":["d"]},"c":{"links":["d"]},"d":{}
        }}))
        .unwrap()
    }

    #[test]
    fn shortest_is_stable_and_preserves_provenance() {
        let mut w = world();
        let q = json!({"from":"d","to":"a"});
        let result = query(&w, q.clone()).unwrap();
        assert_eq!(result["path"]["ids"], json!(["d", "b", "a"]));
        assert_eq!(
            result["path"]["edges"][1],
            json!({"from":"a","to":"b","source":"x",
            "relation":"owns","reference":"doc:4","since":10,"until":20,"observed_at":15})
        );
        let a = w.entities.get_mut("a").unwrap();
        a.links.reverse();
        a.data["edges"].as_array_mut().unwrap().reverse();
        assert_eq!(query(&w, q).unwrap(), result);
        assert_eq!(
            query(&w, json!({"from":"d","to":"a","directed":true})).unwrap(),
            json!({"path":null})
        );
    }

    #[test]
    fn cutoffs_require_edge_evidence_and_filter_parallel_records() {
        let w = world();
        let run = |at, known| query(&w, json!({"from":"a","at":at,"known_at":known})).unwrap();
        assert_eq!(run(10, 15)["neighbors"], json!([{"id":"b","hops":1}]));
        assert_eq!(run(9, 18)["edges"], json!([]));
        assert_eq!(run(10, 14)["edges"], json!([]));
        assert_eq!(run(20, 17)["edges"], json!([]));
        assert_eq!(run(20, 18)["edges"][0]["source"], "z");
        for field in ["known_at", "at"] {
            assert_eq!(
                query(&w, json!({"from":"a","to":"c",field:25})).unwrap(),
                json!({"path":null})
            );
        }
        let filtered = query(&w, json!({"from":"a","exclude_sources":["x","z"]})).unwrap();
        assert_eq!(filtered["edges"], json!([{"from":"a","to":"c"}]));
    }

    #[test]
    fn hop_limits_and_cycles() {
        let run = |q| query(&world(), q).unwrap();
        assert_eq!(
            run(json!({"from":"a","to":"d","max_hops":1})),
            json!({"path":null})
        );
        assert_eq!(
            run(json!({"from":"a","to":"a","max_hops":0}))["path"],
            json!({"ids":["a"],"edges":[],"hops":0})
        );
        assert_eq!(
            run(json!({"from":"a","max_hops":0})),
            json!({"neighbors":[],"edges":[]})
        );
        assert_eq!(
            run(json!({"from":"a"}))["edges"].as_array().unwrap().len(),
            3
        );
        let n = run(json!({"from":"a","max_hops":3}));
        assert_eq!(
            n["neighbors"],
            json!([{"id":"b","hops":1},{"id":"c","hops":1},{"id":"d","hops":2}])
        );
        assert_eq!(n["edges"].as_array().unwrap().len(), 5);
    }

    #[test]
    fn invalid_queries_and_annotations_fail_closed() {
        let mut w = world();
        for q in [
            json!({"from":"missing"}),
            json!({"from":"a","to":"missing"}),
            json!({"from":"a","known_at":null}),
            json!({"from":"a","at":0.5}),
            json!({"from":"a","at":"10"}),
            json!({"from":"a","max_hops":-1}),
            json!({"from":"a","knownAt":2}),
        ] {
            assert!(query(&w, q).is_err());
        }
        for edge in [
            json!({"to":"d"}),
            json!({"to":"b","since":4,"until":4}),
            json!({"to":"b","observed_at":null}),
            json!({"to":"b","observed_at":"60.125"}),
            json!({"to":"b","observed_at":8640000000001_i64}),
            json!({"to":"b","confidence":1.1}),
            json!({"to":"b","confidence":-0.1}),
            json!({"to":"b","confidence":null}),
            json!({"to":"b","since":1.2}),
            json!({"to":"b","until":8640000000001_i64}),
            json!({"to":"b","observed":1}),
            json!(["b"]),
        ] {
            w.entities.get_mut("a").unwrap().data = json!({"edges":[edge]});
            assert!(query(&w, json!({"from":"a"})).is_err());
        }
    }
}
