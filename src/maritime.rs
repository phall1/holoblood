//! Offline materialization of the documentary graph in maritime/world.js.
use crate::model::{self, Entity, World};
use anyhow::{Context, Result, ensure};
use glam::DVec3;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const GUIDE: &str = r#"Import {ais,ports,registry,sanctions} as in maritime/data/*.json.
Each snapshot needs title, HTTP(S) source and fetched (ISO timestamp with zone).
AIS vessels have imo, name, mmsi and points [[Unix seconds,lon,lat],...].
Ports and AIS fixes use the unit globe. Tracks hold the latest known fix;
documentary nodes without coordinates are graph-only. IMO checksums gate joins.
Links follow vessel → designation → regime and vessel → company. data.edges
records source key, reference, observed_at (retrieval) and optional since
(effective date), in Unix seconds. Retrieval retains fractional seconds.
Optional edge confidence stays with its evidence. Unspecified confidence stays unset.
data.provenance retains source credits, license and changes when supplied.
Refresh replaces the maritime subset atomically and sets time to the latest fix.
No proximity or port calls inferred."#;

const OWNER: &str = "maritime/v1";
type Graph = BTreeMap<String, Entity>;

fn text<'a>(row: &'a Value, key: &str) -> Result<&'a str> {
    row[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("missing {key}"))
}

fn digits(s: &str) -> Result<i64> {
    ensure!(s.bytes().all(|b| b.is_ascii_digit()), "expected digits");
    Ok(s.parse()?)
}

// Days before January 1 in the proleptic Gregorian calendar.
fn days_before(year: i64) -> i64 {
    let y = year - 1;
    365 * y + y / 4 - y / 100 + y / 400
}

fn midnight(s: &str) -> Result<i64> {
    ensure!(
        s.is_ascii() && s.len() == 10 && &s[4..5] == "-" && &s[7..8] == "-",
        "invalid date {s}"
    );
    let year = digits(&s[..4])?;
    let month = digits(&s[5..7])? as usize;
    let day = digits(&s[8..])?;
    let feb = days_before(year + 1) - days_before(year) - 337;
    let months = [31, feb, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    ensure!(
        year > 0 && (1..=12).contains(&month) && (1..=months[month - 1]).contains(&day),
        "invalid date {s}"
    );
    let days =
        days_before(year) - days_before(1970) + months[..month - 1].iter().sum::<i64>() + day - 1;
    Ok(days * 86400)
}

fn hours_minutes(s: &str) -> Result<i64> {
    ensure!(s.len() == 5 && &s[2..3] == ":", "expected HH:MM");
    let h = digits(&s[..2])?;
    let m = digits(&s[3..])?;
    ensure!(h < 24 && m < 60, "invalid time {s}");
    Ok(h * 3600 + m * 60)
}

fn timestamp(s: &str) -> Result<f64> {
    ensure!(
        s.is_ascii() && s.len() >= 20 && &s[10..11] == "T" && &s[16..17] == ":",
        "invalid timestamp {s}"
    );
    let base = midnight(&s[..10])? + hours_minutes(&s[11..16])?;
    let sec = digits(&s[17..19])?;
    ensure!(sec < 60, "invalid seconds");
    let (fraction, offset) = if let Some(rest) = s[19..].strip_suffix('Z') {
        (rest, 0)
    } else {
        ensure!(s.len() >= 25, "expected timezone");
        let (rest, zone) = s[19..].split_at(s.len() - 25);
        let sign = match &zone[..1] {
            "+" => 1,
            "-" => -1,
            _ => anyhow::bail!("expected timezone"),
        };
        (rest, sign * hours_minutes(&zone[1..])?)
    };
    let mut time = (base + sec - offset) as f64;
    if !fraction.is_empty() {
        let decimals = fraction
            .strip_prefix('.')
            .context("invalid fractional seconds")?;
        ensure!(
            !decimals.is_empty() && decimals.bytes().all(|c| c.is_ascii_digit()),
            "invalid fractional seconds"
        );
        time += fraction.parse::<f64>()?;
    }
    Ok(time)
}

fn confidence(row: &Value) -> Result<Option<f64>> {
    if row["confidence"].is_null() {
        return Ok(None);
    }
    let n = row["confidence"]
        .as_f64()
        .context("expected numeric confidence")?;
    ensure!((0.0..=1.).contains(&n), "invalid confidence");
    Ok(Some(n))
}

struct Source<'a> {
    key: &'static str,
    url: &'a str,
    provenance: Value,
    fetched: f64,
    confidence: Option<f64>,
    rows: &'a [Value],
}

fn source_url(doc: &Value) -> Result<&str> {
    let url = text(doc, "source")?;
    let (scheme, rest) = url.split_once("://").context("expected HTTP(S) source")?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    ensure!(
        matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
            && !host.is_empty()
            && !url.contains(char::is_whitespace)
            && url.len() <= 2048,
        "invalid source URL"
    );
    Ok(url)
}

fn provenance(doc: &Value) -> Result<Value> {
    let mut credits = json!({"title":text(doc,"title")?});
    for field in ["attribution", "license", "changes", "archive", "reportDate"] {
        if doc.get(field).is_some() {
            credits[field] = json!(text(doc, field)?);
        }
    }
    ensure!(
        serde_json::to_vec(&credits)?.len() <= 4096,
        "source credits too long"
    );
    Ok(credits)
}

impl<'a> Source<'a> {
    fn read(data: &'a Value, key: &'static str, field: &str) -> Result<Self> {
        let doc = &data[key];
        let url = source_url(doc)?;
        Ok(Self {
            key,
            url,
            provenance: provenance(doc)?,
            fetched: timestamp(text(doc, "fetched")?)?,
            confidence: confidence(doc)?,
            rows: doc[field]
                .as_array()
                .with_context(|| format!("expected {key}.{field} array"))?,
        })
    }

    fn node(&self, kind: &str, label: &str, row: &Value) -> Result<Entity> {
        Ok(Entity {
            kind: "node".into(),
            label: label.into(),
            source: self.url.into(),
            observed_at: Some(self.fetched),
            status: "observed".into(),
            confidence: confidence(row)?.or(self.confidence).map(|v| v as f32),
            data: json!({"owner":OWNER,"kind":kind,"source":self.key,"fetched":self.fetched,
                "provenance":self.provenance,"graph_only":true,"edges":[],"aliases":[]}),
            ..Default::default()
        })
    }

    fn connect(&self, from: &mut Entity, to: &str, relation: &str, row: &Value) -> Result<()> {
        let observed = if self.fetched.fract() == 0. {
            json!(self.fetched as i64)
        } else {
            json!(self.fetched)
        };
        let mut edge = json!({"to":to,"relation":relation,"source":self.key,
            "reference":text(row,"reference")?,"observed_at":observed});
        if !row["date"].is_null() && row["date"] != "" {
            edge["since"] = json!(midnight(text(row, "date")?)?);
        }
        if let Some(value) = confidence(row)?.or(self.confidence) {
            edge["confidence"] = json!(value);
        }
        from.links.push(to.into());
        from.data["edges"].as_array_mut().unwrap().push(edge);
        Ok(())
    }
}

fn ship<'a>(graph: &'a mut Graph, source: &Source, row: &Value) -> Result<&'a mut Entity> {
    let imo = text(row, "imo")?;
    ensure!(
        imo.len() == 7 && !imo.starts_with('0') && imo.bytes().all(|c| c.is_ascii_digit()),
        "invalid IMO {imo}"
    );
    let sum: u32 = imo
        .bytes()
        .zip((2..=7).rev())
        .map(|(d, w)| u32::from(d - b'0') * w)
        .sum();
    ensure!(
        sum % 10 == u32::from(imo.as_bytes()[6] - b'0'),
        "invalid IMO checksum {imo}"
    );
    let name = text(row, "name")?;
    let e = graph
        .entry(format!("imo:{imo}"))
        .or_insert(source.node("vessel", name, row)?);
    e.data["imo"] = json!(imo);
    let aliases = e.data["aliases"].as_array_mut().unwrap();
    if e.label != name && !aliases.iter().any(|a| a == name) {
        aliases.push(json!(name));
    }
    Ok(e)
}

fn sphere(lon: f64, lat: f64) -> Result<DVec3> {
    ensure!(lon.abs() <= 180. && lat.abs() <= 90., "invalid coordinates");
    let (x, z) = lon.to_radians().sin_cos();
    let (y, r) = lat.to_radians().sin_cos();
    Ok(DVec3::new(r * x, y, r * z))
}

fn tracks(graph: &mut Graph, source: &Source) -> Result<()> {
    let mut mmsis = BTreeSet::new();
    let mut fixes = 0;
    for row in source.rows {
        let id = text(row, "mmsi")?;
        ensure!(
            id.len() == 9
                && matches!(id.as_bytes()[0], b'2'..=b'7')
                && id.bytes().all(|c| c.is_ascii_digit())
                && mmsis.insert(id),
            "invalid or duplicate MMSI {id}"
        );
        let ship = ship(graph, source, row)?;
        let pts = row["points"].as_array().context("expected AIS points")?;
        ensure!(
            ship.kind != "track" && !pts.is_empty(),
            "empty or duplicate track {id}"
        );
        fixes += pts.len();
        ensure!(fixes <= 500_000, "too many fixes");
        ship.kind = "track".into();
        ship.data["graph_only"] = json!(false);
        ship.data["geo"] = json!(true);
        ship.data["mmsi"] = json!(id);
        ship.data["type"] = row["type"].clone();
        ship.data["interpolation"] = json!("step");
        samples(ship, pts, source.fetched)?;
    }
    Ok(())
}

fn samples(ship: &mut Entity, pts: &[Value], fetched: f64) -> Result<()> {
    let mut samples = Vec::with_capacity(pts.len());
    let mut breaks = Vec::new();
    let mut previous = 0.;
    let mut last = DVec3::ZERO;
    for (i, point) in pts.iter().enumerate() {
        let [t, lon, lat]: [f64; 3] = serde_json::from_value(point.clone())?;
        ensure!(
            t.fract() == 0. && t > previous && t <= fetched,
            "invalid AIS timestamp {t}"
        );
        let p = sphere(lon, lat)?;
        let dt = t - previous;
        let km = 12742.0176 * (p.distance(last) * 0.5).min(1.).asin();
        if i > 0 && (dt > 1800. || km * 3600. > 60. * dt * 1.852) {
            breaks.push(i);
        }
        samples.push(json!([t, p.x, p.y, p.z]));
        previous = t;
        last = p;
    }
    ship.observed_at = Some(previous);
    ship.data["samples"] = Value::Array(samples);
    ship.data["breaks"] = json!(breaks);
    Ok(())
}

// World IDs exclude spaces and parentheses. Escape unsafe bytes (including
// the escape marker itself) so distinct regime names remain distinct.
fn regime_id(name: &str) -> String {
    use std::fmt::Write;
    let mut id = String::from("regime:");
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"_:-".contains(&b) {
            id.push(char::from(b));
        } else {
            write!(id, ".{b:02X}").unwrap();
        }
    }
    id
}

fn listings(graph: &mut Graph, source: &Source) -> Result<()> {
    for row in source.rows {
        let reference = text(row, "reference")?;
        let id = format!("designation:{reference}");
        let regime = text(row, "regime")?;
        let target = regime_id(regime);
        let vessel = ship(graph, source, row)?;
        vessel.data["listed"] = json!(true);
        source.connect(vessel, &id, "listed under", row)?;
        let mut entry = source.node("designation", reference, row)?;
        entry.data["record"] = row.clone();
        source.connect(&mut entry, &target, "regime", row)?;
        ensure!(
            graph.insert(id, entry).is_none(),
            "repeated designation {reference}"
        );
        graph
            .entry(target)
            .or_insert(source.node("regime", regime, row)?);
    }
    Ok(())
}

fn companies(graph: &mut Graph, source: &Source) -> Result<()> {
    for row in source.rows {
        let id = format!("company:{}", text(row, "company_id")?);
        source.connect(ship(graph, source, row)?, &id, text(row, "relation")?, row)?;
        graph
            .entry(id)
            .or_insert(source.node("company", text(row, "company")?, row)?);
    }
    Ok(())
}

fn ports(graph: &mut Graph, source: &Source) -> Result<()> {
    for row in source.rows {
        let id = format!("port:{}", text(row, "id")?);
        let mut e = source.node("port", text(row, "name")?, row)?;
        let lon = row["lon"].as_f64().context("missing longitude")?;
        let lat = row["lat"].as_f64().context("missing latitude")?;
        e.position = sphere(lon, lat)?.as_vec3().to_array();
        e.data["graph_only"] = json!(false);
        e.data["geo"] = json!(true);
        e.data["lon"] = json!(lon);
        e.data["lat"] = json!(lat);
        e.data["country"] = row["country"].clone();
        ensure!(graph.insert(id, e).is_none(), "duplicate port");
    }
    Ok(())
}

fn report(graph: &Graph) -> Value {
    let count = |kind: &str| graph.values().filter(|e| e.data["kind"] == kind).count();
    let mut fixes = 0;
    let mut first = None::<f64>;
    let mut last = None::<f64>;
    let mut interrupted = 0;
    let mut matched = 0;
    for e in graph.values().filter(|e| e.kind == "track") {
        let samples = e.data["samples"].as_array().unwrap();
        fixes += samples.len();
        let start = samples[0][0].as_f64().unwrap();
        let end = e.observed_at.unwrap();
        first = Some(first.unwrap_or(start).min(start));
        last = Some(last.unwrap_or(end).max(end));
        interrupted += usize::from(!e.data["breaks"].as_array().unwrap().is_empty());
        matched += usize::from(e.data["listed"] == true);
    }
    let edges = graph.values().map(|e| e.links.len()).sum::<usize>();
    json!({"entities":graph.len(),"edges":edges,"vessels":count("vessel"),
        "tracks":graph.values().filter(|e|e.kind=="track").count(),
        "fixes":fixes,"first":first,"last":last,"matched":matched,"interrupted":interrupted,
        "listed":graph.values().filter(|e|e.data["listed"]==true).count(),
        "ports":count("port"),"companies":count("company"),"relationships":edges-2*count("designation")})
}

fn build(data: &Value) -> Result<Graph> {
    let mut graph = Graph::new();
    tracks(&mut graph, &Source::read(data, "ais", "vessels")?)?;
    listings(&mut graph, &Source::read(data, "sanctions", "vessels")?)?;
    companies(&mut graph, &Source::read(data, "registry", "edges")?)?;
    ports(&mut graph, &Source::read(data, "ports", "ports")?)?;
    Ok(graph)
}

fn marker(e: &mut Entity) {
    let (color, size) = match e.data["kind"].as_str() {
        Some("port") => ("#637d98", 1.3),
        Some("designation") => ("#ff878c", 2.6),
        Some("company") => ("#70d6a1", 2.8),
        Some("regime") => ("#bf9aff", 4.5),
        _ if e.kind == "track" && e.data["listed"] == true => ("#ffbe60", 4.),
        _ if e.kind == "track" => ("#52e4ee", 3.),
        _ if e.data["listed"] == true => ("#db9951", 2.2),
        _ => ("#99b8cc", 2.),
    };
    e.color = color.into();
    e.size = size;
}

pub fn apply(world: &mut World, data: Value) -> Result<Value> {
    let graph = build(&data)?;
    let stats = report(&graph);
    let mut next = world.clone();
    next.entities.retain(|_, e| e.data["owner"] != OWNER);
    let n = graph.len() as f64;
    for (i, (id, mut e)) in graph.into_iter().enumerate() {
        ensure!(
            !next.entities.contains_key(&id),
            "maritime ID collision: {id}"
        );
        // Deterministic golden-angle disk, separate from geographic coordinates.
        let r = ((i as f64 + 0.5) / n).sqrt();
        let (y, x) = (i as f64 * 2.399963229728653).sin_cos();
        e.data["graph_position"] = json!([r * x, r * y, 0.]);
        marker(&mut e);
        next.entities.insert(id, e);
    }
    if next
        .selected
        .as_ref()
        .is_some_and(|id| !next.entities.contains_key(id))
    {
        next.selected = None;
    }
    if let Some(time) = stats["last"].as_f64() {
        next.time = time;
    }
    model::validate(&next)?;
    *world = next;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshots() -> Result<Value> {
        let mut data = json!({});
        for key in ["ais", "registry", "ports", "sanctions"] {
            let path = format!("{}/maritime/data/{key}.json", env!("CARGO_MANIFEST_DIR"));
            data[key] = serde_json::from_slice(&std::fs::read(path)?)?;
        }
        Ok(data)
    }

    #[test]
    fn real_snapshots_join_by_imo_and_retain_evidence() -> Result<()> {
        let data = snapshots()?;
        let mut world = World::default();
        let stats = apply(&mut world, data.clone())?;
        assert_eq!(
            stats["tracks"],
            data["ais"]["vessels"].as_array().unwrap().len()
        );
        assert_eq!(
            stats["ports"],
            data["ports"]["ports"].as_array().unwrap().len()
        );
        assert_eq!(
            stats["relationships"],
            data["registry"]["edges"].as_array().unwrap().len()
        );
        assert!(stats["matched"].as_u64().unwrap() > 0);
        let vessel = &world.entities["imo:9144782"];
        assert_eq!(vessel.links, ["designation:RUS2187", "company:56398"]);
        assert_eq!(vessel.data["aliases"], json!(["Bodhi"]));
        assert_eq!(vessel.data["edges"][0]["since"], 1722384000);
        let registry = &vessel.data["edges"][1];
        assert_eq!(registry["source"], "registry");
        assert_eq!(
            registry["observed_at"].as_f64(),
            Some(timestamp(text(&data["registry"], "fetched")?)?)
        );
        assert!(registry.get("since").is_none());
        assert!(registry["reference"].as_str().unwrap().contains("24076"));
        assert_eq!(world.entities["company:56398"].data["graph_only"], true);
        let port = &world.entities["port:WPI-41670"];
        assert_eq!(port.data["geo"], true);
        assert_eq!(port.size, 1.3);
        verify_markers(&world);
        assert!((glam::Vec3::from(port.position).length() - 1.).abs() < 1e-6);
        let jump = &world.entities["imo:9231468"];
        assert_eq!(jump.data["interpolation"], "step");
        assert!(!jump.data["breaks"].as_array().unwrap().is_empty());
        assert_eq!(jump.confidence, None);
        assert_eq!(jump.source, data["ais"]["source"]);
        assert_eq!(jump.status, "observed");
        let listing = &world.entities["designation:RUS2187"];
        assert_eq!(
            listing.data["provenance"]["attribution"],
            data["sanctions"]["attribution"]
        );
        for (node, key) in [(jump, "ais"), (listing, "sanctions")] {
            for field in ["title", "license", "changes"] {
                assert_eq!(node.data["provenance"][field], data[key][field]);
            }
        }
        verify_traversal(&world)?;
        world.selected = Some("imo:9144782".into());
        let before = world.clone();
        assert_eq!(apply(&mut world, data)?, stats);
        assert_eq!(world, before);
        Ok(())
    }

    fn verify_markers(world: &World) {
        let mut colors = BTreeSet::new();
        for e in world.entities.values() {
            assert!(!e.label.trim().is_empty());
            if e.kind == "track" {
                let expected = if e.data["listed"] == true {
                    "#ffbe60"
                } else {
                    "#52e4ee"
                };
                assert_eq!(e.color, expected);
            }
            colors.insert(&e.color);
        }
        assert_eq!(colors.len(), 8);
    }

    fn verify_traversal(world: &World) -> Result<()> {
        let mut query = json!({"from":"designation:RUS2187","to":"company:56398"});
        let path = crate::traversal::query(world, query.clone())?;
        assert_eq!(
            path["path"]["ids"],
            json!(["designation:RUS2187", "imo:9144782", "company:56398"])
        );
        query["known_at"] = json!(1);
        assert!(crate::traversal::query(world, query)?["path"].is_null());
        let dated = crate::traversal::query(world, json!({"from":"imo:9144782","at":1722384000}))?;
        assert_eq!(dated["edges"].as_array().unwrap().len(), 1);
        assert_eq!(dated["edges"][0]["to"], "designation:RUS2187");
        Ok(())
    }

    fn tiny() -> Value {
        let mut data = json!({});
        for key in ["ais", "registry", "ports", "sanctions"] {
            data[key] = json!({"source":"https://example.org","title":key,"fetched":"1970-01-01T01:01:00+01:00"});
        }
        data["ais"]["vessels"] = json!([{"name":"A","imo":"9144782","mmsi":"228492700","points":[[1,0,0],[60,90,0]],"confidence":0.25}]);
        data["registry"]["edges"] = json!([]);
        data["sanctions"]["vessels"] = json!([]);
        data["ports"]["ports"] = json!([]);
        data
    }

    #[test]
    fn fractional_retrieval_does_not_leak_early() -> Result<()> {
        let mut data = tiny();
        data["registry"]["fetched"] = json!("1970-01-01T00:01:00.125Z");
        data["registry"]["edges"] = json!([{"imo":"9144782","name":"A","company":"B",
            "company_id":"1","relation":"owns","reference":"r","confidence":0.5}]);
        let mut world = World::default();
        apply(&mut world, data)?;
        let ship = &world.entities["imo:9144782"];
        let edge = &ship.data["edges"][0];
        assert_eq!(edge["observed_at"], 60.125);
        assert_eq!(edge["confidence"], 0.5);
        assert!(ship.data.get("edge_confidence").is_none());
        let query =
            |time| crate::traversal::query(&world, json!({"from":"imo:9144782","known_at":time}));
        assert_eq!(query(60)?["edges"], json!([]));
        let result = query(61)?;
        assert_eq!(result["edges"][0]["to"], "company:1");
        assert_eq!(result["edges"][0]["confidence"], 0.5);
        assert_eq!(result["edges"][0]["observed_at"], 60.125);
        Ok(())
    }

    #[test]
    fn observed_track_starts_at_first_fix_and_holds_until_next() -> Result<()> {
        let mut w = World::default();
        apply(&mut w, tiny())?;
        let ship = &w.entities["imo:9144782"];
        assert_eq!(w.time, 60.);
        assert_eq!(ship.data["breaks"], json!([1]));
        w.time = 0.;
        assert_eq!(crate::scene::observed_position(&w, ship), None);
        w.time = 59.;
        assert_eq!(
            crate::scene::observed_position(&w, ship),
            Some([0., 0., 1.])
        );
        Ok(())
    }

    #[test]
    fn refresh_is_atomic_and_scoped() -> Result<()> {
        let mut w = World::default();
        let id = "imo:9144782";
        let other = Entity {
            kind: "node".into(),
            ..Default::default()
        };
        w.entities.insert("mine".into(), other.clone());
        apply(&mut w, tiny())?;
        assert_eq!(w.entities[id].confidence, Some(0.25));
        assert_eq!(w.entities[id].data["samples"][0], json!([1., 0., 0., 1.]));
        w.selected = Some(id.into());
        let before = w.clone();
        apply(&mut w, tiny())?;
        assert_eq!(w, before);
        let mut empty = tiny();
        empty["ais"]["vessels"] = json!([]);
        w.entities.get_mut("mine").unwrap().links.push(id.into());
        let linked = w.clone();
        assert!(apply(&mut w, empty.clone()).is_err());
        assert_eq!(w, linked);
        w = before;
        w.selected = Some(id.into());
        apply(&mut w, empty)?;
        assert!(w.selected.is_none());
        assert_eq!(w.entities, Graph::from([("mine".into(), other.clone())]));
        w.entities.insert(id.into(), other);
        let before = w.clone();
        assert!(apply(&mut w, tiny()).is_err());
        assert_eq!(w, before);
        Ok(())
    }

    #[test]
    fn rejects_invalid_fixes_and_sources() {
        assert!(midnight("1900-02-29").is_err());
        assert!(midnight("2000-02-29").is_ok());
        for (path, bad) in [
            ("/ais/vessels/0/imo", json!("9144783")),
            ("/ais/vessels/0/mmsi", json!("123456789")),
            ("/ais/vessels/0/confidence", json!(1.1)),
            ("/ais/vessels/0/points/1/0", json!(1)),
            ("/ais/vessels/0/points/1/0", json!(61)),
            ("/ais/vessels/0/points/1/2", json!(91)),
            ("/registry/fetched", json!("2024-01-01T00:00:00")),
            ("/ports/source", json!("file:///x")),
        ] {
            let mut data = tiny();
            *data.pointer_mut(path).unwrap() = bad;
            assert!(apply(&mut World::default(), data).is_err(), "{path}");
        }
    }
}
