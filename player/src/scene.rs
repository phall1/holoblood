//! One frame: clip-space triangles in linear light, and where each label goes.
use crate::motion::Shape;
use crate::values::Rgb;
use crate::world::{Camera, Data, Entity, Kind};
use glam::{Vec2, Vec3, Vec4};

/// Nothing nearer the eye than this is drawn.
const NEAR: f32 = 0.001;
/// Line widths and strengths, in CSS pixels, from the native renderer.
const CABLE: Stroke = Stroke { width: 1.45, alpha: 0.72 };
const WIRE: Stroke = Stroke { width: 1.1, alpha: 0.44 };

#[derive(Clone, Copy)]
struct Stroke {
    width: f32,
    alpha: f32,
}

/// The vertex both GPU backends read: 32 bytes, clip position then linear RGBA.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub at: Vec4,
    pub color: Vec4,
}

/// Where label `slot` goes, in CSS pixels from the top left.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub slot: u32,
    pub x: f32,
    pub y: f32,
}

/// A see-through quad or triangle waiting to be drawn far to near.
struct Pane {
    depth: f32,
    first: u32,
    count: u32,
}

/// The size of the picture in CSS pixels.
#[derive(Clone, Copy)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
}

/// The camera at one moment, over one viewport.
pub struct Lens {
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    /// Half the viewport, and pixels per unit of slope.
    half: Vec2,
    focal: f32,
}

impl Lens {
    pub fn new(c: Camera, view: Viewport) -> Lens {
        let (sin_yaw, cos_yaw) = (c.yaw as f32).sin_cos();
        let (sin_pitch, cos_pitch) = (c.pitch as f32).sin_cos();
        let forward = -Vec3::new(sin_yaw * cos_pitch, sin_pitch, cos_yaw * cos_pitch);
        let right = Vec3::new(cos_yaw, 0.0, -sin_yaw);
        let half = Vec2::new(view.width, view.height) * 0.5;
        Lens {
            eye: c.target.vec3() - forward * c.distance as f32,
            right,
            up: right.cross(forward),
            forward,
            half,
            focal: half.min_element() * 2.45,
        }
    }

    /// `p` along the camera's own axes: right, up, and depth.
    fn see(&self, p: Vec3) -> Vec3 {
        let v = p - self.eye;
        Vec3::new(v.dot(self.right), v.dot(self.up), v.dot(self.forward))
    }

    /// Seen point to clip space. Depth is `1 - NEAR / depth`, near to far, as in the native renderer.
    fn clip(&self, seen: Vec3) -> Vec4 {
        Vec4::new(seen.x * self.focal / self.half.x, seen.y * self.focal / self.half.y, seen.z - NEAR, seen.z)
    }

    /// Pixels from the top left, or `None` off screen or behind the eye.
    fn pixel(&self, p: Vec3) -> Option<Vec2> {
        let seen = self.see(p);
        if seen.z < NEAR || seen.z.is_nan() {
            return None;
        }
        let at = seen.truncate() * (self.focal / seen.z);
        let on_screen = at.x.abs() <= self.half.x && at.y.abs() <= self.half.y;
        on_screen.then(|| Vec2::new(self.half.x + at.x, self.half.y - at.y))
    }
}

/// The frame being built. Its buffers are kept, so a warm frame allocates nothing.
#[derive(Default)]
pub struct Canvas {
    /// `opaque` solid vertices, then the see-through ones far to near.
    pub vertices: Vec<Vertex>,
    pub opaque: usize,
    pub labels: Vec<Placed>,
    glass: Vec<Vertex>,
    panes: Vec<Pane>,
}

impl Canvas {
    /// Draws every shown entity as it is at `time`.
    pub fn draw(&mut self, entities: &[Entity], ink: Rgb, lens: &Lens, time: f64) {
        self.vertices.clear();
        self.labels.clear();
        self.glass.clear();
        self.panes.clear();
        for (slot, entity) in entities.iter().enumerate() {
            let Some(data) = entity.data().filter(|_| entity.shown() && entity.is_drawable()) else { continue };
            let pose = entity.pose(time);
            let origin = pose.position.vec3();
            let color = pose.color.unwrap_or(ink).linear();
            let shape = data.shape(time);
            let is_mesh = entity.kind == Kind::Mesh;
            if is_mesh {
                self.mesh(lens, shape, origin, color, data);
            } else {
                self.path(lens, shape, origin, color);
            }
            if entity.label.is_empty() {
                continue;
            }
            let anchor = if is_mesh { origin + shape.crown() } else { origin };
            if let Some(at) = lens.pixel(anchor) {
                self.labels.push(Placed { slot: slot as u32, x: at.x, y: at.y });
            }
        }
        self.opaque = self.vertices.len();
        self.panes.sort_unstable_by(|a, b| b.depth.total_cmp(&a.depth));
        for pane in &self.panes {
            let first = pane.first as usize;
            self.vertices.extend_from_slice(&self.glass[first..first + pane.count as usize]);
        }
    }

    fn path(&mut self, lens: &Lens, shape: Shape, origin: Vec3, color: Vec3) {
        let mut points = shape.points().map(|p| origin + p);
        let Some(mut from) = points.next() else { return };
        for to in points {
            self.line(lens, from, to, color, CABLE);
            from = to;
        }
    }

    /// Flat faces under a light carried by the camera, so no side is ever black.
    fn mesh(&mut self, lens: &Lens, shape: Shape, origin: Vec3, color: Vec3, data: &Data) {
        let light = (lens.up * 0.8 - lens.right * 0.55 - lens.forward).normalize_or_zero();
        let alpha = data.opacity();
        for [p, q, r] in shape.faces() {
            let normal = (q - p).cross(r - p).normalize_or_zero();
            let shade = color * (0.28 + 0.72 * normal.dot(light).abs());
            let corners = [origin + p, origin + q, origin + r];
            self.fill(corners.map(|c| lens.clip(lens.see(c))), shade.extend(alpha));
            if data.wireframe() {
                let [a, b, c] = corners;
                for (from, to) in [(a, b), (b, c), (c, a)] {
                    self.line(lens, from, to, color, WIRE);
                }
            }
        }
    }

    /// A segment of constant width on screen, cut where it passes the eye.
    fn line(&mut self, lens: &Lens, from: Vec3, to: Vec3, color: Vec3, stroke: Stroke) {
        let (mut a, mut b) = (lens.see(from), lens.see(to));
        if a.z < NEAR && b.z < NEAR {
            return;
        }
        if a.z < NEAR {
            a = a.lerp(b, (NEAR - a.z) / (b.z - a.z));
        }
        if b.z < NEAR {
            b = b.lerp(a, (NEAR - b.z) / (a.z - b.z));
        }
        let along = (b.truncate() / b.z - a.truncate() / a.z).normalize_or_zero();
        // Half the width across the line, in clip units at depth 1.
        let side = (along.perp() / lens.half * (stroke.width * 0.5)).extend(0.0).extend(0.0);
        let (p, q) = (lens.clip(a), lens.clip(b));
        let (dp, dq) = (side * p.w, side * q.w);
        self.fill([p - dp, q - dq, q + dq, p - dp, q + dq, p + dp], color.extend(stroke.alpha));
    }

    /// Queues triangles of one colour: solid ones to draw now, see-through ones to sort.
    fn fill<const N: usize>(&mut self, corners: [Vec4; N], color: Vec4) {
        let vertices = corners.map(|at| Vertex { at, color });
        if color.w == 1.0 {
            self.vertices.extend_from_slice(&vertices);
            return;
        }
        let depth = corners.iter().map(|at| at.w).sum::<f32>() / N as f32;
        self.panes.push(Pane { depth, first: self.glass.len() as u32, count: N as u32 });
        self.glass.extend_from_slice(&vertices);
    }
}

impl Shape<'_> {
    /// Where a label clears the shape it names: the top centre of its bounds, or above its highest
    /// face when nothing lies under that centre, as between two towers.
    fn crown(self) -> Vec3 {
        let empty = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        let (min, max) = self.points().fold(empty, |(min, max), p| (min.min(p), max.max(p)));
        let middle = ((min + max) * 0.5).with_y(max.y);
        let mut highest = middle.with_y(f32::NEG_INFINITY);
        for face in self.faces() {
            if covers(face, middle) {
                return middle;
            }
            let [a, b, c] = face;
            let centre = (a + b + c) / 3.0;
            if centre.y > highest.y {
                highest = centre;
            }
        }
        let flat = min.x == max.x || min.z == max.z;
        if flat { middle } else { highest }
    }
}

/// Whether `face`, seen from above, has `p` inside it or on its edge.
fn covers([a, b, c]: [Vec3; 3], p: Vec3) -> bool {
    let turn = |from: Vec3, to: Vec3| (to.x - from.x) * (p.z - from.z) - (to.z - from.z) * (p.x - from.x);
    let area = (b.x - a.x) * (c.z - a.z) - (b.z - a.z) * (c.x - a.x);
    let sides = [turn(a, b), turn(b, c), turn(c, a)];
    area != 0.0 && sides.iter().all(|side| side * area.signum() >= -1e-6 * area.abs())
}
