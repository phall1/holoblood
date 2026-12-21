//! See perf/README.md for workload definitions and reproduction.
#[cfg(feature = "renderer")]
#[path = "../perf/native.rs"]
mod native;

#[cfg(feature = "renderer")]
fn main() -> anyhow::Result<()> {
    native::run()
}

#[cfg(not(feature = "renderer"))]
fn main() {
    eprintln!("profile_world requires --features renderer");
    std::process::exit(2);
}
