use super::*;
use std::sync::OnceLock;

fn sphere(lon: f32, lat: f32) -> Vec3 {
    let (x, z) = lon.sin_cos();
    let (y, r) = lat.sin_cos();
    Vec3::new(x * r, y, z * r)
}

// Public domain Natural Earth 1:110m land, scan converted at 1° intervals.
// https://raw.githubusercontent.com/nvkelso/natural-earth-vector/v5.1.2/geojson/ne_110m_land.geojson
// Rows: latitude, then inclusive start / exclusive end longitude pairs.
fn land() -> &'static [Vec3] {
    static LAND: OnceLock<Vec<Vec3>> = OnceLock::new();
    LAND.get_or_init(|| {
        let mut points = Vec::new();
        for line in include_str!("land.txt").lines() {
            let mut fields = line.split_whitespace().map(|s| s.parse::<i32>().unwrap());
            let lat = (fields.next().unwrap() as f32).to_radians();
            let step = lat.cos().max(0.05).recip();
            while let (Some(start), Some(end)) = (fields.next(), fields.next()) {
                let mut lon = start as f32;
                while lon < end as f32 {
                    points.push(sphere(lon.to_radians(), lat));
                    lon += step;
                }
            }
        }
        points
    })
}

impl Frame {
    pub(super) fn globe(&mut self, p: Vec3, r: f32, rgb: Vec3, e: &Entity) {
        let eye = (self.eye - p) / r;
        let axis = eye.normalize_or_zero();
        let tangent = axis.cross(self.up).normalize_or_zero();
        let bitangent = tangent.cross(axis);
        // Tangency circle for a perspective eye; also works off axis.
        let offset = eye.length().max(1.).recip();
        let center = p + axis * r * offset;
        let limb = r * (1. - offset * offset).sqrt();
        let edge = |a: f32| center + limb * (a.cos() * tangent + a.sin() * bitangent);
        for i in 0..192 {
            let a = edge(TAU * i as f32 / 192.);
            let b = edge(TAU * (i + 1) as f32 / 192.);
            self.line(a, b, rgb, 0.13, 7.);
            self.line(a, b, rgb, 0.95, 1.6);
            if let (Some(c), Some(x), Some(y)) =
                (self.project(center), self.project(a), self.project(b))
            {
                self.triangle([c, x, y], rgb, [0.015, 0.13, 0.13]);
            }
        }
        if e.data["graticule"]
            .as_bool()
            .unwrap_or(self.style.graticule)
        {
            self.graticule(p, r, rgb);
        }
        if e.data["land"] == false {
            return;
        }
        let scan = self.angle(0.48);
        let sweep = Vec3::new(scan.sin(), 0., scan.cos());
        for &n in land() {
            let facing = eye.dot(n) - 1.;
            if facing <= 0. {
                continue;
            }
            let at = p + n * r;
            if let Some(q) = self.atlas_project(at) {
                let pitch = self.focal * r * PI / 180. / (at - self.eye).dot(self.forward);
                let strength = (facing * offset * 2.4).min(1.);
                let band = if self.style.motion {
                    (1. - (n.dot(sweep) - 0.82).abs() * 16.).max(0.)
                } else {
                    0.
                };
                self.dot(
                    q,
                    (pitch * 0.34).clamp(0.65, 4.),
                    rgb,
                    (0.62 + band * 0.37) * strength,
                );
            }
        }
    }

    pub(super) fn graticule(&mut self, p: Vec3, r: f32, rgb: Vec3) {
        let mut curve = |a: Vec3, b: Vec3, major: bool| {
            self.atlas_line(
                p + a * r,
                p + b * r,
                rgb,
                0.21,
                if major { 1.45 } else { 0.85 },
            );
        };
        let step = PI / 48.;
        for i in 0..24 {
            let lon = i as f32 * PI / 12.;
            for j in -24..24 {
                let lat = j as f32 * step;
                curve(sphere(lon, lat), sphere(lon, lat + step), i % 6 == 0);
            }
        }
        for i in -5..=5 {
            let lat = i as f32 * PI / 12.;
            for j in 0..96 {
                let lon = j as f32 * step;
                curve(sphere(lon, lat), sphere(lon + step, lat), i == 0);
            }
        }
    }

    pub(super) fn ring(&mut self, p: Vec3, r: f32, rgb: Vec3, e: &Entity) {
        let (s, c) = number(&e.data["tilt"]).unwrap_or(0.).sin_cos();
        let phase = self.angle(number(&e.data["speed"]).unwrap_or(0.) as f64);
        let moving = e.data.get("speed").is_some() || self.style.motion;
        let orbit = |a: f32| Vec3::new(a.cos(), a.sin() * s, a.sin() * c) * r;
        let step = TAU / 192.;
        for i in 0..192 {
            let a = step * i as f32;
            let v = orbit(a);
            let tail = if moving {
                (1. - (phase - a).rem_euclid(TAU)).max(0.)
            } else {
                0.
            };
            self.atlas_line(
                p + v,
                p + orbit(a + step),
                rgb,
                0.55 + tail * 0.45,
                1.1 + tail * 1.8,
            );
            if i % 2 == 0 {
                let scale = if i % 12 == 0 { 1.045 } else { 1.015 };
                self.atlas_line(p + v * 1.006, p + v * scale, rgb, 0.78, 1.);
            }
        }
        if moving && let Some(q) = self.atlas_project(p + orbit(phase)) {
            self.symbol(q, 2.5, rgb, None);
        }
    }

    pub(super) fn particles(&mut self, p: Vec3, r: f32, rgb: Vec3, e: &Entity) {
        let count = e.data["count"].as_f64().unwrap_or(850.) as u64;
        self.truncated |= count > 4096;
        let speed = number(&e.data["speed"]).unwrap_or(0.085);
        let mut seed = 0x6ab09f31u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as f32 / u32::MAX as f32
        };
        for _ in 0..count.clamp(1, 4096) {
            let a = random() * TAU;
            let n = sphere(
                a + self.angle((speed * (0.6 + random())) as f64),
                (2. * random() - 1.).asin(),
            );
            let at = p + n * r * (0.72 + random() * 0.28);
            let size = 0.65 + random().powi(4) * 1.7;
            if let Some(q) = self.atlas_project(at) {
                self.dot(q, size, rgb, 0.36 + 0.23 * (self.angle(1.7) + a * 9.).sin());
            }
        }
    }
}
