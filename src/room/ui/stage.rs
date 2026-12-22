use super::*;
use crate::room::{GRAPH, Projection, STAGE, scene};

fn tag_position(label: &scene::Label, scale: f32, w: f32, h: f32) -> [f32; 3] {
    let width = (label.text.chars().count() as f32 * 6.8 + 16.).min(174.);
    let x = label.x / scale + 8.;
    let x = if x + width > w - 6. {
        (x - width - 28.).max(0.)
    } else {
        x
    };
    let y = (label.y / scale - 10.).clamp(0., (h - 32.).max(0.));
    [x, y, width]
}

fn tag(label: &scene::Label, [x, y, width]: [f32; 3], graph: bool, active: bool) -> El {
    let id = label.id.clone();
    control(&format!("tag:{graph}:{id}"), &label.text, move |s| {
        s.graph_active = graph;
        s.select(Some(id.clone()));
    })
    .pin(Some(x), Some(y), None, None)
    .w(width)
    .h(21.)
    .px(6.)
    .radius(4.)
    .a11y_selected(active)
    .fill(if active {
        c(SELECT)
    } else {
        c(BASE).alpha(0.82)
    })
    .child(
        typeface(&label.text, 11.5, if active { BASE } else { INK })
            .w_full()
            .truncate(),
    )
}

fn neighbors(s: &Room, graph: bool) -> std::collections::HashSet<String> {
    let Some(id) = &s.world.selected else {
        return Default::default();
    };
    let layout = s.graph.as_ref().filter(|_| graph).map(|g| g.borrow());
    let entities = &layout.as_deref().unwrap_or(&s.world).entities;
    let Some(selected) = entities.get(id) else {
        return Default::default();
    };
    let incoming = entities
        .iter()
        .filter(|(_, e)| e.links.contains(id))
        .map(|(key, _)| key);
    selected
        .links
        .iter()
        .chain(incoming)
        .take(512)
        .cloned()
        .collect()
}

fn annotations(mut stage: El, s: &Room, p: &Projection, [w, h]: [f32; 2], graph: bool) -> El {
    let selected = |label: &&scene::Label| s.world.selected.as_ref() == Some(&label.id);
    let labels = &p.scene.labels;
    let mut occupied: Vec<[f32; 3]> = Vec::new();
    let limit = ((w * h / 44000.) as usize).clamp(4, 36);
    let stride = (labels.len() / (limit * 3)).max(1);
    let adjacent = neighbors(s, graph);
    for label in labels
        .iter()
        .filter(selected)
        .chain(labels.iter().filter(|l| adjacent.contains(&l.id)))
        .chain(
            labels
                .iter()
                .step_by(stride)
                .filter(|l| !selected(l) && !adjacent.contains(&l.id)),
        )
        .take(512)
    {
        if occupied.len() >= limit {
            break;
        }
        let [x, y, width] = tag_position(label, p.scale, w, h);
        let other = label.x / p.scale - width - 24.;
        let Some(x) = [x, other]
            .into_iter()
            .find(|&x| fits(&occupied, x, y, width))
        else {
            continue;
        };
        occupied.push([x, y, x + width]);
        stage = stage.child(tag(label, [x, y, width], graph, selected(&label)));
    }
    stage
}

fn fits(occupied: &[[f32; 3]], x: f32, y: f32, width: f32) -> bool {
    x >= 0.
        && !occupied
            .iter()
            .any(|&[left, top, right]| (y - top).abs() < 25. && x < right && x + width > left)
}

fn canvas(key: &str, graph: bool) -> El {
    el().key(key)
        .role("canvas")
        .label(if graph { "Graph" } else { "Scene" })
        .effect(if graph { GRAPH } else { STAGE })
        .min_w(0.)
        .grow(1.)
        .min_h(0.)
        .clip_soft(0.)
        .cursor(Cursor::Grab)
        .on_drag(move |s: &mut Room, d, tx| {
            s.graph_active = graph;
            s.drag(d, tx);
        })
        .on_wheel(move |s: &mut Room, event, tx| {
            s.graph_active = graph;
            s.zoom(-event.dy * 0.004);
            tx.instant();
            true
        })
        .on_magnify(move |s: &mut Room, event, tx| {
            s.graph_active = graph;
            s.zoom(-event.delta);
            tx.instant();
            true
        })
}

fn projection(s: &Room, graph: bool, size: [u32; 2], scale: f32) -> Projection {
    if !graph {
        return Projection::build(&s.world, size, scale);
    }
    let mut layout = s.graph.as_ref().unwrap().borrow_mut();
    layout.time = s.world.time;
    layout.speed = s.world.speed;
    layout.selected.clone_from(&s.world.selected);
    Projection::build(&layout, size, scale)
}

fn hint(s: &Room, p: &Projection, graph: bool) -> Option<El> {
    if s.view_error {
        return Some(typeface("Projection unavailable", 12., SELECT));
    }
    if p.scene.truncated {
        return Some(
            typeface("Partial scene · Rendering limit reached", 12., SELECT).key(if graph {
                "graph-render-limit"
            } else {
                "render-limit"
            }),
        );
    }
    if s.graph.is_none() && !p.sampled {
        return None;
    }
    Some(pane_caption(s, p, graph))
}

fn pane_caption(s: &Room, p: &Projection, graph: bool) -> El {
    let title = if graph || s.world.view == "graph" {
        "Graph"
    } else {
        "Atlas"
    };
    let count = grouped(p.scene.points.len());
    let detail = if p.sampled { "sampled" } else { "visible" };
    let color = if graph == s.graph_active { SAGE } else { MUTED };
    typeface(format!("{title}   ·   {count} {detail}"), 11.5, color)
}

fn stage(s: &Room, cx: &Cx<Room>, graph: bool) -> El {
    let key = if graph { "graph-stage" } else { "stage" };
    let bounds = cx.layout_size(key).unwrap_or([1., 1.]);
    let scale = cx.env().scale;
    let size = bounds.map(|v| (v * scale).round().max(1.) as u32);
    let p = projection(s, graph, size, scale);
    let mut stage = canvas(key, graph);
    if s.labels {
        stage = annotations(stage, s, &p, bounds, graph);
    }
    if s.chrome
        && let Some(hint) = hint(s, &p, graph)
    {
        stage = stage.child(
            row()
                .pin(Some(12.), None, None, Some(12.))
                .px(8.)
                .h(24.)
                .radius(4.)
                .fill(c(BASE).alpha(0.9))
                .center_y()
                .child(hint),
        );
    }
    if empty(&p.scene) {
        stage = stage
            .center()
            .child(typeface("No visible entities", 14., MUTED));
    }
    if graph {
        s.graph_projection.replace(Some(p));
    } else {
        s.projection.replace(Some(p));
    }
    stage
}

fn empty(scene: &scene::Scene) -> bool {
    scene.vertices.is_empty()
        && scene.earth.is_none()
        && scene.density.is_none()
        && scene.clouds.is_empty()
        && scene.points.is_empty()
}

pub(super) fn workspace(s: &Room, cx: &Cx<Room>) -> El {
    let first = stage(s, cx, false);
    if s.graph.is_none() {
        return first.w_full();
    }
    row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(first.w(0.).h_full())
        .child(divider())
        .child(stage(s, cx, true).w(0.).h_full())
}
