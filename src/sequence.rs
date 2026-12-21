use anyhow::{Context, Result, ensure};
use holorune::{api, gpu, model::World, store::Store};
use serde_json::{Value, json};
use std::{fs, io::Write, path::PathBuf};

#[derive(clap::Args)]
pub struct Args {
    /// Must not exist. The manifest is written last.
    directory: PathBuf,
    /// Comma-separated times in seconds, in output order.
    #[arg(
        long,
        value_delimiter = ',',
        allow_negative_numbers = true,
        required = true
    )]
    times: Vec<f64>,
    #[arg(long, default_value_t = 1600)]
    width: u32,
    #[arg(long, default_value_t = 900)]
    height: u32,
    #[arg(long)]
    clean: bool,
}

impl Args {
    fn check(&self) -> Result<()> {
        api::check_size(self.width, self.height)?;
        ensure!(
            (1..=4096).contains(&self.times.len()) && self.times.iter().all(|t| t.abs() <= 1e13),
            "expected 1..4096 finite times within ±1e13 seconds"
        );
        ensure!(
            u64::from(self.width) * u64::from(self.height) * self.times.len() as u64
                <= 512 * 1024 * 1024,
            "sequence exceeds 512 megapixels"
        );
        Ok(())
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<()> {
        let mut file = fs::File::create_new(self.directory.join(name))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    }

    fn frames(&self, mut world: World, mut renderer: gpu::Headless) -> Result<Value> {
        let mut frames = vec![];
        for (i, t) in self.times.iter().enumerate() {
            world.time = *t;
            let (png, truncated) =
                api::render_frame(&mut renderer, &world, self.width, self.height, !self.clean)?;
            let file = format!("{i:04}.png");
            self.write(&file, &png)?;
            frames.push(json!({"time":t,"file":file,"truncated":truncated}));
        }
        let report = json!({"revision":world.revision,"width":self.width,"height":self.height,"frames":frames});
        self.write("manifest.json", &serde_json::to_vec_pretty(&report)?)?;
        Ok(report)
    }
}

pub fn render(store: &Store, name: &str, args: Args) -> Result<Value> {
    args.check()?;
    let world = store.load(name)?;
    ensure!(!args.directory.try_exists()?, "choose a new directory");
    let renderer = gpu::Headless::new()?;
    fs::create_dir(&args.directory)?;
    args.frames(world, renderer)
        .with_context(|| format!("incomplete sequence in {}", args.directory.display()))
}
