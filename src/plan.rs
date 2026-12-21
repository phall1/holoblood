use anyhow::{Result, ensure};
use holorune::{
    operations::{self, Plan},
    store::Store,
};
use serde_json::Value;
use std::{
    io::{self, BufRead, Read},
    path::PathBuf,
};

#[derive(clap::Args)]
pub struct Args {
    /// JSON plan or - for standard input.
    #[arg(default_value = "-")]
    file: String,
    /// Refresh from four local snapshots before the plan's steps.
    #[arg(long)]
    maritime: Option<PathBuf>,
    /// Read one atomic plan per line from stdin. Stops on the first error.
    #[arg(long, conflicts_with = "file")]
    stream: bool,
}

fn execute(store: &Store, name: &str, args: &Args, source: &[u8]) -> Result<Value> {
    let mut plan: Plan = holorune::parse_unique(source)?;
    if let Some(dir) = &args.maritime {
        plan.prepend_maritime(super::observatory::snapshots(dir)?);
    }
    operations::run(store, name, plan, 32 * 1024 * 1024)
}

pub fn run(store: &Store, name: &str, args: Args) -> Result<()> {
    if !args.stream {
        let source = super::input(&args.file)?;
        return super::emit(&execute(store, name, &args, source.as_bytes())?);
    }
    let mut input = io::stdin().lock();
    let mut line = Vec::new();
    const LIMIT: u64 = 32 * 1024 * 1024;
    loop {
        line.clear();
        let n = input
            .by_ref()
            .take(LIMIT + 1)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(());
        }
        ensure!((n as u64) <= LIMIT, "plan exceeds 32 MiB");
        super::emit(&execute(store, name, &args, &line)?)?;
    }
}
