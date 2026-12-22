use super::*;

impl Frame {
    pub(super) fn path(&mut self, p: Vec3, rgb: Vec3, e: &Entity) {
        let points = rows(&e.data["points"]);
        let phase = ((self.time * 0.21).fract() as f32
            + p.x
            + points.first().and_then(|v| number(&v[0])).unwrap_or(0.))
        .rem_euclid(1.);
        let cursor = phase * points.len().saturating_sub(1) as f32;
        for (i, pair) in points.windows(2).enumerate() {
            let (Some(a), Some(b)) = (xyz(&pair[0], 0), xyz(&pair[1], 0)) else {
                continue;
            };
            let t = cursor - i as f32;
            self.atlas_line(p + a, p + b, rgb, 0.72, 1.45);
            if self.style.motion
                && (0.0..1.).contains(&t)
                && let Some(q) = self.atlas_project(p + a.lerp(b, t))
            {
                self.dot(q, 2., rgb.lerp(Vec3::ONE, 0.48), 1.);
            }
        }
    }

    pub(super) fn trail(&mut self, time: f64, p: Vec3, rgb: Vec3, e: &Entity) {
        let samples = rows(&e.data["samples"]);
        let span = e.data["trail"].as_f64().unwrap_or(8.);
        if span <= 0. || e.data["interpolation"] == "step" {
            return;
        }
        let Some(first) = samples.first().and_then(|s| s[0].as_f64()) else {
            return;
        };
        let start = (time - span).max(first);
        let Some(local) = track_at(e, start) else {
            return;
        };
        let origin = Vec3::from(e.position);
        let mut prev = origin + local;
        let i = samples.partition_point(|s| s[0].as_f64().is_some_and(|t| t <= start));
        for key in &samples[i..] {
            let Some(t) = key[0].as_f64() else {
                return;
            };
            if t >= time {
                break;
            }
            let Some(v) = xyz(key, 1) else {
                return;
            };
            let alpha = ((t - start) / span) as f32;
            self.atlas_line(prev, origin + v, rgb, alpha * 0.84, 2.);
            prev = origin + v;
        }
        if prev != p {
            self.atlas_line(prev, p, rgb, 0.92, 2.);
        }
    }

    pub(super) fn mesh(&mut self, p: Vec3, rgb: Vec3, e: &Entity) {
        let opacity = number(&e.data["opacity"]).unwrap_or(1.).clamp(0., 1.);
        let wire = e.data["wireframe"] == true;
        let start = self.triangles.len();
        let light = (self.up * 0.8 - self.right * 0.55 - self.forward).normalize();
        for face in rows(&e.data["points"]).as_chunks::<3>().0 {
            let (Some(a), Some(b), Some(c)) =
                (xyz(&face[0], 0), xyz(&face[1], 0), xyz(&face[2], 0))
            else {
                continue;
            };
            let normal = (b - a).cross(c - a).normalize_or_zero();
            let strength = 0.28 + 0.72 * normal.dot(light).abs();
            self.facet([p + a, p + b, p + c], rgb * strength, opacity);
            if !wire {
                continue;
            }
            for (u, v) in [(a, b), (b, c), (c, a)] {
                self.atlas_line(p + u, p + v, rgb, 0.44, 1.1);
            }
        }
        if opacity == 1. && start < self.triangles.len() {
            self.opaque_faces.push(start..self.triangles.len());
        }
    }

    fn facet(&mut self, points: [Vec3; 3], rgb: Vec3, alpha: f32) {
        if let [Some(a), Some(b), Some(c)] = points.map(|v| self.atlas_project(v))
            && !self.horizons.iter().any(|g| g.overlaps(points))
        {
            self.triangle([a, b, c], rgb, [alpha; 3]);
        }
    }

    fn grid(&mut self, p: Vec3, r: f32, rgb: Vec3) {
        for i in -20..=20 {
            let f = i as f32 / 20.;
            let major = i % 5 == 0;
            let alpha = if major { 0.58 } else { 0.22 };
            for (a, b) in [(Vec3::X, Vec3::Z), (Vec3::Z, Vec3::X)] {
                let c = p + a * r * f;
                self.atlas_line(
                    c - b * r,
                    c + b * r,
                    rgb,
                    alpha,
                    if major { 1.25 } else { 0.9 },
                );
            }
        }
    }

    pub(super) fn field(&mut self, p: Vec3, r: f32, rgb: Vec3, e: &Entity) {
        if e.kind == "grid" {
            return self.grid(p, r, rgb);
        }
        let values = rows(&e.data["values"]);
        let cols = values.first().map_or(0, |v| rows(v).len());
        let measured = values.len() > 1 && cols > 1;
        let amp = number(&e.data["amplitude"]).unwrap_or(1.);
        let (nx, nz) = if measured {
            ((cols - 1).min(96), (values.len() - 1).min(96))
        } else {
            (48, 48)
        };
        self.truncated |= measured && (cols > 97 || values.len() > 97);
        let phase = self.angle(1.6);
        self.draw_surface(nx, nz, rgb, |i, j| {
            let x = 2. * i as f32 / nx as f32 - 1.;
            let z = 2. * j as f32 / nz as f32 - 1.;
            let h = if measured {
                number(&values[j * (values.len() - 1) / nz][i * (cols - 1) / nx])
                    .expect("validated surface")
            } else {
                let d = x.hypot(z);
                0.22 * r * (d * 10. - phase).cos() * (-d * d * 1.8).exp()
            } * amp;
            (p + Vec3::new(x * r, h, z * r), (h / r).clamp(0., 1.))
        });
    }

    fn draw_surface(
        &mut self,
        nx: usize,
        nz: usize,
        rgb: Vec3,
        sample: impl Fn(usize, usize) -> (Vec3, f32),
    ) {
        let mut prev = vec![Vec3::ZERO; nx + 1];
        for j in 0..=nz {
            let mut left = Vec3::ZERO;
            let mut diagonal = Vec3::ZERO;
            for (i, above) in prev.iter_mut().enumerate() {
                let (q, peak) = sample(i, j);
                let ink = rgb.lerp(Vec3::new(1., 0.76, 0.27), peak.powi(2));
                if i > 0 {
                    self.atlas_line(left, q, ink, 0.42, 1.);
                }
                if j > 0 {
                    self.atlas_line(*above, q, ink, 0.25 + peak * 0.4, 1.);
                }
                if i > 0 && j > 0 {
                    let alpha = 0.21 + peak * 0.38;
                    self.facet([diagonal, left, q], ink, alpha);
                    self.facet([diagonal, q, *above], ink, alpha);
                }
                left = q;
                diagonal = *above;
                *above = q;
            }
        }
    }
}
