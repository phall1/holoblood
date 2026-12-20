//! Adapt named numeric outputs to the existing HDR painter or a mono WAV file.
use crate::scene::{Scene, Vertex};
use anyhow::{Context, Result, ensure};
use glam::{DVec3, Vec2, Vec3};
use std::collections::BTreeMap;

// Six triangles per segment: 98,298 triangles, below scene's 160,000 budget.
const MAX_POINTS: usize = 16_384;

fn channel<'a>(outputs: &'a BTreeMap<String, Vec<f64>>, key: &str) -> Result<&'a [f64]> {
    let values = outputs
        .get(key)
        .with_context(|| format!("missing output {key}"))?;
    ensure!(!values.is_empty(), "empty output {key}");
    Ok(values)
}

fn coordinates(outputs: &BTreeMap<String, Vec<f64>>) -> Result<(Vec<DVec3>, bool)> {
    let axes = [
        channel(outputs, "x")?,
        channel(outputs, "y")?,
        channel(outputs, "z")?,
    ];
    let count = axes.iter().map(|a| a.len()).max().unwrap();
    ensure!(count >= 2, "expected at least two curve points");
    for axis in axes {
        ensure!(
            axis.len() == 1 || axis.len() == count,
            "x, y, z must be scalars or have equal lengths"
        );
        ensure!(
            axis.iter().all(|v| v.is_finite()),
            "non-finite curve coordinate"
        );
    }
    let kept = count.min(MAX_POINTS);
    let points = (0..kept)
        .map(|i| {
            // Include both endpoints, using the same source index for every axis.
            let index = (i as u128 * (count - 1) as u128 / (kept - 1) as u128) as usize;
            DVec3::from_array(axes.map(|a| a[index % a.len()]))
        })
        .collect();
    Ok((points, kept < count))
}

fn bounds(points: &[DVec3]) -> (DVec3, DVec3) {
    let lo = points.iter().copied().fold(points[0], DVec3::min);
    let hi = points.iter().copied().fold(points[0], DVec3::max);
    let center = DVec3::new(
        lo.x.midpoint(hi.x),
        lo.y.midpoint(hi.y),
        lo.z.midpoint(hi.z),
    );
    (center, (hi - center).max(center - lo))
}

fn project(points: &mut [DVec3], half: Vec2) -> Result<()> {
    let (center, extent) = bounds(points);
    let radius = extent.max_element();
    ensure!(radius > 0., "curve needs distinct points");
    // A slightly elevated, off-axis camera keeps even a single varying axis visible.
    let eye = DVec3::new(0.36, 0.28, 1.).normalize();
    let right = DVec3::Y.cross(eye).normalize();
    let up = eye.cross(right);
    for point in points.iter_mut() {
        let p = (*point - center) / radius;
        let distance = 4. - p.dot(eye);
        *point = DVec3::new(p.dot(right) / distance, p.dot(up) / distance, distance);
    }
    // Fit after perspective division, preserving the pixel aspect ratio.
    let (center, extent) = bounds(points);
    let span = (extent.truncate() / half.as_dvec2()).max_element();
    ensure!(span > 0., "curve projects to a single point");
    for point in points {
        let p = *point - center;
        let xy = p.truncate() / span * 0.84;
        let depth = 0.5 + 0.45 * p.z / extent.z.max(0.25);
        *point = xy.extend(depth);
    }
    Ok(())
}

// Four samples across the ribbon: transparent edges and a bright central filament.
fn ribbon(p: Vec3, normal: Vec2, half: Vec2, opacity: f32) -> [Vertex; 4] {
    let near = 1. - p.z;
    let tint = Vec3::new(0.34, 0.12, 1.2).lerp(Vec3::new(0.12, 1.9, 2.4), near);
    let radius = ((half.min_element() * 0.0028).clamp(0.75, 3.) * (0.55 + near))
        .min(half.min_element() * 0.04);
    [(-4., 0.), (-1., 1.), (1., 1.), (4., 0.)].map(|(offset, alpha)| {
        let xy = (p.truncate() + normal * (radius * offset)) / half;
        Vertex {
            pos: xy.extend(p.z).to_array(),
            color: tint
                .extend(opacity * alpha * (0.55 + 0.45 * near))
                .to_array(),
        }
    })
}

fn scatter(mut points: Vec<DVec3>, radius: &[f64], half: Vec2, truncated: bool) -> Result<Scene> {
    ensure!(
        radius.len() == 1 && (0.1..=128.).contains(&radius[0]),
        "radius_px must be a scalar in 0.1..128"
    );
    points.sort_by(|a, b| b.z.total_cmp(&a.z));
    let mut vertices = Vec::with_capacity(points.len() * 12);
    let directions = [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y, Vec2::X];
    for point in points {
        let p = point.as_vec3();
        let xy = p.truncate() / half;
        let hue = Vec3::new(1.4, 0.38, 0.08).lerp(Vec3::new(0.04, 1.4, 1.2), p.z);
        let vertex = |pos: Vec2, a| Vertex {
            pos: pos.extend(p.z).to_array(),
            color: hue.extend(a).to_array(),
        };
        let offset = radius[0] as f32 * (1.35 - p.z * 0.65) / half;
        for pair in directions.windows(2) {
            vertices.extend([
                vertex(xy, 1.),
                vertex(xy + offset * pair[0], 0.),
                vertex(xy + offset * pair[1], 0.),
            ]);
        }
    }
    Ok(Scene {
        vertices,
        truncated,
        ..Scene::default()
    })
}

/// Draw ordered `x`, `y`, `z` samples. Single values broadcast along a curve.
/// Longer curves are sampled evenly at 16,384 points and set `Scene::truncated`.
pub fn scene(outputs: &BTreeMap<String, Vec<f64>>, width: u32, height: u32) -> Result<Scene> {
    ensure!(width > 0 && height > 0, "empty viewport");
    let half = Vec2::new(width as f32, height as f32) * 0.5;
    let (mut points, truncated) = coordinates(outputs)?;
    project(&mut points, half)?;
    if let Some(radius) = outputs.get("radius_px") {
        return scatter(points, radius, half, truncated);
    }
    points.dedup_by(|a, b| a.truncate() == b.truncate());
    // Limit overdraw brightness when thousands of loops share the same pixels.
    let length: f64 = points
        .windows(2)
        .map(|w| w[0].truncate().distance(w[1].truncate()))
        .sum();
    let opacity = (half.min_element() * 48. / length as f32).clamp(0.01, 1.);
    let last = points.len() - 1;
    let mut previous_normal = Vec2::ZERO;
    let strips: Vec<_> = points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let next = points[(i + 1).min(last)].truncate();
            let prev = points[i.saturating_sub(1)].truncate();
            let tangent = if next == prev {
                next - p.truncate()
            } else {
                next - prev
            };
            let mut normal = tangent.perp().normalize_or_zero().as_vec2();
            // Keep the ribbon edges connected when the path doubles back.
            if normal.dot(previous_normal) < 0. {
                normal = -normal;
            }
            previous_normal = normal;
            ribbon(p.as_vec3(), normal, half, opacity)
        })
        .collect();

    // Painter uses source-over blending without a depth buffer.
    let mut segments: Vec<_> = (0..last).collect();
    let depth = |i: usize| points[i].z + points[i + 1].z;
    segments.sort_by(|&a, &b| depth(b).total_cmp(&depth(a)));
    let mut vertices = Vec::with_capacity(last * 18);
    for i in segments {
        let (a, b) = (&strips[i], &strips[i + 1]);
        for j in 0..3 {
            vertices.extend([a[j], b[j], b[j + 1], a[j], b[j + 1], a[j + 1]]);
        }
    }
    Ok(Scene {
        vertices,
        truncated,
        ..Scene::default()
    })
}

/// Encode normalized `audio` samples in [-1, 1] as little-endian mono PCM16.
pub fn wav(outputs: &BTreeMap<String, Vec<f64>>, rate: u32) -> Result<Vec<u8>> {
    let audio = channel(outputs, "audio")?;
    ensure!(
        (1..=u32::MAX / 2).contains(&rate),
        "invalid WAV sample rate"
    );
    ensure!(
        audio.len() <= ((u32::MAX - 36) / 2) as usize,
        "audio exceeds RIFF size limit"
    );
    let size = audio.len() as u32 * 2;
    let mut bytes = Vec::with_capacity(44 + size as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + size).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes()); // PCM
    bytes.extend(1u16.to_le_bytes()); // mono
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * 2).to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(size.to_le_bytes());
    for &sample in audio {
        ensure!(
            (-1.0..=1.0).contains(&sample),
            "audio samples must be finite and in [-1, 1]"
        );
        // Rust's saturating float cast maps positive full scale to 32767.
        bytes.extend(((sample * 32768.).round() as i16).to_le_bytes());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(x: Vec<f64>) -> BTreeMap<String, Vec<f64>> {
        BTreeMap::from([
            ("x".into(), x),
            ("y".into(), vec![1.]),
            ("z".into(), vec![0.]),
        ])
    }

    #[test]
    fn fits_long_curves_with_depth_and_scalar_axes() {
        let data = curve((0..8192).map(|i| i as f64).collect());
        let mesh = scene(&data, 900, 400).unwrap();
        assert!(!mesh.truncated);
        assert_eq!(mesh.vertices.len(), 8191 * 18);
        let mut bounds = [1f32, -1., 1., -1.];
        for v in mesh.vertices {
            let [x, y, z] = v.pos;
            assert!(x.abs() <= 1. && y.abs() <= 1. && (0.0..=1.).contains(&z));
            bounds = [
                bounds[0].min(x),
                bounds[1].max(x),
                bounds[2].min(z),
                bounds[3].max(z),
            ];
        }
        assert!(bounds[0] < -0.8 && bounds[1] > 0.8);
        assert!(bounds[3] - bounds[2] > 0.5);
    }

    #[test]
    fn bloom_draws_separate_points() {
        let mut e = holorune_core::Engine::default();
        e.load_str(include_str!("../demo/bloom.holo")).unwrap();
        let mut data = e.frame(0., &BTreeMap::new()).unwrap();
        assert_eq!(scene(&data, 960, 720).unwrap().vertices.len(), 8192 * 12);
        data.insert("radius_px".into(), vec![0.]);
        assert!(scene(&data, 960, 720).is_err());
    }

    #[test]
    fn resonance_decimates_only_geometry() {
        let mut engine = holorune_core::Engine::default();
        engine
            .load_str(include_str!("../demo/resonance.holo"))
            .unwrap();
        let data = engine.frame(0., &BTreeMap::new()).unwrap();
        let mesh = scene(&data, 900, 400).unwrap();
        assert!(mesh.truncated);
        assert!(!mesh.vertices.is_empty());
        assert!(mesh.vertices.len() <= (MAX_POINTS - 1) * 18);
        assert_eq!(wav(&data, 48_000).unwrap().len(), 44 + 48_000 * 2);
    }

    #[test]
    fn decimation_covers_entire_input_and_checks_skipped_samples() {
        let mut data = curve((0..48_000).map(|i| i as f64).collect());
        let (points, truncated) = coordinates(&data).unwrap();
        assert!(truncated);
        assert_eq!(points.len(), MAX_POINTS);
        assert_eq!(points[0].x, 0.);
        assert_eq!(points[MAX_POINTS - 1].x, 47_999.);
        assert!(
            points
                .windows(2)
                .all(|p| (2.0..=3.0).contains(&(p[1].x - p[0].x)))
        );
        data.get_mut("x").unwrap()[1] = f64::NAN;
        assert!(coordinates(&data).is_err());
    }

    #[test]
    fn rejects_invalid_geometry() {
        for x in [
            vec![],
            vec![0.],
            vec![1., 1.],
            vec![0., f64::NAN],
            vec![0.; MAX_POINTS + 1],
        ] {
            assert!(scene(&curve(x), 100, 100).is_err());
        }
        let mut data = curve(vec![0., 1.]);
        assert!(scene(&data, 0, 100).is_err());
        data.insert("y".into(), vec![1., 2., 3.]);
        assert!(scene(&data, 100, 100).is_err());
        data.remove("y");
        assert!(scene(&data, 100, 100).is_err());
    }

    #[test]
    fn pcm_header_and_full_scale() {
        let data = BTreeMap::from([("audio".into(), vec![-1., 0., 1.])]);
        let bytes = wav(&data, 48000).unwrap();
        assert_eq!(&bytes[..12], b"RIFF\x2a\0\0\0WAVE");
        assert_eq!(&bytes[12..24], b"fmt \x10\0\0\0\x01\0\x01\0");
        assert_eq!(&bytes[24..28], &48000u32.to_le_bytes());
        assert_eq!(&bytes[28..32], &96000u32.to_le_bytes());
        assert_eq!(&bytes[32..44], b"\x02\0\x10\0data\x06\0\0\0");
        assert_eq!(&bytes[44..], &[0, 128, 0, 0, 255, 127]);
        assert!(wav(&data, 0).is_err());
        assert!(wav(&data, u32::MAX).is_err());
    }

    #[test]
    fn rejects_invalid_audio() {
        assert!(wav(&BTreeMap::new(), 44100).is_err());
        for samples in [
            vec![],
            vec![f64::INFINITY],
            vec![f64::NAN],
            vec![-1.1],
            vec![1.1],
        ] {
            assert!(wav(&BTreeMap::from([("audio".into(), samples)]), 44100).is_err());
        }
    }
}
