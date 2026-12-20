//! Run with `cargo run --example embed`. Click either view to orbit it.
use holorune::{
    canvas::{Canvas, viewport},
    model::{Entity, World},
    scene,
};
use rune::{App, AppSpec, Cx, El, row};

struct Dashboard {
    worlds: [World; 2],
}

fn init() -> Dashboard {
    let worlds = ["globe", "surface"].map(|kind| {
        let mut world = World::default();
        world.entities.insert(
            kind.into(),
            Entity {
                kind: kind.into(),
                ..Entity::default()
            },
        );
        world
    });
    Dashboard { worlds }
}

fn view(_: &Dashboard, _: &mut Cx<Dashboard>) -> El {
    let panel = |mark: u32, title: &'static str| {
        viewport(mark)
            .key(title)
            .label(title)
            .role("button")
            .focusable(true)
            .grow(1.)
            .h_full()
            .on_press(move |app: &mut Dashboard| app.worlds[mark as usize - 1].camera.yaw += 0.3)
    };
    row()
        .w_full()
        .h_full()
        .gap(8.)
        .child(panel(1, "Orbit globe"))
        .child(panel(2, "Orbit surface"))
}

fn main() -> anyhow::Result<()> {
    let canvas = Canvas::new(|app: &Dashboard, mark, [w, h]| {
        let index = mark.checked_sub(1)? as usize;
        Some(scene::build(app.worlds.get(index)?, w, h))
    });
    App::new(AppSpec::new("Two HoloRune views", (960., 480.), init, view))
        .compositor(canvas)
        .try_run()
        .map_err(anyhow::Error::msg)
}
