//! Terminal playback: render a live x/y/z program into any terminal that
//! speaks the Kitty graphics protocol (Kitty, Ghostty, WezTerm, phux panes).
//! Saved edits hot-reload like `play`; JSON objects on piped stdin update
//! named inputs, so another process can drive the picture.
use crate::player::{Player, Watch, read_program};
use anyhow::{Context, Result};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::{Compression, write::ZlibEncoder};
use holorune::{Inputs, gpu::Headless, materialize};
use std::{
    io::{self, BufRead, IsTerminal, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

/// Cells and pixels of the terminal on stdout. Pixels are 0 when unreported.
fn winsize() -> [u32; 4] {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: TIOCGWINSZ writes one winsize into the pointer we pass.
    if unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws) } != 0 || ws.ws_col == 0
    {
        return [80, 24, 0, 0];
    }
    [ws.ws_col, ws.ws_row, ws.ws_xpixel, ws.ws_ypixel].map(u32::from)
}

/// Render size for `cols`×`rows` cells: keeps the cell area's aspect (Kitty
/// stretches to the placement) and caps the long side at `max` pixels.
fn frame_size([cols, rows, xpx, ypx]: [u32; 4], max: u32) -> [u32; 2] {
    let (cw, ch) = if xpx > 0 && ypx > 0 {
        (xpx as f64 / cols as f64, ypx as f64 / (rows + 1) as f64)
    } else {
        (8., 16.) // ponytail: typical cell aspect when the pty reports no pixels
    };
    let (w, h) = (cols as f64 * cw, rows as f64 * ch);
    let scale = (max as f64 / w.max(h)).min(1.);
    [(w * scale).max(1.) as u32, (h * scale).max(1.) as u32]
}

/// Halves a `w`×`h` RGBA8 frame by averaging each 2×2 block. Rendering at
/// twice the size and folding it back lets one-pixel stars move between
/// pixels smoothly instead of snapping, which upscaled reads as sparkle.
fn halve(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (hw, hh) = (w / 2, h / 2);
    let mut out = Vec::with_capacity(hw * hh * 4);
    for y in 0..hh {
        for x in 0..hw {
            for c in 0..4 {
                let at = |dx, dy| u16::from(rgba[((2 * y + dy) * w + 2 * x + dx) * 4 + c]);
                out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
            }
        }
    }
    out
}

/// RGBA8 to zlib-compressed RGB8 (Kitty `f=24,o=z`). Channels keep 5 bits:
/// the renderer's grain then dithers the steps instead of defeating
/// deflate, cutting a 640 px frame from ~520 KB to ~190 KB on the wire.
fn pack(rgba: &[u8]) -> Result<Vec<u8>> {
    let rgb: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|px| &px[..3])
        .map(|c| c & 0xF8)
        .collect();
    let mut z = ZlibEncoder::new(Vec::with_capacity(rgb.len() / 4), Compression::fast());
    z.write_all(&rgb)?;
    Ok(z.finish()?)
}

/// One Kitty graphics transmit-and-place of a packed frame, chunked at 4096
/// bytes. Reusing image and placement ids replaces the previous frame in place.
fn kitty(packed: &[u8], [w, h]: [u32; 2], cols: u32, rows: u32) -> Vec<u8> {
    let data = STANDARD.encode(packed);
    let mut out = Vec::with_capacity(data.len() + 64 * (data.len() / 4096 + 1));
    let chunks: Vec<&[u8]> = data.as_bytes().chunks(4096).collect();
    for (n, chunk) in chunks.iter().enumerate() {
        let more = u8::from(n + 1 < chunks.len());
        if n == 0 {
            write!(
                out,
                "\x1b_Ga=T,f=24,o=z,s={w},v={h},i=7031,p=1,q=2,C=1,c={cols},r={rows},m={more};"
            )
            .unwrap();
        } else {
            write!(out, "\x1b_Gm={more};").unwrap();
        }
        out.extend_from_slice(chunk);
        out.extend_from_slice(b"\x1b\\");
    }
    out
}

/// Lines of piped stdin, parsed as input objects. A tty sends nothing.
fn inputs_from_stdin() -> mpsc::Receiver<Result<Inputs>> {
    let (send, recv) = mpsc::channel();
    if !io::stdin().is_terminal() {
        thread::spawn(move || {
            for line in io::stdin().lock().lines() {
                let parsed = line.map_err(anyhow::Error::from).and_then(|l| {
                    holorune::parse_unique::<Inputs>(l.as_bytes()).map_err(Into::into)
                });
                if send.send(parsed).is_err() {
                    break;
                }
            }
        });
    }
    recv
}

pub fn term(file: PathBuf, inputs: Inputs, fps: f64, max: u32) -> Result<()> {
    let seen = read_program(&file).with_context(|| file.display().to_string())?;
    let mut player = Player::new(&seen, inputs).with_context(|| file.display().to_string())?;
    let mut watch = Watch { path: file, seen };
    let mut gpu = Headless::new()?;
    let feed = inputs_from_stdin();
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        libc::signal(
            libc::SIGINT,
            stop as extern "C" fn(libc::c_int) as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            stop as extern "C" fn(libc::c_int) as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGHUP,
            stop as extern "C" fn(libc::c_int) as libc::sighandler_t,
        );
    }
    let name = watch.path.file_name().map_or_else(
        || watch.path.display().to_string(),
        |n| n.to_string_lossy().into(),
    );
    let mut out = io::stdout().lock();
    write!(out, "\x1b[?1049h\x1b[?25l\x1b[2J")?;
    let start = Instant::now();
    let period = Duration::from_secs_f64(1. / fps.clamp(1., 60.));
    let (mut checked, mut note, mut shown) = (Instant::now(), String::new(), 0.);
    let result = (|| -> Result<()> {
        while !STOP.load(Ordering::Relaxed) {
            let tick = Instant::now();
            let ws = winsize();
            let rows = ws[1].saturating_sub(1).max(1);
            let size = frame_size([ws[0], rows, ws[2], ws[3]], max);
            let time = start.elapsed().as_secs_f64();
            while let Ok(update) = feed.try_recv() {
                match update {
                    Ok(update) => player.inputs.extend(update),
                    Err(e) => note = format!("input: {e}"),
                }
            }
            if checked.elapsed() >= Duration::from_millis(250) {
                checked = Instant::now();
                match watch.refresh(&mut player, time, size) {
                    Ok(()) if note.starts_with("edit:") => note.clear(),
                    Ok(()) => {}
                    Err(e) => note = format!("edit: {e}"),
                }
            }
            let scene = match player.sample(time, size) {
                Ok(scene) => scene,
                Err(e) => {
                    note = format!("frame: {e}");
                    materialize::scene(&player.last, size[0], size[1])?
                }
            };
            // The scene is laid out at `size`, so points keep their size when
            // drawn at twice it and halved.
            let [w2, h2] = size.map(|n| n * 2);
            let packed = pack(&halve(
                &gpu.render(&scene, w2, h2)?,
                w2 as usize,
                h2 as usize,
            ))?;
            // Synchronized output: the image and status line land as one frame.
            out.write_all(b"\x1b[?2026h\x1b[H")?;
            out.write_all(&kitty(&packed, size, ws[0], rows))?;
            let status = format!(
                " {name} · {:.0} fps · {}",
                shown,
                if note.is_empty() {
                    "ctrl-c quits"
                } else {
                    &note
                }
            );
            let status: String = status
                .chars()
                .filter(|c| !c.is_control())
                .take(ws[0] as usize)
                .collect();
            write!(
                out,
                "\x1b[{};1H\x1b[2K\x1b[2m{status}\x1b[0m\x1b[?2026l",
                ws[1]
            )?;
            out.flush()?;
            let spent = tick.elapsed();
            if let Some(rest) = period.checked_sub(spent) {
                thread::sleep(rest);
            }
            shown = shown * 0.9 + 0.1 / tick.elapsed().as_secs_f64();
        }
        Ok(())
    })();
    write!(out, "\x1b_Ga=d,d=I,i=7031,q=2\x1b\\\x1b[?25h\x1b[?1049l")?;
    out.flush()?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_keeps_cell_aspect_and_cap() {
        assert_eq!(frame_size([100, 40, 0, 0], 2000), [800, 640]);
        assert_eq!(frame_size([100, 40, 0, 0], 400), [400, 320]);
        // 10x20 px cells reported for 41 rows (one is the status line).
        assert_eq!(frame_size([100, 40, 1000, 820], 4000), [1000, 800]);
    }

    #[test]
    fn kitty_chunks_carry_one_header_and_close_with_m0() {
        let png = vec![7u8; 9000];
        let s = String::from_utf8(kitty(&png, [4, 3], 80, 23)).unwrap();
        assert_eq!(s.matches("a=T").count(), 1);
        assert!(s.starts_with("\x1b_Ga=T,f=24,o=z,s=4,v=3,i=7031,p=1,q=2,C=1,c=80,r=23,m=1;"));
        assert_eq!(
            s.matches("\x1b\\").count(),
            STANDARD.encode(&png).len().div_ceil(4096)
        );
        assert!(s.contains("\x1b_Gm=0;"));
    }

    #[test]
    fn halve_averages_each_two_by_two_block() {
        // 4x2 RGBA: left block greys 0/4/8/12, right block all 200.
        let px = |v: u8| [v, v, v, 255];
        let rgba: Vec<u8> = [0, 4, 200, 200, 8, 12, 200, 200]
            .into_iter()
            .flat_map(px)
            .collect();
        assert_eq!(halve(&rgba, 4, 2), [6, 6, 6, 255, 200, 200, 200, 255]);
    }

    #[test]
    fn pack_drops_alpha_keeps_five_bits_and_round_trips() -> Result<()> {
        use std::io::Read;
        let mut rgb = vec![];
        flate2::read::ZlibDecoder::new(&pack(&[8, 255, 7, 1, 16, 15, 64, 255])?[..])
            .read_to_end(&mut rgb)?;
        assert_eq!(rgb, [8, 248, 0, 16, 8, 64]);
        Ok(())
    }
}
