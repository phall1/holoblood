//! `[x, y, z]` and `"#rrggbb"`, read straight into flat values.
use crate::json::{Bad, Json, Reader, Result};
use crate::world::{REACH, within};
use glam::Vec3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Xyz {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

impl Xyz {
    pub fn vec3(self) -> Vec3 {
        Vec3::new(self.x as f32, self.y as f32, self.z as f32)
    }
}

impl Rgb {
    pub fn parse(text: &str) -> Option<Rgb> {
        let digits = text.strip_prefix('#').filter(|d| d.len() == 6)?.as_bytes();
        let nibble = |i: usize| (digits[i] as char).to_digit(16).map(|d| d as u8);
        let pair = |i: usize| Some(nibble(i)? * 16 + nibble(i + 1)?);
        Some(Rgb([pair(0)?, pair(2)?, pair(4)?]))
    }

    /// Linear light, the space meshes are shaded and blended in.
    pub fn linear(self) -> Vec3 {
        Vec3::from_array(self.0.map(|channel| {
            let x = f32::from(channel) / 255.0;
            if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
        }))
    }
}

impl Json for Xyz {
    fn read(r: &mut Reader) -> Result<Self> {
        let mut coordinate = |before| {
            r.expect(before, "[x, y, z]")?;
            r.next();
            let start = r.at();
            let n = f64::read(r)?;
            if within(n, REACH) { Ok(n) } else { Err(Bad::new(start, "a coordinate within 1e7")) }
        };
        let xyz = Xyz { x: coordinate(b'[')?, y: coordinate(b',')?, z: coordinate(b',')? };
        r.expect(b']', "[x, y, z]")?;
        Ok(xyz)
    }
}

impl Json for Rgb {
    fn read(r: &mut Reader) -> Result<Self> {
        r.next();
        let start = r.at();
        Rgb::parse(&r.text()?).ok_or_else(|| Bad::new(start, "#rrggbb"))
    }
}
