//! Native playback of a live x/y/z program.
use anyhow::{Context, Error, Result, ensure};
use holorune::{
    canvas::{Canvas, viewport},
    materialize,
    scene::Scene,
};
use holorune_core::{Engine, Inputs, Outputs};
use rune::{App, AppSpec, Cx, El, Tx};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const LIMIT: u64 = 1024 * 1024;
const SIZE: [u32; 2] = [960, 720];

pub(crate) fn read_program(path: &Path) -> Result<String> {
    let metadata = path.metadata()?;
    ensure!(metadata.is_file(), "expected a regular program file");
    ensure!(metadata.len() <= LIMIT, "program exceeds 1 MiB");
    let mut source = String::new();
    File::open(path)?
        .take(LIMIT + 1)
        .read_to_string(&mut source)?;
    ensure!(source.len() as u64 <= LIMIT, "program exceeds 1 MiB");
    Ok(source)
}

pub(crate) struct Player {
    engine: Engine,
    pub(crate) inputs: Inputs,
    pub(crate) last: Outputs,
}

impl Player {
    pub(crate) fn new(source: &str, inputs: Inputs) -> Result<Self> {
        let mut player = Self {
            engine: Engine::default(),
            inputs,
            last: Outputs::new(),
        };
        player.reload(source, 0., SIZE)?;
        Ok(player)
    }

    fn reload(&mut self, source: &str, time: f64, [w, h]: [u32; 2]) -> Result<()> {
        let mut draft = self.engine.clone();
        draft.load_str(source).map_err(Error::msg)?;
        let outputs = draft.frame(time, &self.inputs).map_err(Error::msg)?;
        materialize::scene(&outputs, w, h)?;
        self.engine = draft;
        self.last = outputs;
        Ok(())
    }

    pub(crate) fn sample(&mut self, time: f64, [w, h]: [u32; 2]) -> Result<Scene> {
        // Even finite results can collapse to a point. Commit next only after projection.
        let mut draft = self.engine.clone();
        let outputs = draft.step(time, &self.inputs).map_err(Error::msg)?;
        let scene = materialize::scene(&outputs, w, h)?;
        self.engine = draft;
        self.last = outputs;
        Ok(scene)
    }
}

pub(crate) struct Watch {
    pub(crate) path: PathBuf,
    pub(crate) seen: String,
}

impl Watch {
    pub(crate) fn refresh(&mut self, player: &mut Player, time: f64, size: [u32; 2]) -> Result<()> {
        // Reopen by path for atomic saves. Compare bytes even for same-size, same-mtime edits.
        let source = read_program(&self.path)?;
        if source != self.seen {
            self.seen = source;
            player.reload(&self.seen, time, size)?;
        }
        Ok(())
    }
}

fn view(_: &f64, _: &mut Cx<f64>) -> El {
    viewport(1).label("Live curve").w_full().h_full()
}

fn poll(time: &mut f64, now: f64, tx: &mut Tx) -> bool {
    *time = now;
    tx.wake_after(Duration::ZERO);
    tx.instant();
    true
}

pub fn play(file: PathBuf, inputs: Inputs) -> Result<()> {
    let seen = read_program(&file).with_context(|| file.display().to_string())?;
    let mut player = Player::new(&seen, inputs).with_context(|| file.display().to_string())?;
    let mut watch = Watch { path: file, seen };
    let mut checked = Instant::now();
    let mut last_error = None;
    let canvas = Canvas::new(move |time: &f64, _, size| {
        let due = checked.elapsed() >= Duration::from_millis(250);
        let refresh = if due {
            checked = Instant::now();
            watch.refresh(&mut player, *time, size)
        } else {
            Ok(())
        };
        match refresh.and_then(|()| player.sample(*time, size)) {
            Ok(scene) => {
                if due {
                    last_error = None;
                }
                Some(scene)
            }
            Err(error) => {
                let message = error.to_string();
                if last_error.as_ref() != Some(&message) {
                    eprintln!("{}: {message}", watch.path.display());
                    last_error = Some(message);
                }
                materialize::scene(&player.last, size[0], size[1])
                    .inspect_err(|e| eprintln!("Cannot redraw last curve: {e}"))
                    .ok()
            }
        }
    });
    let spec = AppSpec {
        poll: Some(poll),
        ..AppSpec::new("HoloRune · Play", (960., 720.), || 0., view)
    };
    App::new(spec)
        .compositor(canvas)
        .try_run()
        .map_err(Error::msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r#"{"version":1,"size":4,"nodes":{
        "u":{"op":"u"},"t":{"op":"time"},
        "s":{"op":"state","name":"count","value":1},
        "n":{"op":"add","args":["s","t"]}},
        "outputs":{"x":"u","y":"s","z":"t"},"next":{"count":"n"}}"#;

    #[test]
    fn atomic_save_preserves_time_and_feedback() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("live.holo");
        std::fs::write(&path, SOURCE)?;
        let mut player = Player::new(SOURCE, Inputs::new())?;
        player.sample(2., SIZE)?;
        let replacement = dir.path().join("save");
        std::fs::write(&replacement, SOURCE.replace("value\":1", "value\":9"))?;
        std::fs::rename(replacement, &path)?;
        let mut watch = Watch {
            path,
            seen: SOURCE.into(),
        };
        watch.refresh(&mut player, 5., SIZE)?;
        assert_eq!(player.engine.revision(), 2);
        assert_eq!(player.last["z"], [5.]);
        assert_eq!(player.engine.state()["count"], 3.);
        player.sample(5., SIZE)?;
        assert_eq!(player.last["y"], [3.]);
        assert_eq!(player.engine.state()["count"], 8.);
        Ok(())
    }

    #[test]
    fn rejects_bad_edits_without_losing_the_live_program() -> Result<()> {
        let mut player = Player::new(SOURCE, Inputs::new())?;
        player.sample(2., SIZE)?;
        let last = player.last.clone();
        for bad in [
            "{".into(),
            SOURCE.replace("\"z\"", "\"other\""),
            SOURCE.replace("\"x\":\"u\"", "\"x\":\"s\""),
            SOURCE
                .replace("\"add\"", "\"div\"")
                .replace("count", "reset"),
        ] {
            assert!(player.reload(&bad, 0., SIZE).is_err());
            assert_eq!(player.engine.revision(), 1);
            assert_eq!(player.engine.state()["count"], 3.);
            assert_eq!(player.last, last);
        }
        player.sample(4., SIZE)?;
        assert_eq!(player.engine.state()["count"], 7.);
        Ok(())
    }

    #[test]
    fn numeric_failure_recovers_with_the_same_inputs_and_state() -> Result<()> {
        let source = SOURCE.replace(
            r#""n":{"op":"add","args":["s","t"]}"#,
            r#""speed":{"op":"input","name":"speed"},
               "n":{"op":"div","args":["speed","t"]}"#,
        );
        let initial = source.replace("\"div\"", "\"add\"");
        let mut player = Player::new(&initial, Inputs::from([("speed".into(), 6.)]))?;
        player.reload(&source, 2., SIZE)?;
        player.sample(2., SIZE)?;
        assert!(player.sample(0., SIZE).is_err());
        assert_eq!(player.last["z"], [2.]);
        assert_eq!(player.engine.state()["count"], 3.);
        player.sample(3., SIZE)?;
        assert_eq!(player.last["y"], [3.]);
        assert_eq!(player.engine.state()["count"], 2.);
        Ok(())
    }

    #[test]
    fn failed_projection_does_not_commit_next() -> Result<()> {
        let source = SOURCE
            .replace("\"add\"", "\"sub\"")
            .replace(
                "\"u\":{\"op\":\"u\"}",
                r#""u":{"op":"u"},"p":{"op":"mul","args":["u","s"]}"#,
            )
            .replace("\"x\":\"u\"", "\"x\":\"p\"");
        let mut player = Player::new(&source, Inputs::new())?;
        player.sample(1., SIZE)?;
        assert!(player.sample(2., SIZE).is_err());
        assert_eq!(player.engine.state()["count"], 0.);
        assert_eq!(player.last["y"], [1.]);
        Ok(())
    }

    #[test]
    fn bounds_program_reads() -> Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        file.as_file().set_len(LIMIT + 1)?;
        assert!(read_program(file.path()).is_err());
        Ok(())
    }
}
