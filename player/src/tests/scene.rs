//! The picture: where things land, what is solid, and how the clock runs.
use crate::player::{Player, Span};
use crate::scene::Viewport;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

const VIEW: Viewport = Viewport { width: 1000.0, height: 600.0 };
/// One upright square, two triangles, from (-1,-1,0) to (1,1,0), sliding right over two seconds.
const SQUARE: &str = r#"{"kind":"mesh","label":"square","data":{"points":[[-1,-1,0],[1,-1,0],[1,1,0],[-1,-1,0],[1,1,0],[-1,1,0]],"keyframes":[{"time":0,"position":[0,0,0]},{"time":2,"position":[1,0,0]}]}}"#;

/// Counts this thread's allocations, so a test can show that a warm frame makes none.
struct Counting;

thread_local!(static ALLOCATIONS: Cell<usize> = const { Cell::new(0) });

// SAFETY: every call goes straight to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

fn open(entities: &str) -> Player {
    let world = format!(
        r#"{{"format":"holorune.world/1","world":{{"speed":1,"camera":{{"pitch":0,"distance":4}},"entities":{{{entities}}}}}}}"#
    );
    Player::open(world.as_bytes()).unwrap()
}

fn square() -> Player {
    open(&format!(r#""a":{SQUARE}"#))
}

#[track_caller]
fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.01, "{a} is not near {b}");
}

#[test]
fn a_face_lands_where_the_native_projection_puts_it() {
    let mut p = square();
    p.draw(VIEW);
    assert_eq!((p.canvas.vertices.len(), p.canvas.opaque), (6, 6));
    let at = p.canvas.vertices[0].at;
    // focal = 300 * 2.45, so one unit four away is 183.75 px from the centre.
    near(at.x / at.w * 500.0, -183.75);
    near(at.y / at.w * 300.0, -183.75);
    near(at.z / at.w, 1.0 - 0.001 / 4.0);
}

#[test]
fn a_mesh_label_sits_at_the_top_centre_of_its_bounds_and_follows_it() {
    let mut p = square();
    p.draw(VIEW);
    near(p.canvas.labels[0].x, 500.0);
    near(p.canvas.labels[0].y, 300.0 - 183.75);
    p.seek(2.0);
    p.draw(VIEW);
    near(p.canvas.labels[0].x, 683.75);
}

#[test]
fn see_through_panes_come_last_far_to_near() {
    let cable = r#"{"kind":"path","data":{"points":[[0,0,1],[1,0,1],[1,0,-1],[0,0,-1]]}}"#;
    let mut p = open(&format!(r#""a":{cable},"b":{SQUARE}"#));
    p.draw(VIEW);
    assert_eq!((p.canvas.opaque, p.canvas.vertices.len()), (6, 6 + 3 * 6));
    near(p.canvas.vertices[6].at.w, 5.0);
    near(p.canvas.vertices[18].at.w, 3.0);
}

#[test]
fn a_line_through_the_eye_is_cut_not_dropped_or_folded() {
    let mut p = open(r#""a":{"kind":"path","data":{"points":[[0.5,0,0],[0.5,0,9]]}}"#);
    p.draw(VIEW);
    assert_eq!(p.canvas.vertices.len(), 6);
    assert!(p.canvas.vertices.iter().all(|v| v.at.w >= 0.00099 && v.at.is_finite()));
}

#[test]
fn the_clock_stops_at_the_end_and_plays_again_from_the_start() {
    let mut p = square();
    assert!(p.playing);
    assert_eq!(p.span, Span { start: 0.0, end: 2.0 });
    p.advance(1.5);
    assert_eq!((p.time, p.playing), (1.5, true));
    p.advance(1.5);
    assert_eq!((p.time, p.playing), (2.0, false));
    p.toggle();
    assert_eq!((p.time, p.playing), (0.0, true));
    p.seek(9.0);
    assert_eq!((p.time, p.playing), (2.0, false));
}

#[test]
fn reset_undoes_orbit_and_zoom() {
    let mut p = square();
    let home = p.camera_now();
    p.orbit(100.0, -900.0);
    p.zoom(1.0);
    assert_eq!(p.camera_now().pitch, -1.54);
    assert_ne!(p.camera_now(), home);
    p.reset();
    assert_eq!(p.camera_now(), home);
}

#[test]
fn a_warm_frame_allocates_nothing() {
    let mut p = open(&format!(r#""a":{SQUARE},"b":{{"kind":"path","data":{{"points":[[0,0,0],[1,1,1],[2,0,0]]}}}}"#));
    p.draw(VIEW);
    let before = ALLOCATIONS.get();
    p.draw(VIEW);
    assert_eq!(ALLOCATIONS.get(), before);
    assert_eq!(p.canvas.vertices.len(), 18);
}

#[test]
fn a_label_between_two_towers_moves_onto_one() {
    let posts = |x: i32| format!("[{x},0,0],[{},0,0],[{x},0,1],[{x},3,0],[{},3,0],[{x},3,1]", x + 1, x + 1);
    let mut p =
        open(&format!(r#""a":{{"kind":"mesh","label":"Towers","data":{{"points":[{},{}]}}}}"#, posts(-3), posts(2)));
    p.zoom(2.0);
    p.draw(VIEW);
    assert!((p.canvas.labels[0].x - 500.0).abs() > 20.0, "{:?}", p.canvas.labels);
}

#[test]
fn a_viewer_can_turn_and_zoom_a_camera_the_file_moves() {
    let shot = r#""a":{"kind":"panel","hidden":true,"data":{"camera_keyframes":[{"time":0,"yaw":0,"pitch":1.5,"distance":4},{"time":2,"yaw":2,"pitch":0,"distance":8}]}}"#;
    let mut p = open(shot);
    p.orbit(-125.0, 900.0);
    p.zoom(f64::ln(2.0));
    assert_eq!((p.camera_now().yaw, p.camera_now().pitch), (1.0, 1.54));
    assert!((p.camera_now().distance - 8.0).abs() < 1e-9);
    p.seek(2.0);
    assert_eq!(p.camera_now().yaw, 3.0);
    assert!((p.camera_now().distance - 16.0).abs() < 1e-9);
    p.reset();
    assert_eq!((p.camera_now().yaw, p.camera_now().distance), (2.0, 8.0));
}

#[test]
fn the_slider_covers_the_keys_and_a_short_lead_in_but_not_the_years_before_a_timestamp() {
    let at = |time: f64, first: f64| {
        let keys = format!(r#"[{{"time":{first},"size":1}},{{"time":{},"size":2}}]"#, first + 10.0);
        let src = format!(
            r#"{{"format":"holorune.world/1","world":{{"speed":1,"time":{time},"entities":{{"a":{{"kind":"path","data":{{"points":[[0,0,0]],"keyframes":{keys}}}}}}}}}}}"#
        );
        let p = Player::open(src.as_bytes()).unwrap();
        (p.span.start, p.span.end, p.time)
    };
    assert_eq!(at(1.7e9, 1.7e9), (1.7e9, 1.7e9 + 10.0, 1.7e9));
    assert_eq!(at(0.0, 1.7e9), (1.7e9, 1.7e9 + 10.0, 1.7e9));
    assert_eq!(at(0.0, 2.0), (0.0, 12.0, 0.0));
    assert_eq!(at(5.0, 0.0), (0.0, 10.0, 5.0));
}

#[test]
fn zooming_keeps_a_camera_the_file_points_straight_down() {
    let src = r#"{"format":"holorune.world/1","world":{"camera":{"pitch":2.5},"entities":{}}}"#;
    let mut p = Player::open(src.as_bytes()).unwrap();
    p.zoom(0.1);
    assert_eq!(p.camera_now().pitch, 2.5);
    p.orbit(0.0, 1.0);
    assert_eq!(p.camera_now().pitch, 1.54);
}
