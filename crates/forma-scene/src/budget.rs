//! Preserve the final pixel grid, scale the simulation and material cache
//! separately. All limits are symmetric so portrait monitors work as well.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Quality {
    #[default]
    Auto,
    Eco,
    Balanced,
    High,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Budget {
    pub output: [u32; 2],
    pub material: [u32; 2],
    pub simulation: [u32; 2],
    pub period_ms: u32,
    pub detail: u8,
}
pub fn fit([w, h]: [u32; 2], edge: u32, pixels: u32) -> [u32; 2] {
    let (w, h) = (w.max(1), h.max(1));
    let scale = (edge as f64 / w.max(h) as f64)
        .min((pixels as f64 / (w as f64 * h as f64)).sqrt())
        .min(1.);
    [
        (w as f64 * scale).floor().max(1.) as u32,
        (h as f64 * scale).floor().max(1.) as u32,
    ]
}
impl Quality {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Eco, Self::Balanced, Self::High];
    pub fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Eco => "eco",
            Self::Balanced => "balanced",
            Self::High => "high",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|q| q.id() == s)
    }
    pub fn budget(self, size: [u32; 2], integrated: bool) -> Budget {
        let output = fit(size, 4096, 3840 * 2160);
        let selected = match self {
            Self::Auto if integrated => Self::Eco,
            Self::Auto => Self::Balanced,
            other => other,
        };
        let (material, simulation, period_ms, detail) = match selected {
            Self::Eco => (
                fit(output, 1600, 1600 * 1000),
                fit(output, 960, 960 * 720),
                40,
                0,
            ),
            Self::High => (output, fit(output, 2560, 2560 * 1600), 16, 2),
            _ => (
                fit(output, 2880, 2880 * 1800),
                fit(output, 1920, 1920 * 1200),
                28,
                1,
            ),
        };
        Budget {
            output,
            material,
            simulation,
            period_ms,
            detail,
        }
    }
}
