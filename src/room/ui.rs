use super::{Room, clock};
use rune::{Color, Cursor, Cx, El, LineCap, Shape, TextStyle, col, el, row, spacer, text};

mod evidence;
mod stage;
#[cfg(test)]
pub(super) use evidence::{coordinates, display_name};

const BASE: &str = "#181a1d";
const PANEL: &str = "#222529";
const LINE: &str = "#383c40";
const INK: &str = "#f3f1eb";
const MUTED: &str = "#afb4b5";
const SAGE: &str = "#9bc9ac";
const SELECT: &str = "#ff9955";

fn c(hex: &str) -> Color {
    rune::color::hex(hex).unwrap_or(Color::WHITE)
}

fn typeface(value: impl Into<String>, size: f32, color: &str) -> El {
    text(value).font(TextStyle::new(size, 480.)).color(c(color))
}

fn heading(value: impl Into<String>, size: f32) -> El {
    text(value)
        .font(TextStyle::new(size, 630.))
        .color(c(INK))
        .role("heading")
}

fn dot(color: &str) -> El {
    el().size(6., 6.).radius(3.).fill(c(color))
}

fn rule() -> El {
    el().w_full().h(1.).fill(c(LINE))
}

fn divider() -> El {
    el().w(1.).h_full().fill(c(LINE))
}

fn glyph(path: &str, color: &str) -> El {
    rune::canvas(
        Shape::new()
            .view_box(18., 18.)
            .stroke_svg(path, 1.5, LineCap::Round, c(color)),
    )
    .size(17., 17.)
}

fn button(key: &str, title: &str) -> El {
    row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .center()
        .h(28.)
        .radius(5.)
        .hover(c(INK).alpha(0.08))
        .press(c(INK).alpha(0.15))
        .cursor(Cursor::Pointer)
}

fn control(key: &str, title: &str, action: impl Fn(&mut Room) + 'static) -> El {
    button(key, title).on_press(move |s: &mut Room| {
        s.transition = None;
        action(s);
    })
}

fn icon(
    key: &str,
    title: &str,
    path: &str,
    active: bool,
    action: impl Fn(&mut Room) + 'static,
) -> El {
    control(key, title, action)
        .w(30.)
        .help(title)
        .child(glyph(path, if active { SAGE } else { INK }))
}

fn segment(key: &str, title: &str, active: bool, action: impl Fn(&mut Room) + 'static) -> El {
    control(key, title, action)
        .px(12.)
        .a11y_selected(active)
        .fill(c(if active { LINE } else { BASE }))
        .child(typeface(title, 12., if active { INK } else { MUTED }))
}

fn modes(s: &Room) -> El {
    let current = if s.world.view.is_empty() {
        "atlas"
    } else {
        &s.world.view
    };
    let mut group = row().padding(3.).radius(7.).fill(c(BASE));
    for (view, title) in [("atlas", "Atlas"), ("graph", "Graph"), ("field", "Field")] {
        group = group.child(segment(
            view,
            title,
            s.graph.is_none() && current == view,
            move |s| s.switch_view(view),
        ));
    }
    group.child(
        segment("linked", "Linked", s.graph.is_some(), Room::toggle_linked)
            .help("Link atlas and graph (L)"),
    )
}

fn header(s: &Room, inset: f32) -> El {
    let (status, color) = if s.stale {
        ("Retrying", SELECT)
    } else {
        ("Synced", SAGE)
    };
    row()
        .w_full()
        .h(52.)
        .pl(inset + 16.)
        .pr(14.)
        .gap(12.)
        .center_y()
        .window_drag()
        .fill(c(PANEL))
        .child(
            heading(&s.name, 15.)
                .truncate_middle()
                .grow(1.)
                .shrink()
                .min_w(0.),
        )
        .child(modes(s))
        .child(
            row()
                .grow(1.)
                .w(0.)
                .min_w(190.)
                .center_y()
                .gap(7.)
                .child(spacer())
                .child(dot(color))
                .child(
                    typeface(format!("{status}  ·  r{}", s.world.revision), 11.5, MUTED)
                        .truncate()
                        .shrink(),
                )
                .child(divider().h(16.).ml(6.))
                .child(icon(
                    "inspector",
                    "Toggle inspector (I)",
                    "M2 3h14v12H2z M10.5 3v12",
                    s.inspector,
                    |s| s.inspector = !s.inspector,
                ))
                .child(icon(
                    "hide",
                    "Hide controls (H) · Esc to restore",
                    "M2 7V3h4 M12 3h4v4 M16 11v4h-4 M6 15H2v-4",
                    false,
                    |s| s.chrome = false,
                )),
        )
}

fn timeline(s: &Room, start: f64, end: f64) -> El {
    let progress = ((s.world.time - start) / (end - start)).clamp(0., 1.) as f32;
    let knob = el()
        .pin(None, Some(-4.), Some(-5.), None)
        .size(11., 11.)
        .radius(6.)
        .fill(c(INK));
    let track = row().w_full().h(3.).radius(2.).fill(c("#494e50")).child(
        el().w_frac(progress)
            .h_full()
            .radius(2.)
            .fill(c(SAGE))
            .child(knob),
    );
    row()
        .key("timeline")
        .w_full()
        .center_y()
        .gap(14.)
        .h(24.)
        .child(
            typeface(s.clock.bound(start, end), 11., MUTED)
                .truncate()
                .shrink(),
        )
        .child(
            row()
                .key("scrub")
                .role("slider")
                .focusable(true)
                .label(format!(
                    "Track time: {}. Use left and right arrows.",
                    s.clock.display(s.world.time)
                ))
                .cursor(Cursor::Pointer)
                .grow(1.)
                .min_w(100.)
                .h(24.)
                .center_y()
                .on_drag(Room::scrub)
                .child(track),
        )
        .child(
            typeface(s.clock.bound(end, start), 11., MUTED)
                .truncate()
                .shrink(),
        )
}

fn transport(s: &Room) -> El {
    let playing = s.world.speed != 0.;
    let (title, path) = if playing {
        ("Pause (Space)", "M6 4v10 M12 4v10")
    } else {
        ("Play (Space)", "M5 3l10 6-10 6z")
    };
    let rate = if playing { s.world.speed } else { s.resume };
    row()
        .key("transport")
        .w_full()
        .center_y()
        .gap(3.)
        .h(36.)
        .child(icon(
            "reverse",
            "Reverse playback",
            "M4 5v8 M14 4l-7 5 7 5z",
            rate < 0.,
            Room::reverse,
        ))
        .child(icon(
            "back",
            "Back one second",
            "M11 4L6 9l5 5",
            false,
            |s| s.world.time -= 1.,
        ))
        .child(icon("play", title, path, true, Room::toggle).fill(c(LINE)))
        .child(icon(
            "forward",
            "Forward one second",
            "M7 4l5 5-5 5",
            false,
            |s| s.world.time += 1.,
        ))
        .child(typeface(format!("{rate}×"), 12., MUTED).truncate().shrink())
        .child(divider().h(16.).ml(9.))
        .child(
            typeface(s.clock.display(s.world.time), 13., INK)
                .help(s.clock.help())
                .ml(10.)
                .grow(1.)
                .shrink()
                .truncate(),
        )
        .child(
            control("labels", "Toggle labels", |s| s.labels = !s.labels)
                .px(8.)
                .a11y_selected(s.labels)
                .child(typeface("Labels", 12., if s.labels { SAGE } else { MUTED })),
        )
        .child(divider().h(16.))
        .child(icon("zoom-out", "Zoom out", "M4 9h10", false, |s| {
            s.zoom(0.18)
        }))
        .child(icon("zoom-in", "Zoom in", "M4 9h10 M9 4v10", false, |s| {
            s.zoom(-0.18)
        }))
        .child(icon(
            "reset",
            "Reset camera (R)",
            "M14.5 9a5.5 5.5 0 1 1-1.61-3.89 M13 2v3.5H9.5",
            false,
            Room::reset_camera,
        ))
}

fn footer(s: &Room) -> El {
    let mut panel = col().w_full().px(16.).pt(5.).pb(6.).fill(c(PANEL));
    if let Some((start, end)) = s.samples {
        panel = panel.child(timeline(s, start, end));
    }
    panel.child(transport(s))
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

pub(super) fn view(s: &Room, cx: &mut Cx<Room>) -> El {
    s.reduced_motion.set(cx.is_reduced_motion());
    let root = col().w_full().h_full().fill(c(BASE));
    let stage = stage::workspace(s, cx);
    if !s.chrome {
        return root.child(stage);
    }
    let mut body = row().w_full().grow(1.).min_h(0.).child(
        col()
            .grow(1.)
            .min_w(0.)
            .h_full()
            .child(stage)
            .child(rule())
            .child(footer(s)),
    );
    if s.inspector {
        body = body.child(divider()).child(evidence::rail(s));
    }
    root.child(header(s, cx.titlebar_inset()))
        .child(rule())
        .child(body)
}
