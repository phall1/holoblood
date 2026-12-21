use super::{GRAPH, Projection, Room, STAGE, scene};
use crate::{
    density::{Cell, Density},
    model::{Entity, World},
};
use rune::{Color, Cursor, Cx, El, ScrollSpec, TextStyle, col, el, row, spacer, text};

const BASE: &str = "#091320";
const TILE: &str = "#122335";
const LINE: &str = "#213448";
const INK: &str = "#e0f1fa";
const MUTED: &str = "#93aac0";
const ICE: &str = "#68e1ee";
const GOLD: &str = "#ffca74";
const PAGE: usize = 48;

fn c(hex: &str) -> Color {
    rune::color::hex(hex).unwrap_or(Color::WHITE)
}

fn typeface(value: impl Into<String>, size: f32, color: &str) -> El {
    text(value).font(TextStyle::new(size, 550.)).color(c(color))
}

fn dot(color: &str) -> El {
    el().size(7., 7.).radius(4.).fill(c(color))
}

fn button(key: &str, title: &str, active: bool, action: impl Fn(&mut Room) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .center()
        .h(30.)
        .px(11.)
        .radius(7.)
        .fill(c(if active { "#163d50" } else { TILE }))
        .hover(c(ICE).alpha(0.1))
        .press(c(ICE).alpha(0.18))
        .cursor(Cursor::Pointer)
        .on_press(action)
        .child(typeface(title, 12., if active { ICE } else { INK }))
}

fn header(s: &Room, inset: f32) -> El {
    let color = if s.stale { GOLD } else { "#6ce6ae" };
    let state = if s.stale { "RETRYING" } else { "SYNCED" };
    let mut modes = row().gap(4.);
    for (view, title) in [("atlas", "Atlas"), ("graph", "Graph"), ("field", "Field")] {
        let current = if s.world.view.is_empty() {
            "atlas"
        } else {
            &s.world.view
        };
        modes = modes.child(button(
            view,
            title,
            s.graph.is_none() && current == view,
            move |s| s.switch_view(view),
        ));
    }
    modes = modes.child(button(
        "linked",
        "Linked · L",
        s.graph.is_some(),
        Room::toggle_linked,
    ));
    row()
        .w_full()
        .h(58.)
        .pl(inset + 20.)
        .pr(20.)
        .gap(12.)
        .center_y()
        .window_drag()
        .child(
            el().size(16., 16.)
                .radius(8.)
                .border(2., c(ICE))
                .center()
                .child(dot(ICE)),
        )
        .child(typeface("HOLORUNE", 14., INK))
        .child(typeface("/", 15., MUTED))
        .child(typeface(&s.name, 13., MUTED).truncate().grow(1.).shrink())
        .child(modes)
        .child(spacer())
        .child(dot(color))
        .child(typeface(state, 11., color))
        .child(typeface(format!("rev {}", s.world.revision), 12., MUTED))
}

fn timeline(s: &Room, start: f64, end: f64) -> El {
    let progress = ((s.world.time - start) / (end - start)).clamp(0., 1.) as f32;
    row()
        .w_full()
        .center_y()
        .px(18.)
        .gap(12.)
        .pt(6.)
        .child(
            typeface(format!("{start:.1} s"), 11., MUTED)
                .truncate()
                .shrink(),
        )
        .child(
            row()
                .key("scrub")
                .role("slider")
                .label("Track time")
                .cursor(Cursor::Pointer)
                .grow(1.)
                .min_w(120.)
                .h(24.)
                .center_y()
                .on_drag(Room::scrub)
                .child(
                    row().w_full().h(4.).radius(2.).fill(c(LINE)).child(
                        el().w_frac(progress)
                            .h_full()
                            .radius(2.)
                            .fill(c(ICE))
                            .child(
                                el().pin(None, Some(-4.), Some(-6.), None)
                                    .size(12., 12.)
                                    .radius(6.)
                                    .fill(c(INK))
                                    .border(2., c(ICE)),
                            ),
                    ),
                ),
        )
        .child(
            typeface(format!("{end:.1} s"), 11., MUTED)
                .truncate()
                .shrink(),
        )
}

fn footer(s: &Room) -> El {
    let mut panel = col().w_full();
    if let Some((start, end)) = s.samples {
        panel = panel.child(timeline(s, start, end).key("timeline"));
    }
    panel.child(transport(s).key("transport"))
}

fn transport(s: &Room) -> El {
    let playing = s.world.speed != 0.;
    row()
        .w_full()
        .h(56.)
        .px(18.)
        .gap(7.)
        .center_y()
        .child(
            button(
                "play",
                if playing { "Pause" } else { "Play" },
                playing,
                Room::toggle,
            )
            .w(66.),
        )
        .child(button(
            "reverse",
            "Reverse",
            s.world.speed < 0.,
            Room::reverse,
        ))
        .child(button("back", "−1 s", false, |s| s.world.time -= 1.))
        .child(button("forward", "+1 s", false, |s| s.world.time += 1.))
        .child(
            typeface(format!("T {:+.2} s", s.world.time), 13., ICE)
                .ml(8.)
                .truncate()
                .grow(1.)
                .shrink(),
        )
        .child(
            typeface(format!("{}×", s.world.speed), 12., MUTED)
                .truncate()
                .shrink(),
        )
        .child(button("zoom-out", "−", false, |s| s.zoom(0.18)).label("Zoom out"))
        .child(button("zoom-in", "+", false, |s| s.zoom(-0.18)).label("Zoom in"))
        .child(button("reset", "Reset camera", false, Room::reset_camera))
}

pub(super) fn display_name<'a>(id: &'a str, e: &'a Entity) -> &'a str {
    if !e.label.is_empty() {
        return &e.label;
    }
    e.data["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(id)
}

pub(super) fn coordinates(e: &Entity, world: &World) -> String {
    match scene::observed_position(world, e) {
        Some([x, y, z]) => format!("XYZ   {x:.2}   {y:.2}   {z:.2}"),
        None if e.data["graph_only"] == true => "Graph only · No physical position".into(),
        None => "No position at this time".into(),
    }
}

fn inspector(id: &str, e: &Entity, world: &World) -> El {
    let title = display_name(id, e);
    let status = if e.status.is_empty() {
        "Unclassified"
    } else {
        &e.status
    };
    let source = if e.source.is_empty() {
        "No source"
    } else {
        &e.source
    };
    let confidence = e
        .confidence
        .map(|v| format!("{:.0}%", v * 100.))
        .unwrap_or_default();
    let mut card = col()
        .w_full()
        .padding(14.)
        .gap(8.)
        .radius(10.)
        .fill(c(TILE))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.)
                .child(
                    typeface(title, 14., INK)
                        .grow(1.)
                        .shrink()
                        .truncate_middle(),
                )
                .child(button("clear", "Clear", false, |s| s.select(None))),
        );
    if title != id {
        card = card.child(typeface(id, 11., MUTED).w_full().truncate_middle());
    }
    card = card
        .child(
            row()
                .w_full()
                .center_y()
                .gap(7.)
                .child(dot(GOLD))
                .child(typeface(status, 12., GOLD))
                .child(typeface(confidence, 12., GOLD))
                .child(spacer())
                .child(typeface(&e.kind, 12., MUTED)),
        )
        .child(typeface(source, 12., INK).w_full().truncate_middle())
        .child(
            typeface(coordinates(e, world), 11., MUTED)
                .w_full()
                .truncate(),
        )
        .child(typeface(
            format!("{} outgoing links", e.links.len()),
            11.,
            MUTED,
        ));
    if let Some(time) = e.observed_at {
        card = card.child(
            typeface(format!("Observed at {time}"), 11., MUTED)
                .w_full()
                .truncate(),
        );
    }
    card
}

fn entity_row(id: &str, e: &Entity, selected: bool) -> El {
    let name = display_name(id, e);
    let color = if e.color.is_empty() { ICE } else { &e.color };
    let pick = id.to_string();
    row()
        .key(format!("item:{id}"))
        .role("button")
        .label(name)
        .focusable(true)
        .w_full()
        .h(34.)
        .px(9.)
        .gap(9.)
        .center_y()
        .radius(6.)
        .fill(c(if selected { TILE } else { BASE }))
        .hover(c(ICE).alpha(0.08))
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut Room| s.select(Some(pick.clone())))
        .child(dot(color))
        .child(
            typeface(name, 12., if selected { GOLD } else { INK })
                .truncate()
                .grow(1.)
                .shrink(),
        )
        .child(typeface(
            if e.hidden { "hidden" } else { &e.kind },
            11.,
            MUTED,
        ))
}

pub(super) fn grouped(value: usize) -> String {
    let mut digits = value.to_string();
    let mut index = digits.len();
    while index > 3 {
        index -= 3;
        digits.insert(index, ',');
    }
    digits
}

fn density_summary(density: &Density) -> El {
    let (status, color) = match density.status.as_str() {
        "observed" => ("REAL · OBSERVED", "#6ce6ae"),
        "simulated" => ("SIMULATED", GOLD),
        other => (other, MUTED),
    };
    col()
        .w_full()
        .gap(6.)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.)
                .child(typeface("TOTAL NODES", 11., ICE))
                .child(spacer())
                .child(dot(color))
                .child(typeface(status, 11., color).truncate().shrink()),
        )
        .child(typeface(grouped(density.grid.total as usize), 29., INK))
        .child(typeface(
            format!("{} occupied cells", grouped(density.grid.occupied)),
            14.,
            ICE,
        ))
        .child(
            typeface(&density.source, 12., MUTED)
                .w_full()
                .truncate_middle(),
        )
}

fn cell_inspector(cell: Cell) -> El {
    let Cell {
        count,
        lat,
        lon,
        west,
        east,
        south,
        north,
    } = cell;
    let unit = if count == 1 { "node" } else { "nodes" };
    col()
        .key("cell")
        .w_full()
        .padding(14.)
        .gap(8.)
        .radius(10.)
        .fill(c(TILE))
        .child(
            row()
                .w_full()
                .center_y()
                .child(typeface("SELECTED CELL", 11., GOLD))
                .child(spacer())
                .child(button("clear", "Clear", false, |s| s.select(None))),
        )
        .child(typeface(
            format!("{} {unit}", grouped(count as usize)),
            19.,
            INK,
        ))
        .child(typeface(format!("Lat {lat:.4}°   Lon {lon:.4}°"), 12., ICE))
        .child(el().w_full().h(1.).fill(c(LINE)))
        .child(typeface(
            format!("S → N    {south:.4}° to {north:.4}°"),
            12.,
            MUTED,
        ))
        .child(typeface(
            format!("W → E    {west:.4}° to {east:.4}°"),
            12.,
            MUTED,
        ))
}

fn rail(s: &Room) -> El {
    let world = &s.world;
    let mut rail = col().w(276.).h_full().padding(16.).gap(14.);
    rail = match world.atlas_density() {
        Some(density) => rail.child(density_summary(density)),
        None => rail.child(typeface("INSPECTOR", 11., ICE)),
    };
    rail = if let Some((id, e)) = world
        .selected
        .as_ref()
        .and_then(|id| world.entities.get_key_value(id))
    {
        rail.child(inspector(id, e, world))
    } else if let Some(cell) = s.cell {
        rail.child(cell_inspector(cell))
    } else if world.atlas_density().is_some() {
        rail.child(
            typeface(
                "Click the globe to see coordinates, node count and cell bounds.",
                13.,
                MUTED,
            )
            .w_full()
            .wrap(),
        )
    } else {
        rail.child(
            typeface(
                "Pick a point or an entity to inspect its source and confidence.",
                13.,
                MUTED,
            )
            .w_full()
            .wrap(),
        )
    };
    let count = world.entities.len();
    if count == 0 && world.atlas_density().is_some() {
        return rail;
    }
    let last = count.saturating_sub(1) / PAGE;
    let page = s.page.min(last);
    let mut list = col()
        .key("entities")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for (id, e) in world.entities.iter().skip(page * PAGE).take(PAGE) {
        list = list.child(entity_row(id, e, world.selected.as_ref() == Some(id)));
    }
    rail = rail
        .child(el().w_full().h(1.).fill(c(LINE)))
        .child(typeface(
            format!("ENTITIES    /    {}", grouped(count)),
            11.,
            MUTED,
        ))
        .child(list);
    if last > 0 {
        rail = rail.child(
            row()
                .w_full()
                .center_y()
                .child(button("previous", "Prev", false, move |s| {
                    s.page = page.saturating_sub(1)
                }))
                .child(spacer())
                .child(typeface(format!("{} / {}", page + 1, last + 1), 12., MUTED))
                .child(spacer())
                .child(button("next", "Next", false, move |s| {
                    s.page = (page + 1).min(last)
                })),
        );
    }
    rail
}

fn overlaps(occupied: &[[f32; 3]], x: f32, y: f32, width: f32) -> bool {
    occupied
        .iter()
        .any(|&[left, top, right]| (y - top).abs() < 24. && x < right && x + width > left)
}

fn tag_position(label: &scene::Label, scale: f32, w: f32, h: f32) -> [f32; 3] {
    let width = (label.text.chars().count() as f32 * 7. + 18.).min(178.);
    let x = label.x / scale + 8.;
    let x = if x + width > w - 6. {
        (x - width - 28.).max(0.)
    } else {
        x
    };
    let y = (label.y / scale - 11.).clamp(0., (h - 56.).max(0.));
    [x, y, width]
}

fn annotations(mut stage: El, s: &Room, p: &Projection, [w, h]: [f32; 2], graph: bool) -> El {
    let selected = |label: &&scene::Label| s.world.selected.as_ref() == Some(&label.id);
    let labels = &p.scene.labels;
    let mut occupied: Vec<[f32; 3]> = Vec::new();
    let limit = ((w * h / 30000.) as usize).clamp(4, 48);
    let stride = (labels.len() / (limit * 3)).max(1);
    for label in labels
        .iter()
        .filter(selected)
        .chain(labels.iter().step_by(stride).filter(|l| !selected(l)))
        .take(512)
    {
        if occupied.len() >= limit {
            break;
        }
        let active = selected(&label);
        let [x, y, width] = tag_position(label, p.scale, w, h);
        if overlaps(&occupied, x, y, width) {
            continue;
        }
        occupied.push([x, y, x + width]);
        let id = label.id.clone();
        let accent = if active { GOLD } else { INK };
        stage = stage.child(
            row()
                .key(format!("tag:{graph}:{id}"))
                .pin(Some(x), Some(y), None, None)
                .w(width)
                .h(22.)
                .px(6.)
                .center_y()
                .radius(5.)
                .fill(c(BASE).alpha(0.84))
                .border(1., c(if active { GOLD } else { LINE }))
                .hover(c(ICE).alpha(0.14))
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Room| {
                    s.graph_active = graph;
                    s.select(Some(id.clone()));
                })
                .child(typeface(&label.text, 11., accent).w_full().truncate()),
        );
    }
    stage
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

fn stage(s: &Room, cx: &Cx<Room>, graph: bool) -> El {
    let key = if graph { "graph-stage" } else { "stage" };
    let bounds = cx.layout_size(key).unwrap_or([1., 1.]);
    let scale = cx.env().scale;
    let size = bounds.map(|v| (v * scale).round().max(1.) as u32);
    let p = if graph {
        let mut layout = s.graph.as_ref().unwrap().borrow_mut();
        layout.time = s.world.time;
        layout.speed = s.world.speed;
        layout.selected.clone_from(&s.world.selected);
        Projection::build(&layout, size, scale)
    } else {
        Projection::build(&s.world, size, scale)
    };
    let mut stage = canvas(key, graph);
    if s.labels {
        stage = annotations(stage, s, &p, bounds, graph);
    }
    let hint = hint(s, &p, graph);
    let empty = empty_scene(&p.scene);
    if graph {
        s.graph_projection.replace(Some(p));
    } else {
        s.projection.replace(Some(p));
    }
    if empty {
        stage = stage
            .center()
            .child(typeface("No visible entities", 16., MUTED));
    }
    stage.child(
        row()
            .pin(Some(14.), None, Some(14.), Some(14.))
            .center_y()
            .child(hint.truncate().shrink())
            .child(spacer())
            .child(button(
                if graph { "graph-labels" } else { "labels" },
                "Labels",
                s.labels,
                |s| s.labels = !s.labels,
            )),
    )
}

fn empty_scene(scene: &scene::Scene) -> bool {
    scene.vertices.is_empty() && scene.density.is_none() && scene.clouds.is_empty()
}

fn hint(s: &Room, p: &Projection, graph: bool) -> El {
    if s.view_error {
        typeface(
            "Projection unavailable · Check Meridian entities",
            12.,
            GOLD,
        )
    } else if p.scene.truncated {
        typeface("Partial scene · Rendering limit reached", 12., GOLD).key(if graph {
            "graph-render-limit"
        } else {
            "render-limit"
        })
    } else if s.graph.is_some() || p.sampled {
        let title = if graph || s.world.view == "graph" {
            "GRAPH"
        } else {
            "ATLAS"
        };
        let color = if graph == s.graph_active { ICE } else { MUTED };
        let count = grouped(p.scene.points.len());
        let detail = if p.sampled { "sampled" } else { "visible" };
        typeface(format!("{title}   /   {count} {detail}"), 11., color)
    } else {
        typeface(
            "Drag to orbit   /   Scroll to zoom   /   Space to play or pause",
            11.,
            MUTED,
        )
    }
}

fn workspace(s: &Room, cx: &Cx<Room>) -> El {
    let first = stage(s, cx, false);
    if s.graph.is_none() {
        return first.w_full();
    }
    row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(first.w(0.).h_full())
        .child(el().w(1.).h_full().fill(c(LINE)))
        .child(stage(s, cx, true).w(0.).h_full())
}

pub(super) fn view(s: &Room, cx: &mut Cx<Room>) -> El {
    col()
        .w_full()
        .h_full()
        .fill(c(BASE))
        .child(header(s, cx.titlebar_inset()))
        .child(el().w_full().h(1.).fill(c(LINE)))
        .child(
            row()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .h_full()
                        .child(workspace(s, cx))
                        .child(footer(s)),
                )
                .child(el().w(1.).h_full().fill(c(LINE)))
                .child(rail(s)),
        )
}
