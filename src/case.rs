//! Case records are ordinary graph nodes. Keep durable citations separate from
//! live links: world.remove prunes links and edge annotations on deletion.
use crate::model::{self, Entity, World};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const GUIDE: &str = r#"Case requests (one per step):
{"action":"add","case":"audit","id":"claim:1","kind":"claim","text":"Registry links vessel to company","source":"analyst","reference":"registry row 24076","at":1800000000,"supports":["imo:9144782","company:56398"]}
{"action":"review","case":"audit","id":"claim:1","decision":"accepted","source":"reviewer","text":"Checked registry row","at":1800000001}
{"action":"report","case":"audit"}
add creates a new globally unique graph node. kind: annotation, claim, hypothesis, note or source.
source identifies the author or origin; reference is an optional locator (required on source nodes).
Optional arrays cites, supports, contradicts, competes name distinct existing entity IDs (32 total).
supports/contradicts describe the evidence's bearing on this statement. competes links to an earlier
hypothesis in this case. Claims, hypotheses and annotations need at least one non-competing citation.
at is integer Unix seconds. Reviews append in nondecreasing time order (64 max per record);
decision: accepted, rejected, disputed or open. Reviews never change evidence or assign confidence.
report is read-only. Optional id selects one record; otherwise records are ordered by ID.
Each citation has its original snapshot, current metadata and state (unchanged, changed or missing).
Checksums detect content drift, excluding graph layout and styling; they do not authenticate data.
missing_source flags unavailable provenance. Times and decisions are supplied by the caller.
Byte limits: case 96, text 4096, source/reference 2048 each, stored record 256 KiB,
report 1 MiB (select an id to narrow). No files or URLs are fetched."#;

const OWNER: &str = "holorune.case/1";

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Add(Add),
    Review {
        case: String,
        id: String,
        decision: Decision,
        source: String,
        text: String,
        at: i64,
    },
    Report {
        case: String,
        id: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Add {
    case: String,
    id: String,
    kind: Kind,
    text: String,
    source: String,
    reference: Option<String>,
    at: i64,
    #[serde(default)]
    cites: Vec<String>,
    #[serde(default)]
    supports: Vec<String>,
    #[serde(default)]
    contradicts: Vec<String>,
    #[serde(default)]
    competes: Vec<String>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Annotation,
    Claim,
    Hypothesis,
    Note,
    Source,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum Decision {
    #[default]
    Open,
    Accepted,
    Rejected,
    Disputed,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    decision: Decision,
    source: String,
    text: String,
    at: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    case: String,
    kind: Kind,
    text: String,
    source: String,
    reference: Option<String>,
    at: i64,
    citations: Vec<Citation>,
    history: Vec<Review>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Citation {
    id: String,
    relation: Relation,
    snapshot: Snapshot,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Relation {
    Cites,
    Supports,
    Contradicts,
    Competes,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    label: String,
    source: String,
    reference: Option<String>,
    status: String,
    observed_at: Option<f64>,
    confidence: Option<f32>,
    checksum: String,
}

fn snapshot(e: &Entity) -> Result<Snapshot> {
    let reference = e.data["record"]["reference"]
        .as_str()
        .filter(|s| e.data["owner"] == OWNER && s.len() <= 2048)
        .map(str::to_owned);
    // Stable FNV-1a for change detection across processes and JSON key order.
    let mut data = e.data.clone();
    if let Some(fields) = data.as_object_mut() {
        fields.remove("graph_position");
        if fields.is_empty() {
            data = Value::Null;
        }
    }
    data.sort_all_objects();
    let bytes = serde_json::to_vec(&(&e.kind, e.position, &e.links, data))?;
    let hash = bytes.iter().fold(0xcbf29ce484222325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    Ok(Snapshot {
        label: e.label.clone(),
        source: e.source.clone(),
        reference,
        status: e.status.clone(),
        observed_at: e.observed_at,
        confidence: e.confidence,
        checksum: format!("{hash:016x}"),
    })
}

fn field(value: &str, name: &str, max: usize) -> Result<()> {
    ensure!(
        !value.trim().is_empty() && value.len() <= max,
        "invalid {name}"
    );
    Ok(())
}

fn statement(source: &str, text: &str, at: i64) -> Result<()> {
    field(source, "source", 2048)?;
    field(text, "text", 4096)?;
    ensure!(at.unsigned_abs() <= 8_640_000_000_000, "at out of range");
    Ok(())
}

fn bounded(value: &Value) -> Result<()> {
    ensure!(
        serde_json::to_vec(value)?.len() <= 256 * 1024,
        "case record exceeds 256 KiB"
    );
    Ok(())
}

// A removed target cannot be checked through model::validate. Keep its
// historical ID subject to the same world/1 syntax as live entity IDs.
fn identifier(id: &str) -> Result<()> {
    ensure!(
        (1..=96).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b)),
        "invalid case entity id"
    );
    Ok(())
}

impl Snapshot {
    fn validate_competitor(&self, at: i64) -> Result<()> {
        field(&self.source, "competitor source", 2048)?;
        let time = self.observed_at.context("missing competitor time")?;
        ensure!(
            self.status == "inferred"
                && self.confidence.is_none()
                && time.fract() == 0.0
                && time >= -8_640_000_000_000.0
                && time <= at as f64,
            "invalid competitor snapshot"
        );
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.label.chars().count() <= 128 && self.source.len() <= 2048,
            "invalid snapshot metadata"
        );
        ensure!(
            model::STATUSES.contains(&self.status.as_str()),
            "invalid snapshot status"
        );
        if self.status == "observed" {
            field(&self.source, "observation source", 2048)?;
        }
        if let Some(reference) = &self.reference {
            field(reference, "snapshot reference", 2048)?;
        }
        ensure!(
            self.confidence.is_none_or(|n| (0.0..=1.0).contains(&n)),
            "invalid snapshot confidence"
        );
        ensure!(
            self.observed_at.is_none_or(f64::is_finite),
            "invalid snapshot observation time"
        );
        ensure!(
            self.checksum.len() == 16
                && self
                    .checksum
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "invalid snapshot checksum"
        );
        Ok(())
    }
}

impl Record {
    fn validate(&self, id: &str) -> Result<()> {
        identifier(id)?;
        field(&self.case, "case", 96)?;
        statement(&self.source, &self.text, self.at)?;
        ensure!(
            self.kind != Kind::Source || self.reference.is_some(),
            "source requires reference"
        );
        if let Some(reference) = &self.reference {
            field(reference, "reference", 2048)?;
        }
        self.validate_citations(id)?;
        self.validate_history()
    }

    fn validate_history(&self) -> Result<()> {
        ensure!(self.history.len() <= 64, "review history full");
        let mut last = self.at;
        for event in &self.history {
            statement(&event.source, &event.text, event.at)?;
            ensure!(event.at >= last, "review predates record or last review");
            last = event.at;
        }
        Ok(())
    }

    fn validate_citations(&self, id: &str) -> Result<()> {
        ensure!(self.citations.len() <= 32, "at most 32 citations");
        let mut seen = BTreeSet::from([id]);
        let mut evidence = false;
        for c in &self.citations {
            identifier(&c.id)?;
            ensure!(seen.insert(&c.id), "duplicate or self citation {}", c.id);
            c.snapshot.validate()?;
            if c.relation == Relation::Competes {
                ensure!(self.kind == Kind::Hypothesis, "only hypotheses can compete");
                c.snapshot.validate_competitor(self.at)?;
            } else {
                evidence = true;
            }
        }
        ensure!(
            evidence || matches!(self.kind, Kind::Note | Kind::Source),
            "citation required"
        );
        Ok(())
    }

    fn edge(&self, c: &Citation) -> Value {
        let mut edge = json!({"to":c.id,"relation":c.relation,"source":self.source,
            "since":self.at,"observed_at":self.at});
        if let Some(reference) = &self.reference {
            edge["reference"] = json!(reference);
        }
        edge
    }

    fn validate_node(&self, e: &Entity) -> Result<()> {
        ensure!(
            e.label.chars().eq(self.text.chars().take(128))
                && e.source == self.source
                && e.observed_at == Some(self.at as f64)
                && e.status == "inferred"
                && e.confidence.is_none(),
            "inconsistent case metadata"
        );
        // Removal prunes links and edges, but never the original citations.
        let live: Vec<_> = self
            .citations
            .iter()
            .filter(|c| e.links.contains(&c.id))
            .collect();
        ensure!(
            e.links.iter().eq(live.iter().map(|c| &c.id)),
            "invalid case links"
        );
        let edges: Vec<_> = live.iter().map(|c| self.edge(c)).collect();
        ensure!(e.data["edges"] == Value::Array(edges), "invalid case edges");
        Ok(())
    }
}

fn record(id: &str, e: &Entity, case: &str) -> Result<Record> {
    ensure!(
        e.kind == "node"
            && e.data["owner"] == OWNER
            && e.data["graph_only"] == true
            && e.data["record"]["case"] == case,
        "expected a record in case {case}"
    );
    let value = &e.data["record"];
    bounded(value)?;
    let r = Record::deserialize(value)?;
    r.validate(id)?;
    r.validate_node(e)?;
    // Serde also accepts positional arrays for structs. Require named fields
    // without depending on how other world/1 writers format JSON numbers.
    validate_shapes(value)?;
    Ok(r)
}

fn validate_shapes(value: &Value) -> Result<()> {
    for event in value["history"]
        .as_array()
        .context("expected history array")?
    {
        ensure!(event.is_object(), "expected review object");
    }
    for c in value["citations"]
        .as_array()
        .context("expected citations array")?
    {
        ensure!(
            c["snapshot"].is_object(),
            "expected citation and snapshot objects"
        );
        for key in ["confidence", "observed_at", "reference"] {
            ensure!(c["snapshot"].get(key).is_some(), "missing snapshot {key}");
        }
    }
    Ok(())
}

fn load(world: &World, id: &str, e: &Entity, case: &str) -> Result<Record> {
    let r = record(id, e, case)?;
    // Check direct competitors without recursively following untrusted links.
    for c in &r.citations {
        if c.relation == Relation::Competes
            && let Some(target) = world.entities.get(&c.id)
        {
            let other = record(&c.id, target, case)?;
            ensure!(
                other.kind == Kind::Hypothesis && other.at <= r.at,
                "expected competing hypotheses in time order"
            );
        }
    }
    Ok(r)
}

impl Add {
    fn citations(&self, world: &World) -> Result<Vec<Citation>> {
        let count = self.cites.len() + self.supports.len() + self.contradicts.len();
        ensure!(count + self.competes.len() <= 32, "at most 32 citations");
        let mut seen = BTreeSet::new();
        let mut citations = Vec::new();
        for (relation, ids) in [
            (Relation::Cites, &self.cites),
            (Relation::Supports, &self.supports),
            (Relation::Contradicts, &self.contradicts),
            (Relation::Competes, &self.competes),
        ] {
            for id in ids {
                ensure!(seen.insert(id), "duplicate citation {id}");
                let e = world
                    .entities
                    .get(id)
                    .with_context(|| format!("unknown citation {id}"))?;
                if relation == Relation::Competes {
                    let other = load(world, id, e, &self.case)?;
                    ensure!(
                        other.kind == Kind::Hypothesis && other.at <= self.at,
                        "expected competing hypotheses in time order"
                    );
                }
                citations.push(Citation {
                    id: id.clone(),
                    relation,
                    snapshot: snapshot(e)?,
                });
            }
        }
        Ok(citations)
    }

    fn entity(self, world: &World) -> Result<Entity> {
        ensure!(!world.entities.contains_key(&self.id), "id already exists");
        let citations = self.citations(world)?;
        let links = citations.iter().map(|c| c.id.clone()).collect();
        let label = self.text.chars().take(128).collect();
        let source = self.source.clone();
        let r = Record {
            case: self.case,
            kind: self.kind,
            text: self.text,
            source: self.source,
            reference: self.reference,
            at: self.at,
            citations,
            history: vec![],
        };
        r.validate(&self.id)?;
        let edges: Vec<_> = r.citations.iter().map(|c| r.edge(c)).collect();
        let r = serde_json::to_value(r)?;
        bounded(&r)?;
        let (y, x) = (world.entities.len() as f64 * 2.399963229728653).sin_cos();
        Ok(Entity {
            kind: "node".into(),
            label,
            links,
            source,
            status: "inferred".into(),
            observed_at: Some(self.at as f64),
            size: 1.2,
            data: json!({"owner":OWNER,"graph_only":true,"graph_position":[1.1*x,1.1*y,0.],
                "edges":edges,"record":r}),
            ..Entity::default()
        })
    }
}

fn review(world: &World, case: &str, id: &str, event: Review) -> Result<Entity> {
    field(case, "case", 96)?;
    let e = world.entities.get(id).context("unknown case record")?;
    let mut r = load(world, id, e, case)?;
    r.history.push(event);
    r.validate_history()?;
    let mut updated = e.clone();
    updated.data["record"] = serde_json::to_value(r)?;
    bounded(&updated.data["record"])?;
    Ok(updated)
}

fn entry(
    world: &World,
    id: &str,
    r: Record,
    cache: &mut BTreeMap<String, Snapshot>,
) -> Result<Value> {
    let mut row = serde_json::to_value(&r)?;
    row["id"] = json!(id);
    row["decision"] = json!(r.history.last().map_or(&Decision::Open, |v| &v.decision));
    for (i, citation) in r.citations.iter().enumerate() {
        let c = &mut row["citations"][i];
        let Some(e) = world.entities.get(&citation.id) else {
            c["missing_source"] = json!(citation.snapshot.source.trim().is_empty());
            c["state"] = json!("missing");
            c["current"] = Value::Null;
            continue;
        };
        let current = match cache.entry(citation.id.clone()) {
            std::collections::btree_map::Entry::Occupied(v) => v.into_mut(),
            std::collections::btree_map::Entry::Vacant(v) => v.insert(snapshot(e)?),
        };
        c["current"] = json!(current);
        c["state"] = json!(if !crate::scene::available(e) {
            "missing"
        } else if *current == citation.snapshot {
            "unchanged"
        } else {
            "changed"
        });
        c["missing_source"] =
            json!(citation.snapshot.source.trim().is_empty() || current.source.trim().is_empty());
    }
    Ok(row)
}

fn in_case(e: &Entity, case: &str) -> bool {
    e.data["owner"] == OWNER && e.data["record"]["case"] == case
}

fn report(world: &World, case: &str, only: Option<String>) -> Result<Value> {
    field(case, "case", 96)?;
    let mut cache = BTreeMap::new();
    let mut rows = Vec::new();
    let mut bytes = serde_json::to_vec(&json!({"case":case,"records":[]}))?.len();
    for (id, e) in &world.entities {
        if only.as_ref().is_some_and(|v| v != id) || !in_case(e, case) {
            continue;
        }
        let row = entry(world, id, load(world, id, e, case)?, &mut cache)?;
        bytes += serde_json::to_vec(&row)?.len() + usize::from(!rows.is_empty());
        ensure!(
            bytes <= 1024 * 1024,
            "case report exceeds 1 MiB; select an id"
        );
        rows.push(row);
    }
    ensure!(only.is_none() || !rows.is_empty(), "unknown case record");
    Ok(json!({"case":case,"records":rows}))
}

pub fn apply(world: &mut World, request: Value) -> Result<Value> {
    ensure!(request.is_object(), "expected case request object");
    let (id, entity) = match serde_json::from_value(request)? {
        Request::Add(add) => (add.id.clone(), add.entity(world)?),
        Request::Review {
            case,
            id,
            decision,
            text,
            source,
            at,
        } => {
            let updated = review(
                world,
                &case,
                &id,
                Review {
                    decision,
                    text,
                    source,
                    at,
                },
            )?;
            (id, updated)
        }
        Request::Report { case, id } => return report(world, &case, id),
    };
    let result = json!({"id":id,"case":entity.data["record"]["case"]});
    let previous = world.entities.insert(id.clone(), entity);
    if let Err(error) = model::validate(world) {
        world.entities.remove(&id);
        if let Some(e) = previous {
            world.entities.insert(id, e);
        }
        return Err(error);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hypothesis(id: &str) -> Value {
        json!({"action":"add","case":"audit","id":id,"kind":"hypothesis",
            "text":"Registry link is current","source":"analyst","reference":"row 24076",
            "at":1800000000,"supports":["imo:9144782"]})
    }

    #[cfg(feature = "cli")]
    fn maritime_case() -> Result<World> {
        let mut data = json!({});
        for key in ["ais", "registry", "ports", "sanctions"] {
            let path = format!("{}/maritime/data/{key}.json", env!("CARGO_MANIFEST_DIR"));
            data[key] = serde_json::from_slice(&std::fs::read(path)?)?;
        }
        let mut w = World::default();
        crate::maritime::apply(&mut w, data)?;
        apply(&mut w, hypothesis("h1"))?;
        let mut alternative = hypothesis("h2");
        alternative["text"] = json!("Registry link is historical");
        alternative["supports"] = json!([]);
        alternative["contradicts"] = json!(["company:56398"]);
        alternative["competes"] = json!(["h1"]);
        apply(&mut w, alternative)?;
        Ok(w)
    }

    #[cfg(feature = "cli")]
    #[test]
    fn maritime_hypotheses_are_traversable_and_persistent() -> Result<()> {
        let mut w = maritime_case()?;
        assert!(crate::scene::observed_position(&w, &w.entities["h1"]).is_none());
        assert_eq!(w.entities["h1"].confidence, None);
        let path = crate::traversal::query(&w, json!({"from":"h1","to":"imo:9144782"}))?;
        assert_eq!(path["path"]["edges"][0]["relation"], "supports");
        let query = json!({"action":"report","case":"audit"});
        let report = apply(&mut w, query.clone())?;
        assert_eq!(report["records"][1]["citations"][1]["relation"], "competes");
        let mut w: World = serde_json::from_slice(&serde_json::to_vec(&w)?)?;
        assert_eq!(report, apply(&mut w, query)?);
        Ok(())
    }

    #[cfg(feature = "cli")]
    #[test]
    fn maritime_case_preserves_changed_and_removed_evidence() -> Result<()> {
        let mut w = maritime_case()?;
        let origin = w.entities["imo:9144782"].source.clone();
        let query = json!({"action":"report","case":"audit"});
        w.entities.get_mut("imo:9144782").unwrap().data["aliases"] = json!([]);
        let changed = apply(&mut w, query.clone())?;
        assert_eq!(changed["records"][0]["citations"][0]["state"], "changed");
        let (mut w, _) = crate::script::execute(&w, "world.remove('imo:9144782');")?;
        let missing = apply(&mut w, query)?;
        let c = &missing["records"][0]["citations"][0];
        assert_eq!(c["state"], "missing");
        assert_eq!(c["snapshot"]["source"], origin);
        crate::traversal::query(&w, json!({"from":"h1"}))?;
        Ok(())
    }

    #[test]
    fn review_order_and_atomic_errors() -> Result<()> {
        let mut w: World =
            serde_json::from_value(json!({"entities":{"imo:9144782":{"kind":"node"}}}))?;
        let mut invalid = hypothesis("bad");
        invalid["contradicts"] = invalid["supports"].clone();
        assert!(apply(&mut w, invalid.clone()).is_err());
        invalid["contradicts"] = json!(["absent"]);
        assert!(apply(&mut w, invalid).is_err());
        assert!(apply(&mut w, hypothesis("invalid id")).is_err());
        assert_eq!(w.entities.len(), 1);
        apply(&mut w, hypothesis("h1"))?;
        crate::analysis::planar(&mut w, 1)?;
        let mut review = json!({"action":"review","case":"audit","id":"h1","decision":"disputed",
            "text":"Requires corroboration","source":"editor","at":1800000001});
        apply(&mut w, review.clone())?;
        review["at"] = json!(1800000002);
        review["decision"] = json!("rejected");
        apply(&mut w, review.clone())?;
        let before = w.clone();
        review["at"] = json!(1800000001);
        assert!(apply(&mut w, review).is_err());
        assert!(apply(&mut w, hypothesis("h1")).is_err());
        let value = apply(&mut w, json!({"action":"report","case":"audit","id":"h1"}))?;
        let row = &value["records"][0];
        assert_eq!(row["decision"], "rejected");
        assert_eq!(row["history"][0]["decision"], "disputed");
        assert_eq!(row["citations"][0]["state"], "unchanged");
        assert_eq!(row["citations"][0]["missing_source"], true);
        assert_eq!(w, before);
        Ok(())
    }

    fn review_request() -> Value {
        json!({"action":"review","case":"audit","id":"h1","decision":"open",
            "source":"reviewer","text":"Check the original","at":1800000003})
    }

    fn reviewed_claim() -> Result<World> {
        let mut w: World =
            serde_json::from_value(json!({"entities":{"imo:9144782":{"kind":"node"}}}))?;
        let mut claim = hypothesis("h1");
        claim["kind"] = json!("claim");
        apply(&mut w, claim)?;
        let mut event = review_request();
        event["at"] = json!(1800000002);
        apply(&mut w, event)?;
        apply(&mut w, review_request())?;
        Ok(w)
    }

    fn rejects_both(mut w: World, context: &str) {
        let before = w.clone();
        let report = json!({"action":"report","case":"audit"});
        assert!(apply(&mut w, report).is_err(), "report accepted {context}");
        assert!(
            apply(&mut w, review_request()).is_err(),
            "review accepted {context}"
        );
        assert_eq!(w, before);
    }

    #[test]
    fn loaded_claim_and_history_require_valid_fields() -> Result<()> {
        let w = reviewed_claim()?;
        for (path, value) in [
            ("/source", json!(" ")),
            ("/text", json!("x".repeat(4097))),
            ("/reference", json!("")),
            ("/at", json!(8_640_000_000_001_i64)),
            ("/history/0/at", json!(1799999999)),
            ("/history/1/at", json!(1800000001)),
            ("/history/0/source", json!("")),
            ("/history/1/text", json!("  ")),
            ("/history/1/decision", json!("certain")),
            ("/history/1/at", json!(8_640_000_000_001_i64)),
        ] {
            let mut bad = w.clone();
            let r = &mut bad.entities.get_mut("h1").unwrap().data["record"];
            *r.pointer_mut(path).unwrap() = value;
            rejects_both(bad, path);
        }
        let mut bad = w;
        let r = &mut bad.entities.get_mut("h1").unwrap().data["record"];
        r["kind"] = json!("source");
        r["reference"] = Value::Null;
        rejects_both(bad, "source without reference");
        Ok(())
    }

    #[test]
    fn historical_citations_survive_removal_but_must_be_well_formed() -> Result<()> {
        let mut w = reviewed_claim()?;
        w.entities.remove("imo:9144782");
        let e = w.entities.get_mut("h1").unwrap();
        e.links.clear();
        e.data["edges"] = json!([]);
        apply(&mut w, review_request())?;
        let row = apply(&mut w, json!({"action":"report","case":"audit"}))?;
        assert_eq!(row["records"][0]["citations"][0]["state"], "missing");
        let c = &w.entities["h1"].data["record"]["citations"][0];
        for (path, value) in [
            ("/citations", json!([])),
            ("/citations", json!([c, c])),
            ("/citations/0/id", json!("h1")),
            ("/citations/0/id", json!("bad id")),
            ("/citations/0/relation", json!("arbitrary")),
            ("/citations/0/relation", json!("competes")),
            ("/citations/0/snapshot/checksum", json!("bogus")),
            ("/citations/0/snapshot/status", json!("observed")),
            ("/citations/0/snapshot/confidence", json!(1.1)),
            ("/citations/0/snapshot/source", json!("x".repeat(2049))),
        ] {
            let mut bad = w.clone();
            let r = &mut bad.entities.get_mut("h1").unwrap().data["record"];
            *r.pointer_mut(path).unwrap() = value;
            rejects_both(bad, path);
        }
        Ok(())
    }

    #[test]
    fn competitor_must_be_valid_even_after_reload() -> Result<()> {
        let mut w: World =
            serde_json::from_value(json!({"entities":{"imo:9144782":{"kind":"node"}}}))?;
        apply(&mut w, hypothesis("other"))?;
        let mut add = hypothesis("h1");
        add["competes"] = json!(["other"]);
        apply(&mut w, add)?;
        let mut bad = w.clone();
        bad.entities.get_mut("other").unwrap().data["record"]["case"] = json!("elsewhere");
        rejects_both(bad.clone(), "cross-case competitor");
        let stripped = bad.entities.get_mut("h1").unwrap();
        stripped.links.pop();
        stripped.data["edges"].as_array_mut().unwrap().pop();
        rejects_both(bad, "cross-case competitor without graph link");
        w.entities.remove("other");
        let e = w.entities.get_mut("h1").unwrap();
        e.links.pop();
        e.data["edges"].as_array_mut().unwrap().pop();
        apply(&mut w, review_request())?;
        let r = &mut w.entities.get_mut("h1").unwrap().data["record"];
        r["citations"][1]["snapshot"]["observed_at"] = json!(1800000001.0);
        rejects_both(w, "future competitor snapshot");
        Ok(())
    }
}
