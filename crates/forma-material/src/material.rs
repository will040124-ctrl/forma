//! Reusable Aether material library: presets, parameter blending and a bounded
//! layer cache.
//!
//! This is the CPU screen-space compositor path. It samples a Forma-owned
//! backdrop; it cannot capture arbitrary windows and has no runtime shader
//! injection.

use std::collections::VecDeque;

use crate::optics::{AetherParams, AetherPreset, AetherQuality};

/// Optical finish for surfaces that sit over a stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlassTier {
    UltraThin,
    Dock,
    Sheet,
    Popover,
    Card,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassTierParams {
    pub blur_level: f32,
    pub min_tint_alpha: f32,
    pub saturate: f32,
    pub rim_gain: f32,
    pub samples_backdrop: bool,
}

impl GlassTier {
    pub const fn params(self) -> GlassTierParams {
        let (blur_level, min_tint_alpha, saturate, rim_gain) = match self {
            Self::UltraThin => (1.5, 0.0, 1.35, 0.75),
            Self::Dock => (2.5, 0.0, 1.55, 1.2),
            Self::Sheet => (3.5, 0.0, 1.45, 1.0),
            Self::Popover => (4.0, 0.85, 1.35, 0.85),
            Self::Card => (0.0, 0.0, 1.0, 0.6),
        };
        GlassTierParams {
            blur_level,
            min_tint_alpha,
            saturate,
            rim_gain,
            samples_backdrop: !matches!(self, Self::Card),
        }
    }
}

/// Linear blend between two material parameter sets.
pub fn blend_params(from: &AetherParams, to: &AetherParams, t: f32) -> AetherParams {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    AetherParams {
        transmission: lerp(from.transmission, to.transmission),
        refraction: lerp(from.refraction, to.refraction),
        diffusion: lerp(from.diffusion, to.diffusion),
        absorption: lerp(from.absorption, to.absorption),
        optical_depth: lerp(from.optical_depth, to.optical_depth),
        light_scattering: lerp(from.light_scattering, to.light_scattering),
        tint: [
            lerp(from.tint[0], to.tint[0]),
            lerp(from.tint[1], to.tint[1]),
            lerp(from.tint[2], to.tint[2]),
        ],
        light_position: [
            lerp(from.light_position[0], to.light_position[0]),
            lerp(from.light_position[1], to.light_position[1]),
        ],
    }
    .clamped()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialSpec {
    pub params: AetherParams,
    pub quality: AetherQuality,
}

impl MaterialSpec {
    pub fn new(params: AetherParams, quality: AetherQuality) -> Self {
        Self {
            params: params.clamped(),
            quality,
        }
    }

    pub fn preset(preset: AetherPreset, quality: AetherQuality) -> Self {
        Self::new(preset.params(), quality)
    }

    /// Low-distortion glass for panels that sample a live backdrop. Shapes stay
    /// aligned; transmission is high and diffusion is deliberately small.
    pub fn backdrop(quality: AetherQuality) -> Self {
        Self::new(
            AetherParams {
                transmission: 0.94,
                refraction: 0.03,
                diffusion: 0.01,
                absorption: 0.02,
                optical_depth: 0.05,
                light_scattering: 0.02,
                tint: [0.97, 0.99, 1.0],
                light_position: [0.34, 0.28],
            },
            quality,
        )
    }
}

/// Named materials available to components and labs.
pub fn material_presets() -> [(&'static str, AetherPreset); 5] {
    let _ = AetherPreset::all();
    [
        ("澄澈", AetherPreset::Clear),
        ("星云", AetherPreset::Nebula),
        ("虚空", AetherPreset::Void),
        ("流明", AetherPreset::Lumen),
        ("轨道", AetherPreset::Orbit),
    ]
}

/// Quantized cache key. Parameters are rounded to 0.001 so tiny animation
/// noise does not thrash the cache, while visible changes miss.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaterialKey {
    pub width: u16,
    pub height: u16,
    pub exponent: u32,
    pub params: [u32; 11],
    pub quality: u8,
}

impl MaterialKey {
    pub fn new(
        width: usize,
        height: usize,
        exponent: f32,
        params: &AetherParams,
        quality: AetherQuality,
    ) -> Self {
        let q = |value: f32| -> u32 { ((value.clamp(-4.0, 4.0) * 1000.0).round() as i32) as u32 };
        Self {
            width: width.min(u16::MAX as usize) as u16,
            height: height.min(u16::MAX as usize) as u16,
            exponent: q(exponent),
            params: [
                q(params.transmission),
                q(params.refraction),
                q(params.diffusion),
                q(params.absorption),
                q(params.optical_depth),
                q(params.light_scattering),
                q(params.tint[0]),
                q(params.tint[1]),
                q(params.tint[2]),
                q(params.light_position[0]),
                q(params.light_position[1]),
            ],
            quality: match quality {
                AetherQuality::Lite => 0,
                AetherQuality::Standard => 1,
                AetherQuality::Ultra => 2,
            },
        }
    }
}

struct CacheEntry {
    key: MaterialKey,
    pixels: Vec<u8>,
    width: usize,
    height: usize,
}

/// Bounded FIFO cache for composited material layers.
pub struct MaterialCache {
    max_entries: usize,
    entries: VecDeque<CacheEntry>,
}

impl MaterialCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            entries: VecDeque::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, key: &MaterialKey) -> Option<(&[u8], usize, usize)> {
        self.entries
            .iter()
            .find(|entry| entry.key == *key)
            .map(|entry| (entry.pixels.as_slice(), entry.width, entry.height))
    }

    pub fn insert(&mut self, key: MaterialKey, pixels: Vec<u8>, width: usize, height: usize) {
        self.entries.retain(|entry| entry.key != key);
        while self.entries.len() >= self.max_entries {
            self.entries.pop_front();
        }
        self.entries.push_back(CacheEntry {
            key,
            pixels,
            width,
            height,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_tiers_order_blur_and_protect_popover_readability() {
        let thin = GlassTier::UltraThin.params();
        let dock = GlassTier::Dock.params();
        let sheet = GlassTier::Sheet.params();
        let popover = GlassTier::Popover.params();
        assert!(thin.blur_level < dock.blur_level && dock.blur_level < sheet.blur_level);
        assert!(popover.min_tint_alpha >= 0.85);
        assert!(dock.rim_gain > sheet.rim_gain);
        assert!(!GlassTier::Card.params().samples_backdrop);
    }

    fn a() -> AetherParams {
        AetherParams {
            transmission: 0.8,
            refraction: 0.1,
            diffusion: 0.2,
            absorption: 0.1,
            optical_depth: 0.3,
            light_scattering: 0.2,
            tint: [1.0, 1.0, 1.0],
            light_position: [0.3, 0.3],
        }
    }

    fn b() -> AetherParams {
        AetherParams {
            transmission: 0.6,
            refraction: 0.3,
            diffusion: 0.4,
            absorption: 0.3,
            optical_depth: 0.7,
            light_scattering: 0.6,
            tint: [0.8, 0.9, 1.0],
            light_position: [0.7, 0.5],
        }
    }

    #[test]
    fn blend_hits_endpoints_and_midpoint() {
        assert_eq!(blend_params(&a(), &b(), 0.0), a().clamped());
        assert_eq!(blend_params(&a(), &b(), 1.0), b().clamped());
        let mid = blend_params(&a(), &b(), 0.5);
        assert!((mid.transmission - 0.7).abs() < 1e-6);
        assert!((mid.tint[0] - 0.9).abs() < 1e-6);
    }

    #[test]
    fn key_quantizes_small_noise() {
        let mut p = a();
        let k1 = MaterialKey::new(100, 100, 3.0, &p, AetherQuality::Ultra);
        p.transmission += 0.0002;
        let k2 = MaterialKey::new(100, 100, 3.0, &p, AetherQuality::Ultra);
        assert_eq!(k1, k2);
        p.transmission += 0.02;
        let k3 = MaterialKey::new(100, 100, 3.0, &p, AetherQuality::Ultra);
        assert_ne!(k1, k3);
    }

    #[test]
    fn cache_evicts_oldest_and_replaces_same_key() {
        let mut cache = MaterialCache::new(2);
        let key = |width: usize| MaterialKey::new(width, 10, 3.0, &a(), AetherQuality::Lite);
        cache.insert(key(1), vec![1; 4], 1, 1);
        cache.insert(key(2), vec![2; 4], 1, 1);
        assert_eq!(cache.get(&key(1)).unwrap().0, &[1; 4]);
        cache.insert(key(3), vec![3; 4], 1, 1);
        assert!(cache.get(&key(1)).is_none());
        assert_eq!(cache.len(), 2);
        cache.insert(key(2), vec![9; 4], 1, 1);
        assert_eq!(cache.get(&key(2)).unwrap().0, &[9; 4]);
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn presets_are_named() {
        let list = material_presets();
        assert_eq!(list.len(), 5);
        assert_eq!(list[0].0, "澄澈");
    }
}
