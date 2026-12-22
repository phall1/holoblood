//! A world stores display choices separately from observations and entity colors.
use crate::model::World;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const GUIDE: &str = r##"Use {"op":"style","input":{"preset":"paper","accent":"#a34019","marker_scale":1.2}}
or world.style({preset:"graphite"}). A preset resets the palette; omit it to patch.
Colors are sRGB #rrggbb. background, accent (selection), ink (uncolored marks),
marker_scale [0.25,4], bloom [0,1], graticule and motion (decorative flows)
are optional. Default graphite has no bloom, stars, scan effects or pulsing points.
Motion never changes the timeline or recorded samples. data.symbol on a node or
track selects circle, square, diamond or triangle. Mesh data.opacity [0,1]
and data.wireframe control surface presentation. Explicit entity colors win."##;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    pub paper: bool,
    #[serde(with = "rgb")]
    pub background: [f32; 3],
    #[serde(with = "rgb")]
    pub accent: [f32; 3],
    #[serde(with = "rgb")]
    pub ink: [f32; 3],
    pub bloom: f32,
    pub marker_scale: f32,
    pub graticule: bool,
    pub motion: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            paper: false,
            background: linear(0x181a1d),
            accent: linear(0xff9955),
            ink: linear(0xb5d9c2),
            bloom: 0.,
            marker_scale: 1.,
            graticule: false,
            motion: false,
        }
    }
}

impl Style {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            (0.25..=4.).contains(&self.marker_scale),
            "invalid marker_scale"
        );
        ensure!((0.0..=1.).contains(&self.bloom), "invalid bloom");
        for channel in self.ink.iter().chain(&self.background).chain(&self.accent) {
            ensure!((0.0..=1.).contains(channel), "invalid color channel");
        }
        Ok(())
    }

    fn preset(name: &str) -> Result<Self> {
        match name {
            "graphite" => Ok(Self::default()),
            "paper" => Ok(Self {
                paper: true,
                background: linear(0xf6f4ee),
                accent: linear(0xb54416),
                ink: linear(0x205e51),
                ..Self::default()
            }),
            _ => anyhow::bail!("unknown style preset {name}"),
        }
    }
}

pub fn apply(world: &mut World, request: Value) -> Result<Value> {
    let Value::Object(mut changes) = request else {
        anyhow::bail!("expected style object")
    };
    let base = match changes.remove("preset") {
        Some(Value::String(name)) => Style::preset(&name)?,
        Some(_) => anyhow::bail!("expected style preset name"),
        None => world.style,
    };
    let mut value = serde_json::to_value(base)?;
    value.as_object_mut().unwrap().extend(changes);
    let style: Style = serde_json::from_value(value)?;
    style.validate()?;
    world.style = style;
    Ok(serde_json::to_value(style)?)
}

pub(crate) fn linear(hex: u32) -> [f32; 3] {
    [hex >> 16, hex >> 8, hex].map(|v| {
        let x = (v & 255) as f32 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    })
}

mod rgb {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f32; 3], D::Error> {
        let text = String::deserialize(d)?;
        let hex = text
            .strip_prefix('#')
            .filter(|v| v.len() == 6 && v.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or_else(|| D::Error::custom("expected #rrggbb"))?;
        Ok(super::linear(
            u32::from_str_radix(hex, 16).map_err(D::Error::custom)?,
        ))
    }

    pub fn serialize<S: Serializer>(channels: &[f32; 3], s: S) -> Result<S::Ok, S::Error> {
        let [r, g, b] = channels.map(|x| {
            let c = if x <= 0.0031308 {
                12.92 * x
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            };
            (c * 255.).round() as u8
        });
        s.serialize_str(&format!("#{r:02x}{g:02x}{b:02x}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn patch_preserves_scene_and_rejects_invalid_changes() -> Result<()> {
        let mut w = World::default();
        assert!(json!(w).get("style").is_none());
        apply(&mut w, json!({"preset":"paper","accent":"#1122ff"}))?;
        let before = apply(&mut w, json!({"marker_scale":1.5}))?;
        assert_eq!(before["accent"], "#1122ff");
        assert!(w.style.paper);
        for bad in [
            json!({"preset":"x"}),
            json!({"ink":"#000"}),
            json!({"bloom":2}),
            json!({"unknown":1}),
        ] {
            assert!(apply(&mut w, bad).is_err());
            assert_eq!(json!(w.style), before);
        }
        assert_eq!(serde_json::from_value::<World>(json!(w))?, w);
        Ok(())
    }
}
