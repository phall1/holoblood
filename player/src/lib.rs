//! What JavaScript calls. A world is an opaque handle; every buffer belongs to the caller.
#![allow(clippy::missing_safety_doc, reason = "every export has the contract of `open_world` and `buffer`")]

mod json;
pub mod motion;
pub mod player;
pub mod scene;
pub mod values;
pub mod world;

use player::Player;
use scene::{Placed, Vertex, Viewport};
use std::alloc::{Layout, alloc, dealloc};
use std::slice;

/// The frame just drawn. `web/player.js` reads it by offset.
#[repr(C)]
pub struct Frame {
    time: f64,
    vertices: u32,
    opaque: u32,
    labels: u32,
    playing: u32,
}

/// What stays the same for as long as a world is open.
#[repr(C)]
pub struct Info {
    start: f64,
    end: f64,
    background: [f32; 3],
    entities: u32,
    /// 1 when the file asks for links, glow, motion or a selection, which this player leaves out.
    partial: u32,
}

/// The world behind a handle.
///
/// # Safety
/// `world` came from `holo_open` and no other reference to it is live. JavaScript is single
/// threaded and no export calls back into it, so each export may borrow the world whole.
unsafe fn open_world<'a>(world: u64) -> &'a mut Player {
    unsafe { &mut *(world as usize as *mut Player) }
}

/// A caller's buffer of `len` values.
///
/// # Safety
/// `at` is aligned for `T` and points at `len` writable values that nothing else borrows.
unsafe fn buffer<'a, T>(at: *mut T, len: usize) -> &'a mut [T] {
    unsafe { slice::from_raw_parts_mut(at, len) }
}

#[unsafe(no_mangle)]
pub extern "C" fn holo_alloc(size: usize, align: usize) -> *mut u8 {
    match Layout::from_size_align(size, align) {
        // SAFETY: the size is not zero.
        Ok(layout) if size > 0 => unsafe { alloc(layout) },
        _ => std::ptr::null_mut(),
    }
}

/// # Safety
/// `at` came from `holo_alloc(size, 16)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_free(at: *mut u8, size: usize) {
    if let Ok(layout) = Layout::from_size_align(size, 16) {
        unsafe { dealloc(at, layout) }
    }
}

/// Opens a file. `0` means it can't be played, and `why` then holds the reason, ended by a NUL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_open(src: *const u8, len: usize, why: *mut u8, room: usize) -> u64 {
    let (src, why) = unsafe { (slice::from_raw_parts(src, len), buffer(why, room)) };
    match Player::open(src) {
        Ok(player) => Box::into_raw(Box::new(player)) as usize as u64,
        Err(reason) => {
            copy_text(&reason, why);
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_info(world: u64, out: *mut Info, len: usize) {
    let (p, out) = unsafe { (open_world(world), buffer(out, len)) };
    out[0] = Info {
        start: p.span.start,
        end: p.span.end,
        background: p.style.background.linear().to_array(),
        entities: p.entities.len() as u32,
        partial: u32::from(p.partial),
    };
}

/// Writes the label of entity `slot`, ended by a NUL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_label(world: u64, slot: u32, out: *mut u8, room: usize) {
    let (p, out) = unsafe { (open_world(world), buffer(out, room)) };
    copy_text(&p.entities[slot as usize].label, out);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_advance(world: u64, seconds: f64) {
    unsafe { open_world(world) }.advance(seconds);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_seek(world: u64, time: f64) {
    unsafe { open_world(world) }.seek(time);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_toggle(world: u64) {
    unsafe { open_world(world) }.toggle();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_orbit(world: u64, dx: f64, dy: f64) {
    unsafe { open_world(world) }.orbit(dx, dy);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_zoom(world: u64, amount: f64) {
    unsafe { open_world(world) }.zoom(amount);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_reset(world: u64) {
    unsafe { open_world(world) }.reset();
}

/// Draws the world as it is now, for a viewport in CSS pixels.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_draw(world: u64, width: f32, height: f32, out: *mut Frame, len: usize) {
    let (p, out) = unsafe { (open_world(world), buffer(out, len)) };
    p.draw(Viewport { width, height });
    out[0] = Frame {
        time: p.time,
        vertices: p.canvas.vertices.len() as u32,
        opaque: p.canvas.opaque as u32,
        labels: p.canvas.labels.len() as u32,
        playing: u32::from(p.playing),
    };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_vertices(world: u64, out: *mut Vertex, len: usize) {
    let (p, out) = unsafe { (open_world(world), buffer(out, len)) };
    copy(&p.canvas.vertices, out);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn holo_labels(world: u64, out: *mut Placed, len: usize) {
    let (p, out) = unsafe { (open_world(world), buffer(out, len)) };
    copy(&p.canvas.labels, out);
}

/// Copies as many values as fit.
fn copy<T: Copy>(from: &[T], out: &mut [T]) {
    let n = from.len().min(out.len());
    out[..n].copy_from_slice(&from[..n]);
}

/// Copies as many whole characters of `text` as fit before a final NUL.
fn copy_text(text: &str, out: &mut [u8]) {
    let n = text.floor_char_boundary(out.len() - 1);
    out[..n].copy_from_slice(&text.as_bytes()[..n]);
    out[n] = 0;
}

#[cfg(test)]
mod tests;
