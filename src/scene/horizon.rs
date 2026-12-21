use super::*;
use glam::DVec3;

const EARTH_KM: f32 = 6_371.009;
const SURFACE_EPS: f64 = 4. * f32::EPSILON as f64;

#[derive(Clone, Copy)]
pub(super) struct Globe {
    center: Vec3,
    radius: f32,
    // Camera in globe-local units.
    eye: DVec3,
}

impl Globe {
    fn local(self, p: Vec3) -> DVec3 {
        (p.as_dvec3() - self.center.as_dvec3()) / f64::from(self.radius)
    }

    fn surface(self, p: DVec3) -> bool {
        (p.length_squared() - 1.).abs() <= SURFACE_EPS
    }

    fn blocks(self, p: DVec3) -> bool {
        // Surface normals give a sharper horizon than testing whether a
        // rounded f32 surface point is just inside its own sphere.
        if self.surface(p) {
            return self.eye.dot(p) < 1. - SURFACE_EPS;
        }
        let ray = p - self.eye;
        let t = (-self.eye.dot(ray) / ray.length_squared()).clamp(0., 1.);
        (self.eye + ray * t).length_squared() < 1. - SURFACE_EPS
    }

    // The triangle's corners have passed the point test. A large face can
    // still straddle the shadow, or enclose its entire projected silhouette.
    // Keep clipped edges but omit such fills, which cannot use a depth buffer.
    pub(super) fn overlaps(self, points: [Vec3; 3]) -> bool {
        let [a, b, c] = points.map(|p| self.local(p));
        if [a, b, c].iter().all(|&p| self.surface(p)) {
            return false;
        }
        let [x, y, z] = points;
        if [(x, y), (y, z), (z, x)]
            .iter()
            .any(|&(u, v)| self.shadow(u, v).is_some())
        {
            return true;
        }
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let inside = |p: DVec3| {
            [(a, b), (b, c), (c, a)]
                .iter()
                .all(|&(u, v)| normal.dot((v - u).cross(p - u)) >= 0.)
        };
        let offset = normal.dot(a);
        if offset.abs() < 1. && inside(normal * offset) {
            return true;
        }
        let t = offset / normal.dot(self.eye);
        t <= 0. && inside(self.eye * t)
    }

    // A sphere's shadow is convex. Its boundary is the near cap and the
    // tangent cone beyond the limb. Split at both quadratics, then classify
    // intervals to discard the irrelevant half of each surface.
    fn shadow(self, a: Vec3, b: Vec3) -> Option<(f32, f32)> {
        let (a, b) = (self.local(a), self.local(b));
        let (fa, fb) = (self.eye.dot(a) - 1., self.eye.dot(b) - 1.);
        // Sampled surface polylines follow the sphere, not a buried chord.
        if self.surface(a) && self.surface(b) {
            return match (self.blocks(a), self.blocks(b)) {
                (false, false) => None,
                (true, true) => Some((0., 1.)),
                (true, false) => Some((0., (fa / (fa - fb)).min(1.) as f32)),
                (false, true) => Some(((fa / (fa - fb)).max(0.) as f32, 1.)),
            };
        }
        let d = b - a;
        let ray = a - self.eye;
        let k = self.eye.length_squared() - 1.;
        let cone = |u: DVec3, v: DVec3| self.eye.dot(u) * self.eye.dot(v) - k * u.dot(v);
        let [s, t] = roots(d.dot(d), a.dot(d), a.dot(a) - 1.);
        let [u, v] = roots(cone(d, d), cone(ray, d), cone(ray, ray));
        let mut cuts = [0., s, t, u, v, 1.];
        cuts.sort_unstable_by(f64::total_cmp);
        let mut intervals = cuts
            .windows(2)
            .filter(|pair| pair[0] < pair[1] && self.blocks(a + d * ((pair[0] + pair[1]) * 0.5)));
        let first = intervals.next()?;
        Some((
            first[0] as f32,
            intervals.next_back().unwrap_or(first)[1] as f32,
        ))
    }
}

// a*t² + 2*b*t + c = 0, keeping only cuts inside the segment.
fn roots(a: f64, b: f64, c: f64) -> [f64; 2] {
    let det = b * b - a * c;
    if det <= 0. {
        return [0.; 2];
    }
    let q = -b - det.sqrt().copysign(b);
    [q / a, c / q].map(|t| t.clamp(0., 1.))
}

impl Frame {
    pub(super) fn set_horizons(&mut self, entities: &[(&String, &Entity)], density: bool) {
        let globes = entities
            .iter()
            .filter(|(_, e)| e.kind == "globe")
            .map(|(_, e)| (Vec3::from(e.position), radius(e, 1.)));
        for (center, radius) in globes.chain(density.then_some((Vec3::ZERO, 1.))) {
            let eye = (self.eye.as_dvec3() - center.as_dvec3()) / f64::from(radius);
            if eye.length_squared() > 1. {
                self.horizons.push(Globe {
                    center,
                    radius,
                    eye,
                });
            }
        }
    }

    pub(super) fn blocked(&self, p: Vec3) -> bool {
        self.horizons.iter().any(|g| g.blocks(g.local(p)))
    }

    pub(super) fn atlas_project(&self, p: Vec3) -> Option<Vec3> {
        self.project(p).filter(|_| !self.blocked(p))
    }

    pub(super) fn atlas_line(&mut self, a: Vec3, b: Vec3, rgb: Vec3, alpha: f32, width: f32) {
        if self.horizons.is_empty() {
            return self.line(a, b, rgb, alpha, width);
        }
        // Procedural work budget admits at most 13 globes plus density.
        let mut shadows = [(0., 0.); MAX_TRIANGLES * 2 / GLOBE_COST + 1];
        let mut n = 0;
        for globe in &self.horizons {
            if let Some(range) = globe.shadow(a, b) {
                shadows[n] = range;
                n += 1;
            }
        }
        shadows[..n].sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut start: f32 = 0.;
        for &(from, to) in &shadows[..n] {
            if start < from {
                self.line(a.lerp(b, start), a.lerp(b, from), rgb, alpha, width);
            }
            start = start.max(to);
        }
        if start < 1. {
            self.line(a.lerp(b, start), b, rgb, alpha, width);
        }
    }

    pub(super) fn uncertainty(&mut self, e: &Entity, p: Vec3, rgb: Vec3) {
        let props = &e.data["properties"];
        let Some(value) = e
            .data
            .get("uncertainty_km")
            .or_else(|| props.get("uncertainty_km"))
        else {
            return;
        };
        let Some(km) = number(value).filter(|&km| km > 0. && km < PI * EARTH_KM) else {
            return;
        };
        let Some(&g) = self.horizons.iter().find(|g| g.surface(g.local(p))) else {
            return;
        };
        let normal = (p - g.center).normalize();
        let (x, y) = normal.any_orthonormal_pair();
        let (s, c) = (km / EARTH_KM).sin_cos();
        let edge = |a: f32| g.center + g.radius * (normal * c + (x * a.cos() + y * a.sin()) * s);
        let mut prev = edge(0.);
        for i in 1..=64 {
            let next = edge(TAU * i as f32 / 64.);
            self.atlas_line(prev, next, rgb, 0.75, 1.);
            prev = next;
        }
    }
}
