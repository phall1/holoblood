//! Run `cargo run --example materialize` to view the orbit computation in Rune.
use holorune::{
    canvas::{Canvas, viewport},
    materialize,
};
use holorune_core::Engine;
use rune::{App, AppSpec, Cx, El, Tx};
use std::{collections::BTreeMap, time::Duration};

fn view(_: &f64, _: &mut Cx<f64>) -> El {
    viewport(1).label("Orbit curve").w_full().h_full()
}

fn poll(time: &mut f64, now: f64, tx: &mut Tx) -> bool {
    *time = now;
    tx.wake_after(Duration::ZERO);
    tx.instant();
    true
}

fn main() -> anyhow::Result<()> {
    let mut engine = Engine::default();
    engine
        .load_str(include_str!("../demo/orbit.holo"))
        .map_err(anyhow::Error::msg)?;
    let inputs = BTreeMap::new();
    let canvas = Canvas::new(move |time: &f64, _, [w, h]| {
        let outputs = engine.frame(*time, &inputs).expect("evaluate orbit");
        Some(materialize::scene(&outputs, w, h).expect("draw orbit"))
    });
    let spec = AppSpec {
        poll: Some(poll),
        ..AppSpec::new("HoloRune · Orbit", (960., 720.), || 0., view)
    };
    App::new(spec)
        .compositor(canvas)
        .try_run()
        .map_err(anyhow::Error::msg)
}
