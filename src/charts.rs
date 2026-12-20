//! Charts are ordinary atlas entities. Keep the same two IDs across redraws.
use crate::model::{Entity, World, validate};
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use serde::Deserialize;
use serde_json::{Value, json};

pub const GUIDE: &str = r##"world.chart(id, spec) creates or redraws a node at id and geometry at id:plot.
Use a 1..91 character entity id to leave room for :plot. Both IDs must be
free or owned by this chart. Returns {id,kind,ids,count}; count is the input length.
Both entities carry data.chart (group id), source and status.
Supply a nonblank source and explicit
status (observed, simulated, inferred or predicted). Optional: confidence,
observed_at, label, color "#rrggbb", position [x,y,z] (origin, default [0,0,0]).
world.chart("load",{kind:"sparkline",values:[3,2,5],source:"exercise",status:"simulated"})
Sparkline: 2..4096 values, evenly spaced along +X; min..max maps to 0..height
(flat series at half height). Histogram: kind:"histogram", values:[2,0,4]
are 1..256 nonnegative bin counts, scaled from zero to the tallest bar.
Both use width (default 2), height (1); bars extend along Z by depth (0.1).
Vector field: kind:"vector_field", vectors:[[x,y,z,dx,dy,dz],...], 1..512
local arrows. scale (default 1) multiplies displacement only. Zero vectors
are skipped; include at least one nonzero vector. See demo/charts.js."##;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec<'a> {
    kind: &'a str,
    source: &'a str,
    status: &'a str,
    confidence: Option<f32>,
    observed_at: Option<f64>,
    #[serde(default)]
    position: [f32; 3],
    label: Option<&'a str>,
    color: Option<&'a str>,
    width: Option<f32>,
    height: Option<f32>,
    depth: Option<f32>,
    scale: Option<f32>,
    #[serde(default)]
    values: Vec<f64>,
    #[serde(default)]
    vectors: Vec<[f32; 6]>,
}

type Points = Vec<[f32; 3]>;

fn dimension(n: f32) -> Result<f32> {
    ensure!(
        n > 0. && n <= 1e7,
        "expected positive chart dimension <= 1e7"
    );
    Ok(n)
}

fn series(spec: &Spec, bars: bool) -> Result<(&'static str, Points)> {
    ensure!(
        spec.vectors.is_empty() && spec.scale.is_none(),
        "unexpected vector options"
    );
    let range = if bars { 1..=256 } else { 2..=4096 };
    ensure!(
        range.contains(&spec.values.len()),
        "expected {range:?} values"
    );
    let width = dimension(spec.width.unwrap_or(2.))?;
    let height = dimension(spec.height.unwrap_or(1.))?;
    let values = &spec.values;
    ensure!(
        values.iter().all(|n| n.abs() <= f64::MAX / 2.),
        "invalid chart value"
    );
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if bars {
        ensure!(min >= 0., "negative bin count");
        let depth = dimension(spec.depth.unwrap_or(0.1))?;
        return Ok(histogram(values, max, width, height, depth));
    }
    ensure!(spec.depth.is_none(), "depth is only for histograms");
    let step = width / (values.len() - 1) as f32;
    let points = values
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let t = if min == max {
                0.5
            } else {
                (n - min) / (max - min)
            };
            [i as f32 * step, height * t as f32, 0.]
        })
        .collect();
    Ok(("path", points))
}

fn histogram(
    values: &[f64],
    max: f64,
    width: f32,
    height: f32,
    depth: f32,
) -> (&'static str, Points) {
    if max == 0. {
        return ("path", vec![[0.; 3], [width, 0., 0.]]);
    }
    let step = width / values.len() as f32;
    let mut points = Vec::new();
    for (i, &n) in values.iter().enumerate() {
        if n > 0. {
            bar(
                &mut points,
                (i as f32 + 0.5) * step,
                step * 0.4,
                height * (n / max) as f32,
                depth / 2.,
            );
        }
    }
    ("mesh", points)
}

fn bar(points: &mut Points, x: f32, half: f32, h: f32, z: f32) {
    let (l, r) = (x - half, x + half);
    let v = [
        [l, 0., z],
        [r, 0., z],
        [r, h, z],
        [l, h, z],
        [l, 0., -z],
        [r, 0., -z],
        [r, h, -z],
        [l, h, -z],
    ];
    for [a, b, c, d] in [
        [0, 1, 2, 3],
        [5, 4, 7, 6],
        [4, 0, 3, 7],
        [1, 5, 6, 2],
        [3, 2, 6, 7],
        [4, 5, 1, 0],
    ] {
        points.extend([v[a], v[b], v[c], v[a], v[c], v[d]]);
    }
}

fn field(spec: &Spec) -> Result<Points> {
    ensure!(
        spec.values.is_empty()
            && spec.width.is_none()
            && spec.height.is_none()
            && spec.depth.is_none(),
        "unexpected series options"
    );
    ensure!(
        (1..=512).contains(&spec.vectors.len()),
        "expected 1..=512 vectors"
    );
    let scale = dimension(spec.scale.unwrap_or(1.))?;
    let mut points = Vec::new();
    for &[x, y, z, dx, dy, dz] in &spec.vectors {
        let start = Vec3::new(x, y, z);
        let delta = Vec3::new(dx, dy, dz) * scale;
        if delta == Vec3::ZERO {
            continue;
        }
        let direction = delta.try_normalize().context("invalid displacement")?;
        let neck = start + delta * 0.68;
        // Two perpendicular fins keep the arrowhead visible from the side.
        let (u, v) = direction.any_orthonormal_pair();
        for axis in [u, v] {
            let wing = axis * delta.length() * 0.15;
            points.extend(
                [
                    start,
                    neck - wing * 0.14,
                    neck + wing * 0.14,
                    neck - wing,
                    start + delta,
                    neck + wing,
                ]
                .map(|p| p.to_array()),
            );
        }
    }
    ensure!(!points.is_empty(), "expected a nonzero vector");
    Ok(points)
}

fn parse(spec: &Value) -> Result<Spec<'_>> {
    for (key, max) in [("values", 4096), ("vectors", 512)] {
        if let Some(rows) = spec[key].as_array() {
            ensure!(rows.len() <= max, "too many {key}");
        }
    }
    let s = Spec::deserialize(spec)?;
    ensure!(
        !s.source.trim().is_empty() && !s.status.is_empty(),
        "chart requires source and status"
    );
    Ok(s)
}

fn geometry(s: &Spec) -> Result<(&'static str, Points)> {
    match s.kind {
        "sparkline" => series(s, false),
        "histogram" => series(s, true),
        "vector_field" => Ok(("mesh", field(s)?)),
        _ => anyhow::bail!("unknown chart kind: {}", s.kind),
    }
}

pub fn chart(world: &mut World, id: &str, spec: &Value) -> Result<Value> {
    ensure!((1..=91).contains(&id.len()), "chart id must be 1..91 bytes");
    let s = parse(spec)?;
    let (kind, points) = geometry(&s)?;
    let ids = [id.to_owned(), format!("{id}:plot")];
    let count = s.values.len() + s.vectors.len();
    let mut next = world.clone();
    for (key, role) in ids.iter().zip(["origin", "plot"]) {
        if let Some(old) = world.entities.get(key) {
            ensure!(
                old.data["chart"] == id && old.data["chart_role"] == role,
                "chart conflicts with existing entity {key}"
            );
        }
        let mut e = Entity {
            kind: kind.into(),
            position: s.position,
            color: s.color.unwrap_or("#59eaff").into(),
            source: s.source.into(),
            status: s.status.into(),
            confidence: s.confidence,
            observed_at: s.observed_at,
            data: json!({"chart":id,"chart_role":role,"chart_kind":s.kind}),
            ..Default::default()
        };
        if role == "origin" {
            e.kind = "node".into();
            e.label = s.label.unwrap_or(id).into();
            e.data["spec"] = spec.clone();
        } else {
            e.data["points"] = json!(points);
        }
        next.entities.insert(key.clone(), e);
    }
    validate(&next)?;
    *world = next;
    Ok(json!({"id":id,"kind":s.kind,"ids":ids,"count":count}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(kind: &str, values: Value) -> Value {
        json!({"kind":kind,"values":values,"source":"fixture","status":"simulated","position":[1,2,3]})
    }

    #[test]
    fn demo_runs_in_psychoscript_and_redraws_in_place() {
        let demo = include_str!("../demo/charts.js");
        let (world, result) = crate::script::execute(&World::default(), demo).unwrap();
        assert_eq!(result.as_array().unwrap().len(), 3);
        assert_eq!(world.entities.len(), 6);
        validate(&world).unwrap();
        let (redrawn, _) = crate::script::execute(&world, demo).unwrap();
        assert_eq!(redrawn, world);
    }

    #[test]
    fn redraw_keeps_ids_and_local_coordinates() {
        let mut w = World::default();
        let s = spec("sparkline", json!([-2, 0, 2]));
        let result = chart(&mut w, "a", &s).unwrap();
        assert_eq!(result["ids"], json!(["a", "a:plot"]));
        assert_eq!(w.entities["a"].data["spec"], s);
        for e in w.entities.values() {
            assert_eq!(e.position, [1., 2., 3.]);
            assert_eq!(e.source, "fixture");
            assert_eq!(e.status, "simulated");
        }
        assert_eq!(
            w.entities["a:plot"].data["points"],
            json!([[0., 0., 0.], [1., 0.5, 0.], [2., 1., 0.]])
        );
        chart(&mut w, "a", &spec("sparkline", json!([5, 5]))).unwrap();
        assert_eq!(w.entities["a:plot"].data["points"][0][1], 0.5);
        chart(&mut w, "a", &spec("histogram", json!([2, 0, 4]))).unwrap();
        assert_eq!(w.entities.len(), 2);
        let plot = &w.entities["a:plot"];
        assert_eq!(plot.kind, "mesh");
        let p = plot.data["points"].as_array().unwrap();
        assert_eq!(p.len(), 72);
        assert_eq!(p[2][1], 0.5);
        assert_eq!(p[38][1], 1.);
        chart(&mut w, "a", &spec("histogram", json!([0, 0]))).unwrap();
        assert_eq!(w.entities["a:plot"].kind, "path");
    }

    #[test]
    fn scaled_vertical_arrow_and_zero_vector() {
        let mut w = World::default();
        let s = json!({"kind":"vector_field","scale":2,"source":"lab","status":"observed",
            "vectors":[[0,0,0,0,0,0],[1,2,3,0,-2,0]]});
        chart(&mut w, "wind", &s).unwrap();
        let p = w.entities["wind:plot"].data["points"].as_array().unwrap();
        assert_eq!(p.len(), 12);
        assert_eq!(p[4], json!([1., -2., 3.]));
    }

    #[test]
    fn reserves_space_for_plot_suffix() {
        let mut w = World::default();
        let s = spec("sparkline", json!([1, 2]));
        chart(&mut w, &"a".repeat(91), &s).unwrap();
        assert!(chart(&mut w, &"a".repeat(92), &s).is_err());
        assert_eq!(w.entities.len(), 2);
    }

    #[test]
    fn rejects_collisions_and_invalid_redraws_atomically() {
        let mut w = World::default();
        let s = spec("sparkline", json!([1, 2]));
        chart(&mut w, "x", &s).unwrap();
        let before = w.clone();
        assert!(chart(&mut w, "x:plot", &s).is_err());
        for bad in [
            spec("sparkline", json!([1])),
            spec("histogram", json!([-1])),
            spec("histogram", json!(vec![1; 257])),
            spec("sparkline", json!(vec![1; 4097])),
            json!({"kind":"sparkline","values":[1,2]}),
            json!({"kind":"vector_field","source":"test","status":"simulated","vectors":vec![[1;6];513]}),
        ] {
            assert!(chart(&mut w, "x", &bad).is_err());
        }
        let mut invalid = s.clone();
        invalid["color"] = json!("bad");
        assert!(chart(&mut w, "x", &invalid).is_err());
        assert_eq!(w, before);
        w.entities.remove("x");
        w.entities.get_mut("x:plot").unwrap().data["chart"] = json!("other");
        let before = w.clone();
        assert!(chart(&mut w, "x", &s).is_err());
        assert_eq!(w, before);
    }
}
