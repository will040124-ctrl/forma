//! Curated physical optical material families for Forma UI components.
//!
//! Each family models a distinct optical phenomenon (atmospheric subsurface
//! bloom, chromatic prism refraction, cylindrical fluted ribs, micro-crystal
//! dew frost, thin-film dichroic interference, and matte ceramic anodizing)
//! rather than just varying a single opacity slider.

/// First-class reusable surface material families across Forma UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SurfaceMaterial {
    /// 雾霭烟熏玻璃：低噪烟熏透射基体 + 内部次表面柔光散射 + 1px 锐利镜面棱边
    #[default]
    AtmosphericSmoke,
    /// 棱镜液态玻璃：连续透镜折射 + 轻微虹彩 + 晶体透光
    PrismLiquid,
    /// 长虹棱纹玻璃：周期性柱面微透镜竖向折射条纹 + 凹槽菲涅尔高光棱
    FlutedRibbed,
    /// 凝露微霜玻璃：丝绒微晶磨砂散射 + 温润冷高光 + 极微弱凝露光点
    DewFrost,
    /// 二向色虹彩镀膜：随光标入射角实时变幻的薄膜干涉青/紫/金/粉斜边光晕
    DichroicOpal,
    /// 阳极陶瓷哑光：高纯度微粗糙度哑光漫反射 + 1px 精密阳极倒角高光
    CeramicMatte,
}

impl SurfaceMaterial {
    /// Public picker order in Forma UI and the HiFi player. The retired
    /// fluted renderer remains decodable for earlier SDK clients.
    pub const CHOICES: [Self; 5] = [
        Self::AtmosphericSmoke,
        Self::PrismLiquid,
        Self::DewFrost,
        Self::DichroicOpal,
        Self::CeramicMatte,
    ];

    /// All decodable finishes, including legacy values.
    pub const ALL: [Self; 6] = [
        Self::AtmosphericSmoke,
        Self::PrismLiquid,
        Self::FlutedRibbed,
        Self::DewFrost,
        Self::DichroicOpal,
        Self::CeramicMatte,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::AtmosphericSmoke => "atmospheric-smoke",
            Self::PrismLiquid => "prism-liquid",
            Self::FlutedRibbed => "fluted-ribbed",
            Self::DewFrost => "dew-frost",
            Self::DichroicOpal => "dichroic-opal",
            Self::CeramicMatte => "ceramic-matte",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|material| material.id() == id)
    }

    pub const fn name_zh(self) -> &'static str {
        match self {
            Self::AtmosphericSmoke => "雾霭烟熏",
            Self::PrismLiquid => "棱镜液态",
            Self::FlutedRibbed => "长虹棱纹",
            Self::DewFrost => "凝露微霜",
            Self::DichroicOpal => "虹彩镀膜",
            Self::CeramicMatte => "陶瓷哑光",
        }
    }

    pub const fn tagline_zh(self) -> &'static str {
        match self {
            Self::AtmosphericSmoke => "深透烟熏底 · 次表面柔光晕 · 1px 锐利棱边",
            Self::PrismLiquid => "连续透镜折射 · 细腻虹彩微光",
            Self::FlutedRibbed => "柱面竖向微透镜条纹 · 建筑级菲涅尔光韵",
            Self::DewFrost => "丝绒微晶散射 · 温润磨砂 · 细腻凝露微光",
            Self::DichroicOpal => "薄膜干涉镀膜 · 随光标入射角流转偏色",
            Self::CeramicMatte => "高纯度哑光漫反射 · 1px 阳极精密倒角",
        }
    }

    /// Physical baseline optical tokens for light or dark polarity.
    pub const fn tokens(self, light_theme: bool) -> SurfaceMaterialTokens {
        match (self, light_theme) {
            (Self::AtmosphericSmoke, false) => SurfaceMaterialTokens {
                body_rgb: 0x0d161d,
                body_alpha: 0.77,
                backdrop_tint_alpha: 0.53,
                refract_scale: 1.03,
                rim_lip: 4.5,
                bloom_colors: [0x2ec4d6, 0xd8a862],
                bloom_strength: 0.28,
                dispersion: 0.0,
                flute_count: 0,
                flute_contrast: 0.0,
                frost_grain: 0.25,
                iridescence: 0.0,
                rim_width: 1.0,
                rim_alpha: 0.46,
                shadow_strength: 0.72,
            },
            (Self::AtmosphericSmoke, true) => SurfaceMaterialTokens {
                body_rgb: 0xdbe4e8,
                body_alpha: 0.80,
                backdrop_tint_alpha: 0.46,
                refract_scale: 1.03,
                rim_lip: 4.5,
                bloom_colors: [0x36c7dc, 0xe8bc76],
                bloom_strength: 0.24,
                dispersion: 0.0,
                flute_count: 0,
                flute_contrast: 0.0,
                frost_grain: 0.20,
                iridescence: 0.0,
                rim_width: 1.0,
                rim_alpha: 0.62,
                shadow_strength: 0.62,
            },
            (Self::PrismLiquid, false) => SurfaceMaterialTokens {
                body_rgb: 0x101720,
                body_alpha: 0.69,
                backdrop_tint_alpha: 0.26,
                refract_scale: 1.132,
                rim_lip: 12.0,
                bloom_colors: [0x68d4ff, 0xf28cd4],
                bloom_strength: 0.14,
                dispersion: 0.85,
                flute_count: 0,
                flute_contrast: 0.0,
                frost_grain: 0.10,
                iridescence: 0.20,
                rim_width: 1.25,
                rim_alpha: 0.52,
                shadow_strength: 0.78,
            },
            (Self::PrismLiquid, true) => SurfaceMaterialTokens {
                body_rgb: 0xffffff,
                body_alpha: 0.70,
                backdrop_tint_alpha: 0.24,
                refract_scale: 1.132,
                rim_lip: 12.0,
                bloom_colors: [0x6fd8ff, 0xff9ad8],
                bloom_strength: 0.12,
                dispersion: 0.80,
                flute_count: 0,
                flute_contrast: 0.0,
                frost_grain: 0.08,
                iridescence: 0.18,
                rim_width: 1.25,
                rim_alpha: 0.82,
                shadow_strength: 0.68,
            },
            (Self::FlutedRibbed, false) => SurfaceMaterialTokens {
                body_rgb: 0x121820,
                body_alpha: 0.74,
                backdrop_tint_alpha: 0.34,
                refract_scale: 1.04,
                rim_lip: 4.0,
                bloom_colors: [0x88b4cc, 0x5c7e99],
                bloom_strength: 0.10,
                dispersion: 0.15,
                flute_count: 22,
                flute_contrast: 0.24,
                frost_grain: 0.18,
                iridescence: 0.0,
                rim_width: 1.1,
                rim_alpha: 0.42,
                shadow_strength: 0.70,
            },
            (Self::FlutedRibbed, true) => SurfaceMaterialTokens {
                body_rgb: 0xf7f9fb,
                body_alpha: 0.75,
                backdrop_tint_alpha: 0.30,
                refract_scale: 1.04,
                rim_lip: 4.0,
                bloom_colors: [0xb4d6e8, 0xd8e4ee],
                bloom_strength: 0.08,
                dispersion: 0.12,
                flute_count: 22,
                flute_contrast: 0.22,
                frost_grain: 0.14,
                iridescence: 0.0,
                rim_width: 1.1,
                rim_alpha: 0.72,
                shadow_strength: 0.60,
            },
            (Self::DewFrost, false) => SurfaceMaterialTokens {
                body_rgb: 0x151d24,
                body_alpha: 0.80,
                backdrop_tint_alpha: 0.48,
                refract_scale: 1.025,
                rim_lip: 3.5,
                bloom_colors: [0x86c8d8, 0x9ab8c9],
                bloom_strength: 0.14,
                dispersion: 0.0,
                flute_count: 0,
                flute_contrast: 0.0,
                frost_grain: 0.68,
                iridescence: 0.0,
                rim_width: 1.0,
                rim_alpha: 0.36,
                shadow_strength: 0.64,
            },
            (Self::DewFrost, true) => SurfaceMaterialTokens {
                body_rgb: 0xf8fafc,
                body_alpha: 0.81,
                backdrop_tint_alpha: 0.44,
                refract_scale: 1.025,
                rim_lip: 3.5,
                bloom_colors: [0xcce8f0, 0xe8f0f4],
                bloom_strength: 0.12,
                dispersion: 0.0,
                flute_count: 0,
                flute_contrast: 0.0,
                frost_grain: 0.56,
                iridescence: 0.0,
                rim_width: 1.0,
                rim_alpha: 0.74,
                shadow_strength: 0.56,
            },
            (Self::DichroicOpal, false) => SurfaceMaterialTokens {
                body_rgb: 0x131622,
                body_alpha: 0.72,
                backdrop_tint_alpha: 0.30,
                refract_scale: 1.06,
                rim_lip: 5.5,
                bloom_colors: [0x6ee7f5, 0xc084fc],
                bloom_strength: 0.22,
                dispersion: 0.55,
                flute_count: 0,
                flute_contrast: 0.0,
                frost_grain: 0.12,
                iridescence: 0.92,
                rim_width: 1.35,
                rim_alpha: 0.54,
                shadow_strength: 0.74,
            },
            (Self::DichroicOpal, true) => SurfaceMaterialTokens {
                body_rgb: 0xfbfaff,
                body_alpha: 0.73,
                backdrop_tint_alpha: 0.28,
                refract_scale: 1.06,
                rim_lip: 5.5,
                bloom_colors: [0x7ce8f8, 0xd8a8ff],
                bloom_strength: 0.18,
                dispersion: 0.50,
                flute_count: 0,
                flute_contrast: 0.0,
                frost_grain: 0.10,
                iridescence: 0.85,
                rim_width: 1.35,
                rim_alpha: 0.84,
                shadow_strength: 0.64,
            },
            (Self::CeramicMatte, false) => SurfaceMaterialTokens {
                body_rgb: 0x282b30,
                body_alpha: 0.98,
                backdrop_tint_alpha: 0.92,
                refract_scale: 1.0,
                rim_lip: 0.0,
                bloom_colors: [0x2a313c, 0x1c2129],
                bloom_strength: 0.0,
                dispersion: 0.0,
                flute_count: 0,
                flute_contrast: 0.0,
                frost_grain: 0.54,
                iridescence: 0.0,
                rim_width: 1.0,
                rim_alpha: 0.24,
                shadow_strength: 0.82,
            },
            (Self::CeramicMatte, true) => SurfaceMaterialTokens {
                body_rgb: 0xe8e4dc,
                body_alpha: 0.98,
                backdrop_tint_alpha: 0.94,
                refract_scale: 1.0,
                rim_lip: 0.0,
                bloom_colors: [0xffffff, 0xeae7df],
                bloom_strength: 0.0,
                dispersion: 0.0,
                flute_count: 0,
                flute_contrast: 0.0,
                frost_grain: 0.54,
                iridescence: 0.0,
                rim_width: 1.0,
                rim_alpha: 0.78,
                shadow_strength: 0.52,
            },
        }
    }
}

/// Physical parameters resolved for a `SurfaceMaterial`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceMaterialTokens {
    pub body_rgb: u32,
    /// Coverage over an unknown desktop. The live frame has a separate,
    /// lighter tint because its luminance can be measured while sampling.
    pub body_alpha: f32,
    pub backdrop_tint_alpha: f32,
    pub refract_scale: f32,
    /// Maximum refraction displacement at the long edge in logical pixels.
    pub rim_lip: f32,
    pub bloom_colors: [u32; 2],
    pub bloom_strength: f32,
    pub dispersion: f32,
    pub flute_count: u32,
    pub flute_contrast: f32,
    pub frost_grain: f32,
    pub iridescence: f32,
    pub rim_width: f32,
    pub rim_alpha: f32,
    pub shadow_strength: f32,
}

/// The face of a material sample keeps its finish while the socket moves
/// from a raised glass edge to a flush, then recessed edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplePose {
    pub depth: f32,
    pub hover: f32,
}

impl SamplePose {
    pub fn new(depth: f32, hover: f32) -> Self {
        let unit = |v: f32| if v.is_finite() { v.clamp(0., 1.) } else { 0. };
        Self { depth: unit(depth), hover: unit(hover) }
    }

    /// Fraction above the mounting plane. A latched cap is below zero height.
    pub fn exposure(self) -> f32 {
        let t = (1. - self.depth / 0.80).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }
}

/// Opt-in lens controls for surfaces which expose the background. Rim
/// reflection is independent of absorption, including at zero opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassOptics {
    pub refraction: f32,
    pub highlights: f32,
    /// Amount of sampled image needed at the centre and refracting edge.
    pub backdrop_mix: [f32; 2],
}

/// Caller-tunable overrides layered on top of a `SurfaceMaterial` baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceMaterialConfig {
    pub material: SurfaceMaterial,
    /// Multiplies base body translucency (`0.4..=1.6`, default `1.0`).
    pub opacity_scale: f32,
    /// Fixed coverage for unbacked floating windows, independent of the family.
    pub body_opacity: Option<f32>,
    /// Explicitly separate glass transmission, refraction and specular return.
    pub glass: Option<GlassOptics>,
    /// Multiplies subsurface bloom / chromatic dispersion / iridescence (`0.0..=2.0`, default `1.0`).
    pub optics_intensity: f32,
    /// Optional flute density override for `FlutedRibbed` (`8..=48`).
    pub flute_count_override: Option<u32>,
    /// Optional custom subsurface bloom color pair (e.g. album palette).
    pub bloom_override: Option<[u32; 2]>,
    /// False when the parent paints the shadow outside its content clip.
    pub show_shadow: bool,
    /// Keep the optical finish but lock its light source in place.
    pub reduced_motion: bool,
    /// Amount of text protection required by this surface. Zero preserves
    /// swatches and artwork. One is for lists, menus and settings.
    pub readability: f32,
    /// Some for a pressable sample, None for a freestanding sheet.
    pub sample: Option<SamplePose>,
}

impl Default for SurfaceMaterialConfig {
    fn default() -> Self {
        Self::new(SurfaceMaterial::AtmosphericSmoke)
    }
}

impl SurfaceMaterialConfig {
    pub const fn new(material: SurfaceMaterial) -> Self {
        Self {
            material,
            opacity_scale: 1.0,
            body_opacity: None,
            glass: None,
            optics_intensity: 1.0,
            flute_count_override: None,
            bloom_override: None,
            show_shadow: true,
            reduced_motion: false,
            readability: 0.,
            sample: None,
        }
    }

    pub const fn with_opacity_scale(mut self, scale: f32) -> Self {
        self.opacity_scale = scale;
        self
    }

    pub const fn with_body_opacity(mut self, alpha: f32) -> Self {
        self.body_opacity = Some(alpha);
        self
    }

    /// Use the same user-set absorption for a live desktop or a sampled
    /// background. Zero keeps the two optical interfaces but removes the tint.
    pub fn with_liquid_glass(mut self, opacity: f32, refraction: f32, highlights: f32) -> Self {
        if self.material == SurfaceMaterial::CeramicMatte {
            return self;
        }
        let level = |v: f32| if v.is_finite() { v.clamp(0., 2.) } else { 1. };
        self.body_opacity = Some(if opacity.is_finite() { opacity.clamp(0., 1.) } else { 0.25 });
        self.glass = Some(GlassOptics {
            refraction: level(refraction),
            highlights: level(highlights),
            backdrop_mix: [1.; 2],
        });
        self
    }

    /// Only sample the missing optical contribution if a camera-aligned
    /// wallpaper has already been painted under this glass.
    pub fn with_backdrop_mix(mut self, centre: f32, edge: f32) -> Self {
        if let Some(glass) = self.glass.as_mut() {
            glass.backdrop_mix = [centre, edge].map(|v| if v.is_finite() { v.clamp(0., 1.) } else { 1. });
        }
        self
    }

    pub const fn with_optics_intensity(mut self, intensity: f32) -> Self {
        self.optics_intensity = intensity;
        self
    }

    pub const fn with_flute_count(mut self, count: u32) -> Self {
        self.flute_count_override = Some(count);
        self
    }

    pub const fn with_bloom_colors(mut self, colors: [u32; 2]) -> Self {
        self.bloom_override = Some(colors);
        self
    }

    pub const fn without_shadow(mut self) -> Self {
        self.show_shadow = false;
        self
    }

    pub const fn with_reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    pub fn with_readability(mut self, weight: f32) -> Self {
        self.readability = if weight.is_finite() { weight.clamp(0., 1.) } else { 0. };
        self
    }

    pub fn with_sample(mut self, depth: f32, hover: f32) -> Self {
        self.sample = Some(SamplePose::new(depth, hover));
        self
    }

    /// Whether pointer motion can change this surface's appearance.
    pub fn tracks_pointer(self) -> bool {
        !self.reduced_motion
            && self.optics_intensity > 0.05
            && matches!(
                self.material,
                SurfaceMaterial::PrismLiquid | SurfaceMaterial::DichroicOpal
            )
    }

    /// Fade in protection between the mini player's default coverage and
    /// the search sheet's coverage.
    pub fn contrast_protection(self) -> f32 {
        if self.glass.is_some() {
            return 0.;
        }
        let (value, low, high) = match self.body_opacity {
            Some(alpha) => (alpha, 0.92, 0.96),
            None => (self.opacity_scale, 0.70, 0.95),
        };
        ((value - low) / (high - low)).clamp(0., 1.)
    }

    /// Interior coverage when there is no filtered backdrop behind the text.
    /// The compositor may show sharp glyphs from another window even through
    /// a very dense tint. Leave user opacity, swatches and the bevel alone.
    pub fn unbacked_content_alpha(self, body_alpha: f32) -> f32 {
        if self.body_opacity.is_some() || self.sample.is_some() {
            return body_alpha;
        }
        body_alpha + (1. - body_alpha) * self.readability * self.contrast_protection()
    }

    pub fn resolve(self, light_theme: bool) -> SurfaceMaterialTokens {
        let mut t = self.material.tokens(light_theme);
        if !self.show_shadow {
            t.shadow_strength = 0.0;
        }
        let op = self.opacity_scale.clamp(0.35, 1.65);
        let opt = self.optics_intensity.clamp(0.0, 2.0);
        t.body_alpha = self
            .body_opacity
            .unwrap_or(t.body_alpha * op)
            .clamp(0.08, 0.98);
        t.backdrop_tint_alpha = (t.backdrop_tint_alpha * op).clamp(0.06, 0.96);
        let reading = self.readability;
        if reading > 0. {
            // A floating window has an explicit user-owned opacity. A
            // normal sheet may raise its minimum when there is no frame.
            if self.body_opacity.is_none() {
                let minimum = if light_theme { 0.935 } else { 0.915 };
                t.body_alpha += (minimum - t.body_alpha).max(0.) * reading;
            }
            t.backdrop_tint_alpha += (0.67 - t.backdrop_tint_alpha).max(0.) * reading;
            if self.material == SurfaceMaterial::CeramicMatte {
                t.body_rgb = if light_theme { 0xf3f0eb } else { 0x222223 };
            }
            t.frost_grain *= 1. - 0.52 * reading;
        }
        t.bloom_strength = (t.bloom_strength * opt).clamp(0.0, 0.85);
        t.dispersion = (t.dispersion * opt).clamp(0.0, 1.5);
        t.iridescence = (t.iridescence * opt).clamp(0.0, 1.5);
        t.flute_contrast = (t.flute_contrast * opt).clamp(0.0, 0.65);
        if let Some(glass) = self.glass {
            // The compositor already carries the scene under the card. Do not
            // add a second readability floor, even for a completely clear lens.
            let opacity = self.body_opacity.unwrap_or(t.body_alpha).clamp(0., 1.);
            t.body_alpha = opacity;
            t.backdrop_tint_alpha = opacity;
            t.rim_lip *= glass.refraction;
            t.refract_scale = 1. + (t.refract_scale - 1.) * glass.refraction;
            t.rim_alpha = (t.rim_alpha * glass.highlights).min(1.);
        }
        if let Some(count) = self.flute_count_override {
            t.flute_count = count.clamp(6, 48);
        }
        if let Some(colors) = self.bloom_override {
            t.bloom_colors = colors;
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_contact_shadow_disappears_before_the_key_latches() {
        let config = SurfaceMaterialConfig::new(SurfaceMaterial::DichroicOpal);
        assert!(config.sample.is_none());
        assert_eq!(config.with_sample(f32::NAN, 5.).sample, Some(SamplePose { depth: 0., hover: 1. }));
        assert_eq!(config.with_sample(1.3, f32::INFINITY).sample, Some(SamplePose { depth: 1., hover: 0. }));
        let exposure = |t| SamplePose::new(t, 0.).exposure();
        assert_eq!(exposure(0.), 1.);
        assert_eq!(exposure(0.4), 0.5);
        for t in [0.8, crate::Porcelain::LATCH, 1.] {
            assert_eq!(exposure(t), 0.);
        }
    }

    #[test]
    fn all_six_materials_have_distinct_optical_signatures() {
        assert_eq!(SurfaceMaterial::ALL.len(), 6);
        let smoke = SurfaceMaterial::AtmosphericSmoke.tokens(false);
        let prism = SurfaceMaterial::PrismLiquid.tokens(false);
        let fluted = SurfaceMaterial::FlutedRibbed.tokens(false);
        let dew = SurfaceMaterial::DewFrost.tokens(false);
        let opal = SurfaceMaterial::DichroicOpal.tokens(false);
        let ceramic = SurfaceMaterial::CeramicMatte.tokens(false);

        assert!(smoke.bloom_strength > 0.2 && smoke.rim_width <= 1.0);
        assert!(prism.dispersion > 0.7 && prism.refract_scale > 1.07);
        assert!(fluted.flute_count >= 16 && fluted.flute_contrast > 0.15);
        assert!(dew.frost_grain > 0.5);
        assert!(opal.iridescence > 0.8);
        assert!(ceramic.body_alpha > 0.9 && ceramic.refract_scale == 1.0);
    }

    #[test]
    fn config_overrides_clamp_and_resolve_cleanly() {
        let resolved = SurfaceMaterialConfig::new(SurfaceMaterial::FlutedRibbed)
            .with_opacity_scale(1.2)
            .with_optics_intensity(1.5)
            .with_flute_count(32)
            .with_bloom_colors([0x112233, 0x445566])
            .resolve(true);
        assert_eq!(resolved.flute_count, 32);
        assert_eq!(resolved.bloom_colors, [0x112233, 0x445566]);
        assert!(
            resolved.flute_contrast > SurfaceMaterial::FlutedRibbed.tokens(true).flute_contrast
        );
    }

    #[test]
    fn unbacked_glass_reserves_text_contrast_without_hiding_the_desktop() {
        use forma_core::color::LinearRgba;

        // An unbacked layer cannot sample Windows' desktop. Test both worst
        // cases using the muted glass text colours from ControlPalette.
        for (light, ink, desktop) in [(true, 0x353d47, 0.), (false, 0xe5e9f2, 255.)] {
            let text = LinearRgba::from_srgb_hex(ink, 1.).luminance();
            for family in SurfaceMaterial::ALL {
                let config = SurfaceMaterialConfig::new(family);
                let t = config.resolve(light);
                let [r, g, b] = [16, 8, 0].map(|s| {
                    let channel = ((t.body_rgb >> s) & 255) as f32;
                    (desktop + (channel - desktop) * t.body_alpha).round() as u8
                });
                let bg = LinearRgba::from_srgb8(r, g, b, 255).luminance();
                let contrast = (bg.max(text) + 0.05) / (bg.min(text) + 0.05);
                assert!(
                    contrast >= 4.5,
                    "{family:?} light={light} contrast={contrast}"
                );
                if family != SurfaceMaterial::CeramicMatte {
                    assert!(t.body_alpha < 0.85);
                    assert!(t.backdrop_tint_alpha < t.body_alpha);
                }
                assert_eq!(
                    config.with_body_opacity(0.57).resolve(light).body_alpha,
                    0.57
                );
            }
        }
    }

    #[test]
    fn opaque_text_panels_keep_protection_without_overriding_window_opacity() {
        for material in SurfaceMaterial::ALL {
            let config = SurfaceMaterialConfig::new(material);
            for alpha in [0.96, 0.98] {
                let panel = config.with_body_opacity(alpha);
                assert_eq!(panel.contrast_protection(), 1.);
                assert_eq!(panel.resolve(true).body_alpha, alpha);
            }
            for alpha in [0.55, 0.70, 0.92] {
                let mini = config.with_body_opacity(alpha);
                assert_eq!(mini.contrast_protection(), 0.);
                assert_eq!(mini.resolve(false).body_alpha, alpha);
            }
            for scale in [0.45, 0.56] {
                assert_eq!(config.with_opacity_scale(scale).contrast_protection(), 0.);
            }
        }
    }

    #[test]
    fn only_active_prism_and_opal_respond_to_the_pointer() {
        for family in SurfaceMaterial::ALL {
            let cfg = SurfaceMaterialConfig::new(family);
            let reactive = matches!(
                family,
                SurfaceMaterial::PrismLiquid | SurfaceMaterial::DichroicOpal
            );
            assert_eq!(cfg.tracks_pointer(), reactive);
            let still = cfg.with_reduced_motion(true);
            assert!(!still.tracks_pointer());
            assert!(!cfg.with_optics_intensity(0.).tracks_pointer());
            assert_eq!(cfg.resolve(true), still.resolve(true));
            assert_eq!(cfg.resolve(false), still.resolve(false));
        }
    }

    #[test]
    fn text_panels_keep_the_users_window_opacity_and_retain_transmission() {
        for light in [false, true] {
            for family in SurfaceMaterial::ALL {
                let cfg = SurfaceMaterialConfig::new(family);
                let base = cfg.resolve(light);
                let reading = cfg.with_readability(1.);
                let t = reading.resolve(light);
                assert!(t.body_alpha >= base.body_alpha && t.body_alpha >= 0.91);
                assert!(t.backdrop_tint_alpha >= base.backdrop_tint_alpha);
                assert!(t.backdrop_tint_alpha < 1.);
                assert_eq!(t.iridescence, base.iridescence);
                for opacity in [0.55, 0.73, 0.96] {
                    assert_eq!(reading.with_body_opacity(opacity).resolve(light).body_alpha, opacity);
                }
                assert_eq!(cfg.with_readability(f32::NAN), cfg);
                assert_eq!(cfg.with_readability(2.), reading);
            }
        }
    }
}
