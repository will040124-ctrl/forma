//! Device-independent scene timelines for the native player. The only inputs
//! to sampling are the parsed score, transport position, duration and motion
//! preference. No frame counter, wall clock, random generator or file access.
mod budget;
pub mod director;
mod format;
mod legacy;
#[cfg(test)]
mod tests;

pub use budget::{Budget, Quality, fit};
use bytemuck::{Pod, Zeroable};
use serde::Deserialize;

pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_BLOCKS: usize = 64;
pub const MAX_SHOTS: usize = 64;
pub const MAX_KEYS: usize = 256;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    #[default]
    Wall,
    Space,
    Rain,
}

impl Surface {
    pub fn glass(self) -> bool {
        self == Self::Rain
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Block {
    pub low: [f32; 4],
    pub high: [f32; 4],
}

/// All register boundaries are 16 bytes. The first six registers after
/// viewport match the original Forma Scene 1 constant buffer. Both surface
/// types read the same optical controls, including when a frame is paused.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Look {
    pub eye: [f32; 4],         // xyz and focal length
    pub sun: [f32; 4],         // light xy, lift and exposure
    pub grade: [f32; 4],       // linear tint and exposure
    pub weather: [f32; 4],     // cloud, wind, wetness, stable seed
    pub flags: [f32; 4],       // block count / extinction, mountain, ocean, gate
    pub projections: [f32; 4], // clock, flock, train, eclipse
    pub fog: [f32; 4],         // tint and optical density
    pub optics: [f32; 4],      // penumbra, reflection, refraction, dust
    pub ink: [f32; 4],         // glyph color and strength
    pub kind: [f32; 4],        // surface, substrate, finish and score time
}

impl Default for Look {
    fn default() -> Self {
        Self {
            eye: [0., 1.5, -4., 1.],
            sun: [-0.36, 0.16, 24., 1.],
            grade: [1.; 4],
            weather: [0.456, 0.65, 0.72, 0.],
            flags: [0.; 4],
            projections: [0.; 4],
            fog: [0.51, 0.55, 0.61, 0.],
            optics: [1., 1., 1., 1.],
            ink: [1., 0.91, 0.74, 1.],
            kind: [0.; 4],
        }
    }
}

impl Look {
    fn blend(self, other: Self, k: f32) -> Self {
        let mut result = self;
        let a = bytemuck::cast_slice_mut::<Look, f32>(std::slice::from_mut(&mut result));
        let b = bytemuck::cast_slice::<Look, f32>(std::slice::from_ref(&other));
        for (x, y) in a.iter_mut().zip(b) {
            if *x != *y {
                *x = (1. - k) * *x + k * *y;
            }
        }
        result
    }
    pub fn is_space(&self) -> bool {
        self.kind[0] == 1.
    }
}

/// Only transitions need two looks. The player uses an immutable copy per
/// submitted job so a late worker cannot see another song's lighting.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Frame {
    pub from: Look,
    pub to: Look,
    pub mix: [f32; 4], // eased weight, transition type, quality, local seconds
}

impl Default for Frame {
    fn default() -> Self {
        let mut look = Look::default();
        look.kind[0] = 2.;
        look.weather = [0.5, 1., 1., 0.];
        look.sun = [-0.31, -0.57, 45.6, 1.];
        look.optics[3] = 0.;
        Self {
            from: look,
            to: look,
            mix: [0., 0., 1., 0.],
        }
    }
}
impl Frame {
    pub fn transitioning(&self) -> bool {
        self.mix[0] > 0. && self.mix[0] < 1.
    }
    pub fn with_budget(mut self, budget: Budget) -> Self {
        self.mix[2] = budget.detail as f32;
        self
    }
}
const _: () = assert!(std::mem::size_of::<Frame>() == 21 * 16);

#[derive(Clone, Debug)]
struct Key {
    at: f64,
    linear: bool,
    value: Look,
}
#[derive(Clone, Debug)]
struct Shot {
    at: f64,
    keys: Vec<Key>,
    transition: f64,
    effect: u8,
}
impl Shot {
    fn sample(&self, at: f64, phase: f64, duration: f64) -> Look {
        let t = (at - self.at).max(0.);
        let i = self
            .keys
            .partition_point(|key| key.at <= t)
            .saturating_sub(1);
        let a = &self.keys[i];
        let mut x = a.value;
        if let Some(b) = self.keys.get(i + 1) {
            let k = ((t - a.at) / (b.at - a.at)).clamp(0., 1.) as f32;
            x = x.blend(b.value, if a.linear { k } else { smooth(k) });
        }
        // Projections on the sculpted wall share a 40 second canonical arc.
        // Space and rain can use the theme author's own timeline length.
        x.kind[3] = if x.kind[0] == 0. {
            (40. * phase) as f32
        } else {
            (duration * phase) as f32
        };
        x
    }
}
fn smooth(k: f32) -> f32 {
    k * k * (3. - 2. * k)
}

#[derive(Clone, Debug)]
pub struct Theme {
    name: String,
    surface: Surface,
    duration: f64,
    blocks: Vec<Block>,
    shots: Vec<Shot>,
    direction: director::Policy,
    source: std::sync::Arc<[u8]>,
}

impl Theme {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        format::parse(bytes)
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn surface(&self) -> Surface {
        self.surface
    }
    pub fn duration(&self) -> f64 {
        self.duration
    }
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
    pub fn direction(&self) -> director::Policy {
        self.direction
    }
    /// A fresh editable copy. Runtime samples never parse JSON or visit a file.
    pub fn document(&self) -> Result<serde_json::Value, String> {
        format::decode(&self.source)
    }
    /// Evaluate a shot without applying its incoming wipe. Used to insert a
    /// key or split a shot at the cursor without changing its composed pose.
    pub fn shot_look(&self, shot: usize, local: f64) -> Option<Look> {
        let shot = self.shots.get(shot)?;
        let time = (shot.at + local.max(0.)).min(self.duration);
        Some(shot.sample(time, time / self.duration, self.duration))
    }
    pub fn key_look(&self, shot: usize, key: usize) -> Option<Look> {
        self.shots.get(shot)?.keys.get(key).map(|k| k.value)
    }
    pub fn shots(&self) -> usize {
        self.shots.len()
    }
    pub fn sample(&self, position: f64, duration: f64, reduced: bool) -> Frame {
        let length = if duration.is_finite() && duration > 0. {
            duration
        } else {
            240.
        };
        let real = if position.is_finite() {
            position.clamp(0., length)
        } else {
            0.
        };
        let phase = if reduced { 0.39 } else { real / length };
        let t = self.duration * phase;
        let i = self
            .shots
            .partition_point(|shot| shot.at <= t)
            .saturating_sub(1);
        let shot = &self.shots[i];
        let clock = if reduced {
            15.6
        } else {
            real.min(604800.) as f32
        };
        let sample =
            |index: usize, local: f64| self.shots[index].sample(local, phase, self.duration);
        let right = sample(i, t);
        let frame = |a, b, w, e| Frame {
            from: a,
            to: b,
            mix: [w, e, 1., clock],
        };
        if i > 0 && shot.transition > 0. && t < shot.at + shot.transition {
            // Hold the outgoing camera on its last composition. Its procedural
            // light, shadows and particles keep travelling through the overlap.
            let left = sample(i - 1, shot.at);
            let k = smooth(((t - shot.at) / shot.transition).clamp(0., 1.) as f32);
            // Reduced motion should freeze a complete shot, never an
            // in-between wipe that would also retain a second GPU surface.
            if reduced {
                let held = if k < 0.5 { left } else { right };
                return frame(held, held, 0., 0.);
            }
            if k <= 0. {
                return frame(left, left, 0., 0.);
            }
            if k < 1. {
                return frame(left, right, k, shot.effect as f32);
            }
        }
        frame(right, right, 0., 0.)
    }
}
