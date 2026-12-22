use super::*;
use crate::{
    density::{Cell, Density},
    model::{Entity, World},
    room::{
        filter::{Page, kind},
        views,
    },
    scene,
};
use rune::{Key, ScrollSpec, text_input};

pub(in crate::room) fn display_name<'a>(id: &'a str, e: &'a Entity) -> &'a str {
    if !e.label.is_empty() {
        return &e.label;
    }
    e.data["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(id)
}

fn lat_lon(lat: f64, lon: f64) -> String {
    let ns = if lat < 0. { 'S' } else { 'N' };
    let ew = if lon < 0. { 'W' } else { 'E' };
    format!("{:.4}° {ns}    {:.4}° {ew}", lat.abs(), lon.abs())
}

pub(in crate::room) fn coordinates(e: &Entity, world: &World) -> String {
    match scene::observed_position(world, e) {
        Some([x, y, z]) if views::geographic(e) => lat_lon(
            y.atan2(x.hypot(z)).to_degrees().into(),
            x.atan2(z).to_degrees().into(),
        ),
        Some([x, y, z]) => format!("XYZ   {x:.2}   {y:.2}   {z:.2}"),
        None if e.data["graph_only"] == true => "Graph only · No physical position".into(),
        None => "No position at this time".into(),
    }
}

fn status(value: &str) -> El {
    let (name, color) = match value {
        "observed" => ("Observed", SAGE),
        "simulated" => ("Simulated", INK),
        "predicted" => ("Predicted", INK),
        "inferred" => ("Inferred", INK),
        _ => ("Unclassified", MUTED),
    };
    row()
        .center_y()
        .gap(6.)
        .child(dot(color))
        .child(typeface(name, 12., color))
}

fn fact(title: &str, value: impl Into<String>) -> El {
    let value = value.into();
    row()
        .w_full()
        .gap(8.)
        .center_y()
        .child(typeface(title, 12., MUTED).w(66.))
        .child(
            typeface(&value, 12., INK)
                .truncate_middle()
                .shrink()
                .grow(1.)
                .help(value)
                .selectable(true),
        )
}

fn actions(focus: bool) -> El {
    let mut tools = row()
        .center_y()
        .w_full()
        .gap(2.)
        .child(typeface("Selection", 12., SELECT))
        .child(spacer());
    if focus {
        let title = "Center selection (F)";
        tools = tools.child(
            button("focus", title)
                .w(30.)
                .help(title)
                .child(glyph(
                    "M3 9a6 6 0 1 0 12 0a6 6 0 1 0-12 0 M9 1v4 M9 13v4 M1 9h4 M13 9h4",
                    INK,
                ))
                .on_press(Room::focus_selection),
        );
    }
    tools.child(icon(
        "clear",
        "Clear selection (Esc)",
        "M5 5l8 8 M13 5l-8 8",
        false,
        |s| s.select(None),
    ))
}

fn source(e: &Entity) -> El {
    let mut facts = col().w_full().gap(7.);
    if let Some(title) = e.data["provenance"]["title"].as_str() {
        facts = facts.child(fact("Dataset", title));
    }
    facts = facts.child(fact(
        "Source",
        if e.source.is_empty() {
            "Unspecified"
        } else {
            &e.source
        },
    ));
    if let Some(t) = e.observed_at {
        let title = if e.kind == "track" {
            "Latest fix"
        } else {
            "Observed"
        };
        let basis = clock::Basis::record(e, t);
        facts = facts.child(fact(title, basis.display(t)).help(basis.help()));
    }
    if let Some(latency) = e.data["latency_ms"].as_f64() {
        facts = facts.child(fact("Latency", format!("{latency} ms")));
    }
    if let Some(mag) = e.data["properties"]["mag"].as_f64() {
        facts = facts.child(fact("Magnitude", mag.to_string()));
    }
    if let Some(mmsi) = e.data["mmsi"].as_str() {
        facts = facts.child(fact("MMSI", mmsi));
    }
    if !e.links.is_empty() {
        facts = facts.child(fact("Outgoing", grouped(e.links.len())));
    }
    facts
}

fn inspector(s: &Room, id: &str, e: &Entity) -> El {
    let title = display_name(id, e);
    let focus = !e.hidden
        && (crate::room::overview::anchor(&s.world, e).is_some()
            || s.graph.is_some() && e.data["graph_only"] == true);
    let mut card = col().w_full().gap(7.).child(actions(focus)).child(
        heading(title, 19.)
            .w_full()
            .truncate_middle()
            .help(title)
            .selectable(true),
    );
    if title != id {
        card = card.child(
            typeface(id, 11.5, MUTED)
                .w_full()
                .truncate_middle()
                .help(id)
                .selectable(true),
        );
    }
    let mut line = row().w_full().center_y().gap(8.).child(status(&e.status));
    if let Some(v) = e.confidence {
        line = line.child(typeface(
            format!("{:.0}% confidence", v * 100.),
            11.5,
            MUTED,
        ));
    }
    card = card.child(
        line.child(spacer())
            .child(typeface(kind(e), 11.5, MUTED).truncate().shrink()),
    );
    if matches!(e.kind.as_str(), "node" | "track" | "panel") {
        card = card.child(
            typeface(coordinates(e, &s.world), 13., INK)
                .w_full()
                .truncate()
                .selectable(true),
        );
    }
    card.child(source(e))
}

fn density_summary(density: &Density) -> El {
    col()
        .w_full()
        .gap(7.)
        .child(
            row()
                .w_full()
                .center_y()
                .child(typeface("Node density", 12., MUTED))
                .child(spacer())
                .child(status(&density.status)),
        )
        .child(heading(grouped(density.grid.total as usize), 27.))
        .child(typeface(
            format!("{} occupied cells", grouped(density.grid.occupied)),
            13.,
            INK,
        ))
        .child(fact("Source", &density.source))
}

fn cell_inspector(cell: Cell) -> El {
    let unit = if cell.count == 1 { "node" } else { "nodes" };
    col()
        .key("cell")
        .w_full()
        .gap(8.)
        .child(actions(true))
        .child(heading(
            format!("{} {unit}", grouped(cell.count as usize)),
            19.,
        ))
        .child(typeface(lat_lon(cell.lat, cell.lon), 13., INK).selectable(true))
        .child(fact(
            "Latitude",
            format!("{:.4}° to {:.4}°", cell.south, cell.north),
        ))
        .child(fact(
            "Longitude",
            format!("{:.4}° to {:.4}°", cell.west, cell.east),
        ))
}

fn relation(s: &Room, id: &str) -> Option<(String, String)> {
    let selected = s.world.selected.as_ref().filter(|_| s.related)?;
    let graph = s.graph.as_ref().map(|layout| layout.borrow());
    let links = &graph.as_deref().unwrap_or(&s.world).entities;
    let start = links.get(selected)?;
    let (from, to, arrow) = if start.links.iter().any(|target| target == id) {
        (start, id, "→")
    } else {
        (links.get(id)?, selected.as_str(), "←")
    };
    let edge = from.data["edges"]
        .as_array()?
        .iter()
        .find(|edge| edge["to"] == to)?;
    let name = edge["relation"].as_str()?;
    let source = edge["source"].as_str().unwrap_or_default();
    let reference = edge["reference"].as_str().unwrap_or_default();
    Some((
        format!("{arrow} {name}"),
        format!("{name} · {source} · {reference}"),
    ))
}

fn entity_row(s: &Room, id: &str, e: &Entity) -> El {
    let selected = s.world.selected.as_deref() == Some(id);
    let name = display_name(id, e);
    let pick = id.to_string();
    let (caption, help) = relation(s, id).unwrap_or_else(|| {
        let kind = if e.hidden { "hidden" } else { kind(e) };
        (kind.to_owned(), format!("{name}  ·  {id}"))
    });
    let color = if selected {
        SELECT
    } else if e.status == "observed" {
        SAGE
    } else {
        MUTED
    };
    control(
        &format!("item:{id}"),
        &format!("{name}, {caption}, {help}"),
        move |s| s.select(Some(pick.clone())),
    )
    .a11y_selected(selected)
    .w_full()
    .h(33.)
    .px(8.)
    .gap(9.)
    .help(help)
    .fill(if selected {
        c(SELECT).alpha(0.10)
    } else {
        c(PANEL)
    })
    .child(dot(color))
    .child(
        typeface(name, 12.5, if selected { SELECT } else { INK })
            .truncate()
            .grow(1.)
            .shrink(),
    )
    .child(typeface(caption, 11.5, MUTED).truncate().shrink())
}

fn search(s: &Room) -> El {
    let mut field = row().w_full().gap(6.).center_y().child(
        text_input(&s.search, TextStyle::new(12.5, 450.))
            .key("search")
            .label("Search records by name, ID, type, status or source")
            .placeholder("Search records   /", c(MUTED))
            .color(c(INK))
            .grow(1.)
            .shrink()
            .h(33.)
            .px(10.)
            .radius(6.)
            .fill(c(BASE))
            .border(1., c(LINE))
            .focus_border(c(SAGE))
            .on_edit(|s: &mut Room| {
                s.page = 0;
                &mut s.search
            })
            .on_key(|s: &mut Room, ev, tx| {
                s.transition = None;
                if ev.key != Key::Escape {
                    return false;
                }
                s.search.replace_text("");
                tx.blur();
                true
            })
            .on_submit(|s: &mut Room, tx| {
                let first = s.results().rows.first().map(|(id, _)| (*id).clone());
                if first.is_some() {
                    // Skip the instant far-side reveal: focus travels there itself.
                    s.set_selection(first);
                    s.focus_selection(tx);
                    tx.blur();
                }
            }),
    );
    if !s.search.text.is_empty() {
        field = field.child(icon(
            "clear-search",
            "Clear search",
            "M5 5l8 8 M13 5l-8 8",
            false,
            |s| {
                s.search.replace_text("");
                s.page = 0;
            },
        ));
    }
    field
}

fn breakdown(s: &Room) -> El {
    let mut list = col().w_full().gap(3.).child(heading("Record types", 14.));
    let max = s.kinds[0].1 as f32;
    for (kind, count) in &s.kinds {
        let query = format!("type:{kind}");
        let active = s.search.text == query;
        let count_text = grouped(*count);
        list = list.child(
            control(
                &format!("type:{kind}"),
                &format!("Filter {kind}, {count_text}"),
                move |s| {
                    s.search.replace_text(if active { "" } else { &query });
                    s.page = 0;
                },
            )
            .a11y_selected(active)
            .w_full()
            .gap(12.)
            .child(
                typeface(kind, 12., if active { SAGE } else { INK })
                    .w(74.)
                    .truncate(),
            )
            .child(
                row().grow(1.).h(4.).radius(2.).fill(c(LINE)).child(
                    el().w_frac(*count as f32 / max)
                        .min_w(2.)
                        .h_full()
                        .radius(2.)
                        .fill(c(SAGE)),
                ),
            )
            .child(
                row()
                    .w(58.)
                    .child(spacer())
                    .child(typeface(count_text, 12., MUTED)),
            ),
        );
    }
    list
}

fn records(s: &Room) -> El {
    let Page {
        count,
        index,
        last,
        rows,
    } = s.results();
    let mut title = row()
        .w_full()
        .h(28.)
        .center_y()
        .gap(8.)
        .child(heading("Records", 14.))
        .child(typeface(grouped(count), 12., MUTED))
        .child(spacer());
    if s.world.selected.is_some() {
        title = title.child(
            segment("related", "Connected", s.related, |s| {
                s.related = !s.related;
                s.page = 0;
            })
            .help("Filter to incoming and outgoing links"),
        );
    }
    let mut list = col()
        .key(format!("entities:{index}"))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for (id, e) in rows {
        list = list.child(entity_row(s, id, e));
    }
    if count == 0 {
        list = list.child(typeface("No matching records", 12., MUTED).pt(8.));
    }
    let mut records = col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .gap(9.)
        .child(title)
        .child(search(s))
        .child(list);
    if last > 0 {
        records = records.child(
            row()
                .w_full()
                .center_y()
                .child(icon(
                    "previous",
                    "Previous page",
                    "M11 4L6 9l5 5",
                    false,
                    move |s| s.page = index.saturating_sub(1),
                ))
                .child(spacer())
                .child(typeface(
                    format!("{} / {}", index + 1, last + 1),
                    12.,
                    MUTED,
                ))
                .child(spacer())
                .child(icon("next", "Next page", "M7 4l5 5-5 5", false, move |s| {
                    s.page = (index + 1).min(last)
                })),
        );
    }
    records
}

fn context(s: &Room, mut rail: El) -> El {
    let world = &s.world;
    if let Some((id, e)) = world
        .selected
        .as_ref()
        .and_then(|id| world.entities.get_key_value(id))
    {
        return rail.child(inspector(s, id, e)).child(rule());
    }
    if let Some(cell) = s.cell {
        rail = rail.child(cell_inspector(cell)).child(rule());
    }
    if let Some(density) = world.atlas_density() {
        rail = rail.child(density_summary(density)).child(rule());
        if s.cell.is_none() {
            rail = rail.child(typeface("Select a cell to inspect its bounds.", 12., MUTED));
        }
    } else if s.kinds.len() > 1 {
        rail = rail.child(breakdown(s)).child(rule());
    }
    rail
}

pub(super) fn rail(s: &Room) -> El {
    let rail = context(
        s,
        col().w(302.).h_full().padding(16.).gap(14.).fill(c(PANEL)),
    );
    if s.world.entities.is_empty() && s.world.atlas_density().is_some() {
        return rail;
    }
    rail.child(records(s))
}
