//! Sparse depth queries at projected pick and label anchors.
use super::{Frame, Scene, Vertex};
use glam::Vec3;
use std::collections::HashSet;

const LEVELS: usize = 7; // 1x1 through 64x64, independent of viewport size
const MAX_TESTS: usize = 4_000_000;

fn cell(v: f32, side: usize) -> usize {
    (((v + 1.) * 0.5 * side as f32) as usize).min(side - 1)
}

// Store a face at the finest level where its bounds touch at most four
// cells. A pick checks one cell per level and sees each candidate once.
fn insert(levels: &mut [Vec<Vec<usize>>], index: usize, face: &[Vertex; 3]) {
    let [a, b, c] = face.map(|v| Vec3::from(v.pos));
    let lo = a.min(b).min(c);
    let hi = a.max(b).max(c);
    for (level, bins) in levels.iter_mut().enumerate().rev() {
        let side = 1 << level;
        let (x0, x1) = (cell(lo.x, side), cell(hi.x, side));
        let (y0, y1) = (cell(lo.y, side), cell(hi.y, side));
        if x1 > x0 + 1 || y1 > y0 + 1 {
            continue;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                bins[y * side + x].push(index);
            }
        }
        break;
    }
}

fn blocks(face: &[Vertex; 3], anchor: Vec3) -> bool {
    // Signed subareas include shared edges in either winding. Interpolate
    // projected depth in f64, rounding once to the anchor's precision.
    let [a, b, c] = face.map(|v| Vec3::from(v.pos).as_dvec3());
    let p = anchor.truncate().as_dvec2();
    let [u, v, w] = [a, b, c].map(|q| q.truncate() - p);
    let (x, y, z) = (v.perp_dot(w), w.perp_dot(u), u.perp_dot(v));
    if x.min(y).min(z) < 0. && x.max(y).max(z) > 0. {
        return false;
    }
    let area = x + y + z;
    area != 0. && (((x * a.z + y * b.z + z * c.z) / area) as f32) < anchor.z
}

impl Frame {
    pub(super) fn occlude(&self, scene: &mut Scene) {
        self.occlude_with_budget(scene, MAX_TESTS);
    }

    fn occlude_with_budget(&self, scene: &mut Scene, mut budget: usize) {
        if self.opaque_faces.is_empty() || self.anchors.is_empty() {
            return;
        }
        debug_assert_eq!(scene.points.len(), self.anchors.len());
        let mut levels: [_; LEVELS] = std::array::from_fn(|i| vec![Vec::new(); 1 << (2 * i)]);
        for index in self.opaque_faces.iter().cloned().flatten() {
            // A mesh range can also contain translucent wireframe strokes.
            let face = &self.triangles[index];
            if face.iter().all(|vertex| vertex.color[3] == 1.) {
                insert(&mut levels, index, face);
            }
        }

        let mut anchors = self.anchors.iter();
        scene.points.retain(|_| {
            let (at, own) = anchors.next().unwrap();
            let p = *at / self.half.extend(1.);
            for (level, bins) in levels.iter().enumerate() {
                let side = 1 << level;
                for &index in &bins[cell(p.y, side) * side + cell(p.x, side)] {
                    // Keep priority order and omit unverified picks on overload.
                    if budget == 0 {
                        scene.truncated = true;
                        return false;
                    }
                    budget -= 1;
                    if !own.contains(&index) && blocks(&self.triangles[index], p) {
                        return false;
                    }
                }
            }
            true
        });
        let visible: HashSet<_> = scene.points.iter().map(|p| p.0.as_str()).collect();
        scene.labels.retain(|l| visible.contains(l.id.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Label;

    fn face(points: [[f32; 3]; 3]) -> [Vertex; 3] {
        points.map(|pos| Vertex {
            pos,
            color: [1.; 4],
        })
    }

    #[test]
    fn translucent_wire_in_mesh_range_does_not_consume_pick_budget() {
        let mut frame = Frame::new(&Default::default(), 800, 400, 0.);
        let mut wire = face([[-1., -0.01, 0.], [1., -0.01, 0.], [0., 0.01, 0.]]);
        for vertex in &mut wire {
            vertex.color[3] = 0.44;
        }
        frame.triangles.push(wire);
        frame.opaque_faces.push(0..1);
        frame.anchors.push((Vec3::Z, 0..0));
        let mut scene = Scene::default();
        scene.points.push(("under wire".into(), 0., 0.));
        frame.occlude_with_budget(&mut scene, 0);
        assert!(!scene.truncated);
        assert_eq!(scene.points.len(), 1);
    }

    #[test]
    fn overlapping_faces_exhaust_shared_budget_in_pick_order() {
        let mut frame = Frame::new(&Default::default(), 800, 400, 0.);
        frame.triangles = vec![face([[-1., -1., 1.], [1., -1., 1.], [0., 1., 1.]]); 2];
        frame.opaque_faces.push(0..2);
        frame.anchors = vec![(Vec3::ZERO, 0..0); 2];
        let mut scene = Scene::default();
        scene.points.push(("first".into(), 0., 0.));
        scene.points.push(("second".into(), 0., 0.));
        frame.occlude_with_budget(&mut scene, 3);
        assert!(scene.truncated);
        assert_eq!(scene.points, [("first".into(), 0., 0.)]);
    }

    #[test]
    fn depth_at_anchor_handles_slope_edges_winding_and_ties() {
        let mut tri = face([[-1., -1., 0.], [1., -1., 1.], [-1., 1., 0.]]);
        for _ in 0..2 {
            assert!(blocks(&tri, Vec3::new(-0.5, 0., 0.3)));
            assert!(!blocks(&tri, Vec3::new(-0.5, 0., 0.25)));
            assert!(!blocks(&tri, Vec3::new(0.5, -0.75, 0.6)));
            assert!(blocks(&tri, Vec3::new(0., 0., 0.6)));
            assert!(!blocks(&tri, Vec3::new(0., 0.1, 1.)));
            tri.reverse();
        }
        assert!(!blocks(&face([[0.; 3]; 3]), Vec3::Z));
    }

    #[test]
    fn only_indexed_faces_hide_picks_and_corresponding_labels() {
        let mut frame = Frame::new(&Default::default(), 800, 400, 0.);
        frame
            .triangles
            .push(face([[-1., -1., 0.], [1., -1., 0.], [0., 1., 0.]]));
        frame
            .triangles
            .push(face([[0.98, 1., 0.5], [1., 0.98, 0.5], [1., 1., 0.5]]));
        frame.opaque_faces.push(1..2);
        frame.anchors = vec![
            (Vec3::Z, 0..0),
            (Vec3::new(398., 199., 0.8), 0..0),
            (Vec3::new(400., 200., 0.4), 0..0),
        ];
        let mut scene = Scene::default();
        for id in ["unlabelled", "behind", "front"] {
            scene.points.push((id.into(), 0., 0.));
        }
        for id in ["behind", "front"] {
            scene.labels.push(Label {
                id: id.into(),
                text: id.into(),
                x: 0.,
                y: 0.,
            });
        }
        frame.occlude(&mut scene);
        assert_eq!(scene.points.len(), 2);
        assert_eq!(scene.points[0].0, "unlabelled");
        assert_eq!(scene.points[1].0, "front");
        assert_eq!(scene.labels.len(), 1);
        assert_eq!(scene.labels[0].id, "front");
        assert!(!scene.truncated);
    }
}
