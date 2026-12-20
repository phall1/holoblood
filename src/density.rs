//! A counted geographic layer, separate from individually editable entities.
//! Only the finest level is persisted. Coarser cells sum all four children.
use crate::model::{Camera, World};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read, Write},
    sync::Arc,
};

mod generate;
pub(crate) mod gpu;
#[cfg(test)]
mod tests;
pub const WIDTH: usize = 2048;
pub const HEIGHT: usize = 1024;
const CELLS: usize = WIDTH * HEIGHT;
const SIZE: usize = CELLS * 4;
pub const GUIDE: &str = "Atlas density: holo demo --nodes 1000000000 generates synthetic nodes with stable zero-based IDs. holo density FILE --source NAME imports CSV lon,lat without a header or --binary little-endian f32 pairs. world.cell(lon,lat) returns the exact count in the finest cell. holo locate ID replays one synthetic point. Counts are aggregated separately from editable entities.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Density {
    pub grid: Arc<Grid>,
    pub source: String,
    pub status: String,
    seed: Option<u32>,
}

#[derive(Debug, PartialEq)]
pub struct Grid {
    pub levels: Vec<Vec<u32>>,
    pub occupied: usize,
    pub total: u32,
    encoded: String,
}

#[derive(Debug)]
pub struct Layer {
    pub grid: Arc<Grid>,
    pub camera: Camera,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Cell {
    pub lon: f64,
    pub lat: f64,
    pub count: u32,
    pub west: f64,
    pub east: f64,
    pub north: f64,
    pub south: f64,
}

fn index(lon: f64, lat: f64) -> usize {
    let x = ((lon + 180.) * (WIDTH as f64 / 360.)) as usize;
    let y = ((90. - lat) * (HEIGHT as f64 / 180.)) as usize;
    y.min(HEIGHT - 1) * WIDTH + x.min(WIDTH - 1)
}

fn check(lon: f64, lat: f64) -> Result<()> {
    ensure!(
        (-180.0..=180.).contains(&lon) && (-90.0..=90.).contains(&lat),
        "expected longitude [-180,180] and latitude [-90,90]"
    );
    Ok(())
}

fn reduce(level: &[u32], width: usize) -> Vec<u32> {
    let mut out = Vec::with_capacity(level.len() / 4);
    for rows in level.chunks_exact(width * 2) {
        for i in (0..width).step_by(2) {
            out.push(rows[i] + rows[i + 1] + rows[width + i] + rows[width + i + 1]);
        }
    }
    out
}

impl Grid {
    fn new(counts: Vec<u32>) -> Result<Self> {
        ensure!(counts.len() == CELLS, "wrong grid size");
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        #[cfg(target_endian = "little")]
        encoder.write_all(bytemuck::cast_slice(&counts))?;
        #[cfg(target_endian = "big")]
        for n in &counts {
            encoder.write_all(&n.to_le_bytes())?;
        }
        Self::pyramid(counts, STANDARD.encode(encoder.finish()?))
    }

    fn pyramid(counts: Vec<u32>, encoded: String) -> Result<Self> {
        let total = u32::try_from(counts.iter().map(|&v| u64::from(v)).sum::<u64>())
            .context("density exceeds u32")?;
        ensure!(total > 0, "empty density layer");
        let occupied = counts.iter().filter(|&&v| v != 0).count();
        let mut levels = vec![counts];
        let mut width = WIDTH;
        while width > 2 {
            levels.push(reduce(levels.last().unwrap(), width));
            width /= 2;
        }
        Ok(Self {
            levels,
            total,
            occupied,
            encoded,
        })
    }

    fn decode(encoded: &str) -> Result<Self> {
        ensure!(encoded.len() <= SIZE * 2, "oversized density payload");
        let bytes = STANDARD.decode(encoded)?;
        let mut decoder = ZlibDecoder::new(&bytes[..]);
        let mut raw = Vec::with_capacity(SIZE);
        decoder
            .by_ref()
            .take(SIZE as u64 + 1)
            .read_to_end(&mut raw)?;
        ensure!(
            raw.len() == SIZE && decoder.total_in() == bytes.len() as u64,
            "invalid density payload"
        );
        let counts = raw
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect();
        Self::pyramid(counts, encoded.into())
    }

    pub fn cell(&self, lon: f64, lat: f64) -> Cell {
        let i = index(lon, lat);
        let step = 360. / WIDTH as f64;
        let west = (i % WIDTH) as f64 * step - 180.;
        let north = 90. - (i / WIDTH) as f64 * step;
        Cell {
            lon,
            lat,
            count: self.levels[0][i],
            west,
            east: west + step,
            north,
            south: north - step,
        }
    }
}

impl Serialize for Grid {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.encoded)
    }
}
impl<'de> Deserialize<'de> for Grid {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::decode(&String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

impl Density {
    pub fn synthetic(nodes: u32, seed: u32) -> Result<Self> {
        ensure!(nodes > 0, "expected a positive node count");
        let grid = Grid::new(generate::generate(nodes, seed))?;
        ensure!(grid.total == nodes, "node count mismatch");
        Ok(Self {
            grid: Arc::new(grid),
            source: "HoloRune / synthetic global distribution v1".into(),
            status: "simulated".into(),
            seed: Some(seed),
        })
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.source.trim().is_empty() && self.source.len() <= 2048,
            "invalid density source"
        );
        ensure!(
            matches!(
                self.status.as_str(),
                "simulated" | "observed" | "predicted" | "inferred"
            ),
            "invalid density status"
        );
        ensure!(
            self.seed.is_none() || self.status == "simulated",
            "seed requires simulated data"
        );
        Ok(())
    }

    pub fn summary(&self) -> Value {
        json!({"nodes":self.grid.total,"occupied":self.grid.occupied,"width":WIDTH,"height":HEIGHT,"levels":self.grid.levels.len(),"source":self.source,"status":self.status,"seed":self.seed})
    }

    pub fn locate(&self, id: u32) -> Result<Value> {
        let seed = self.seed.context("imported layers retain counts only")?;
        ensure!(id < self.grid.total, "node ID outside layer");
        let [lon, lat] = generate::point(id, seed);
        Ok(json!({"id":id,"cell":self.grid.cell(lon,lat),"status":self.status}))
    }

    pub fn ingest(
        mut input: impl BufRead,
        binary: bool,
        source: String,
        status: String,
    ) -> Result<Self> {
        let mut counts = vec![0u32; CELLS];
        if binary {
            packed(&mut input, &mut counts)?;
        } else {
            csv(&mut input, &mut counts)?;
        }
        let density = Self {
            grid: Arc::new(Grid::new(counts)?),
            source,
            status,
            seed: None,
        };
        density.validate()?;
        Ok(density)
    }
}

fn add(counts: &mut [u32], lon: f64, lat: f64) -> Result<()> {
    check(lon, lat)?;
    let slot = &mut counts[index(lon, lat)];
    *slot = slot.checked_add(1).context("cell overflow")?;
    Ok(())
}
fn csv(input: &mut impl BufRead, counts: &mut [u32]) -> Result<()> {
    let mut row = String::new();
    for line in 1u64.. {
        row.clear();
        let n = input.by_ref().take(257).read_line(&mut row)?;
        if n == 0 {
            break;
        }
        ensure!(n <= 256, "line {line} too long");
        let (x, y) = row
            .trim()
            .split_once(',')
            .with_context(|| format!("expected lon,lat at line {line}"))?;
        add(counts, x.trim().parse()?, y.trim().parse()?)
            .with_context(|| format!("line {line}"))?;
    }
    Ok(())
}
fn packed(input: &mut impl BufRead, counts: &mut [u32]) -> Result<()> {
    let mut record = [0; 8];
    while !input.fill_buf()?.is_empty() {
        input
            .read_exact(&mut record)
            .context("incomplete f32 longitude/latitude pair")?;
        let [lon, lat] =
            bytemuck::cast::<_, [[u8; 4]; 2]>(record).map(|b| f64::from(f32::from_le_bytes(b)));
        add(counts, lon, lat)?;
    }
    Ok(())
}

pub fn cell(world: &World, lon: f64, lat: f64) -> Result<Value> {
    check(lon, lat)?;
    let layer = world.density.as_ref().context("no density layer")?;
    Ok(json!(layer.grid.cell(lon, lat)))
}

impl Layer {
    pub fn pick(&self, x: f32, y: f32) -> Option<Cell> {
        let (s, c) = f64::from(self.camera.yaw).sin_cos();
        let (p, q) = f64::from(self.camera.pitch).sin_cos();
        let forward = -DVec3::new(s * q, p, c * q);
        let right = DVec3::new(c, 0., -s);
        let up = right.cross(forward);
        let eye = DVec3::from_array(self.camera.target.map(f64::from))
            - forward * f64::from(self.camera.distance);
        let hw = self.width as f64 * 0.5;
        let hh = self.height as f64 * 0.5;
        let ray =
            (forward * hw.min(hh) * 2.45 + right * (f64::from(x) - hw) + up * (hh - f64::from(y)))
                .normalize();
        let along = -eye.dot(ray);
        let t = along - (along * along + 1. - eye.length_squared()).sqrt();
        if !t.is_finite() || t <= 0. {
            return None;
        }
        let v = eye + ray * t;
        Some(self.grid.cell(
            v.x.atan2(v.z).to_degrees(),
            v.y.clamp(-1., 1.).asin().to_degrees(),
        ))
    }
}
