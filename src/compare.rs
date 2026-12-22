//! Package only explicit local comparison products. Report paths are never followed.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub struct Args {
    directory: PathBuf,
    #[arg(short, long)]
    out: PathBuf,
    #[arg(long, default_value = "Image comparison")]
    title: String,
    #[arg(long)]
    before: Option<String>,
    #[arg(long)]
    after: Option<String>,
    #[arg(long)]
    credit: Option<String>,
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = path
        .symlink_metadata()
        .with_context(|| format!("reading {}", path.display()))?;
    ensure!(
        meta.is_file() && meta.len() <= limit,
        "expected a bounded regular file: {}",
        path.display()
    );
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "comparison file grew");
    Ok(bytes)
}

fn validate(report: &Value) -> Result<(u32, u32)> {
    ensure!(
        report["schema_version"] == 1
            && report["status"] == "ok"
            && report["registration"]["accepted"] == true,
        "expected an accepted comparison v1"
    );
    let w: u32 = serde_json::from_value(report["width"].clone())?;
    let h: u32 = serde_json::from_value(report["height"].clone())?;
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 12_000_000,
        "invalid comparison dimensions"
    );
    validate_sources(report)?;
    let fit = &report["registration"];
    let matches = fit["matches"].as_u64().context("missing match count")?;
    let inliers = fit["inliers"].as_u64().context("missing inliers")?;
    ensure!((12..=matches).contains(&inliers), "invalid match counts");
    ensure!(
        fit["median_error_px"]
            .as_f64()
            .is_some_and(|v| (0.0..=1.5).contains(&v)),
        "invalid registration error"
    );
    Ok((w, h))
}

fn validate_sources(report: &Value) -> Result<()> {
    for key in ["before", "after"] {
        ensure!(
            report["sources"][key]["name"].is_string(),
            "missing input name"
        );
        let hash = report["sources"][key]["sha256"]
            .as_str()
            .context("missing input digest")?;
        ensure!(
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid input digest"
        );
    }
    Ok(())
}

fn check_ratio(value: &Value, n: usize, total: usize) -> Result<()> {
    let f = value.as_f64().context("missing fraction")?;
    ensure!(
        (f - n as f64 / total as f64).abs() < 1e-9,
        "fraction disagrees with classification"
    );
    Ok(())
}

fn check_mask(mask: &[u8], report: &Value) -> Result<()> {
    let mut counts = [0usize; 256];
    for &pixel in mask {
        counts[pixel as usize] += 1;
    }
    let overlap = mask.len() - counts[255];
    ensure!(
        overlap > 0 && overlap * 4 >= mask.len(),
        "too little overlap"
    );
    ensure!(
        counts[..3].iter().sum::<usize>() == overlap,
        "unknown change class"
    );
    let change = &report["change"];
    ensure!(change["overlap_pixels"] == overlap, "incorrect overlap");
    check_ratio(
        &report["registration"]["overlap_fraction"],
        overlap,
        mask.len(),
    )?;
    for (name, n) in [("strong", counts[2]), ("uncertain", counts[1])] {
        ensure!(
            change[format!("{name}_pixels")] == n,
            "incorrect {name} count"
        );
        check_ratio(&change[format!("{name}_fraction")], n, overlap)?;
    }
    Ok(())
}

fn image(directory: &Path, key: &str, expected: (u32, u32), report: &Value) -> Result<String> {
    let name = format!("{key}.png");
    let bytes = read(&directory.join(&name), 48 * 1024 * 1024)?;
    ensure!(
        report["products"][&name] == format!("{:x}", Sha256::digest(&bytes)),
        "digest mismatch for {name}"
    );
    let pixels = decode(&bytes, key, expected)?;
    if key == "classes" {
        check_mask(&pixels, report)?;
    }
    Ok(STANDARD.encode(bytes))
}

fn decode(bytes: &[u8], key: &str, expected: (u32, u32)) -> Result<Vec<u8>> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info()?;
    ensure!(
        reader.info().size() == expected && reader.info().animation_control.is_none(),
        "expected a static registered PNG at {expected:?}"
    );
    let size = reader.output_buffer_size().context("image too large")?;
    ensure!(size <= 48_000_000, "decoded image too large");
    let mut pixels = vec![0; size];
    let info = reader.next_frame(&mut pixels)?;
    let color = match key {
        "classes" | "residual" => png::ColorType::Grayscale,
        _ => png::ColorType::Rgb,
    };
    ensure!(
        info.color_type == color
            && info.bit_depth == png::BitDepth::Eight
            && reader.info().trns.is_none(),
        "unexpected format for {key}"
    );
    Ok(pixels)
}

pub fn run(args: Args) -> Result<Value> {
    let report: Value =
        holorune::parse_unique(&read(&args.directory.join("report.json"), 1024 * 1024)?)?;
    let size = validate(&report)?;
    let mut bundle = json!({"report":report,"title":args.title,"before":args.before,"after":args.after,"credit":args.credit,"images":{}});
    for key in ["before", "after", "change", "classes", "residual"] {
        bundle["images"][key] = Value::String(image(&args.directory, key, size, &report)?);
    }
    let page = include_str!("../compare/page.html")
        .replace("/*SCRIPT*/", include_str!("../compare/review.js"))
        .replace("<!--BUNDLE-->", &bundle.to_string().replace('<', "\\u003c"));
    let output = json!({"file":args.out,"bytes":page.len(),"width":size.0,"height":size.1,"change":report["change"]});
    super::artifact::write_exports(vec![(args.out, page.into_bytes())])?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_mismatched_products_and_statistics() -> Result<()> {
        let path = Path::new("vision/examples/aral/result");
        let mut report: Value =
            serde_json::from_slice(&read(&path.join("report.json"), 1024 * 1024)?)?;
        let dims = validate(&report)?;
        image(path, "classes", dims, &report)?;
        report["change"]["strong_pixels"] = json!(0);
        assert!(image(path, "classes", dims, &report).is_err());
        report["products"]["before.png"] = report["products"]["after.png"].clone();
        assert!(image(path, "before", dims, &report).is_err());
        report["registration"]["median_error_px"] = Value::Null;
        assert!(validate(&report).is_err());
        Ok(())
    }
}
