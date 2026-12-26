use super::*;
use serde::de::DeserializeOwned;

#[derive(Deserialize)]
struct Header {
    version: u32,
}

pub(super) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes)
        .map_err(|e| format!("第 {} 行第 {} 列，{e}", e.line(), e.column()))
}
pub(super) fn parse(bytes: &[u8]) -> Result<Theme, String> {
    if bytes.len() > MAX_BYTES {
        return Err("单个主题最大 256 KiB".into());
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match decode::<Header>(bytes)?.version {
        1 => legacy::read(bytes),
        2 => decode::<SceneFile>(bytes)?.compile(bytes),
        _ => Err("主题版本不受支持，请使用版本 1 或 2".into()),
    }
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SceneFile {
    #[serde(rename = "$schema")]
    pub schema: Option<String>,
    pub version: u32,
    pub name: String,
    pub surface: Surface,
    pub duration: f64,
    #[serde(default)]
    pub director: director::Policy,
    #[serde(default)]
    pub seed: f32,
    #[serde(default)]
    pub blocks: Vec<Solid>,
    pub shots: Vec<ShotSpec>,
}
#[derive(Deserialize, serde::Serialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct ShotSpec {
    pub at: f64,
    pub surface: Option<Surface>,
    #[serde(default)]
    pub material: Material,
    #[serde(default)]
    pub horizon: Horizon,
    #[serde(default)]
    pub floor: Floor,
    #[serde(default)]
    pub rig: Rig,
    #[serde(default)]
    pub projections: Projections,
    pub ink: Option<Ink>,
    pub transition: Option<Transition>,
    pub keys: Vec<KeySpec>,
}
#[derive(Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Material {
    #[default]
    Concrete,
    Basalt,
    Copper,
    Ceramic,
}
#[derive(Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Horizon {
    #[default]
    City,
    Mountains,
}
#[derive(Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Floor {
    #[default]
    Stone,
    Ocean,
}
#[derive(Default, Deserialize, serde::Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Rig {
    #[default]
    None,
    Gate,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Solid {
    pub min: [f32; 3],
    pub max: [f32; 3],
    material: SolidKind,
    #[serde(default)]
    lift: bool,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum SolidKind {
    Slab = 1,
    Metal,
    Concrete,
    Rail,
    Basalt,
    Lamp,
}

#[derive(Deserialize, serde::Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub(super) struct Projections {
    clock: f32,
    flock: f32,
    train: f32,
    eclipse: f32,
    extinction: f32,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ink {
    finish: Finish,
    color: Option<[f32; 3]>,
    strength: Option<f32>,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Finish {
    Native,
    Ink,
    Glow,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Transition {
    kind: Effect,
    duration: f64,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Effect {
    Mix,
    Wipe,
    Iris,
}

#[derive(Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Ease {
    #[default]
    Smooth,
    Linear,
}

#[derive(Deserialize, serde::Serialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct KeySpec {
    pub at: f64,
    #[serde(default)]
    pub ease: Ease,
    pub eye: Option<[f32; 3]>,
    pub lens: Option<f32>,
    pub sun: Option<[f32; 2]>,
    pub lift: Option<f32>,
    pub exposure: Option<f32>,
    pub tint: Option<[f32; 3]>,
    pub cloud: Option<f32>,
    pub wind: Option<f32>,
    pub wet: Option<f32>,
    pub fog: Option<f32>,
    pub fog_color: Option<[f32; 3]>,
    pub dust: Option<f32>,
    pub softness: Option<f32>,
    pub reflection: Option<f32>,
    pub refraction: Option<f32>,
}

fn check<const N: usize>(field: &str, v: [f32; N], min: f32, max: f32) -> Result<[f32; N], String> {
    if v.into_iter().any(|x| !(min..=max).contains(&x)) {
        return Err(format!("{field} 需在 {min} 到 {max} 之间"));
    }
    Ok(v)
}

fn set(dst: &mut f32, field: &str, x: Option<f32>, lo: f32, hi: f32) -> Result<(), String> {
    if let Some(value) = x {
        *dst = check(field, [value], lo, hi)?[0];
    }
    Ok(())
}

impl KeySpec {
    fn apply(self, v: &mut Look) -> Result<Key, String> {
        if let Some(eye) = self.eye {
            if eye[1] <= 0.05 || (v.is_space() && eye[2] >= 23.9) {
                return Err("镜头须在地面之上，空间镜头的 z 需小于 23.9".into());
            }
            v.eye[..3].copy_from_slice(&check("eye", eye, -256., 256.)?);
        }
        if let Some(sun) = self.sun {
            v.sun[..2].copy_from_slice(&check("sun", sun, -1., 1.)?);
        }
        set(&mut v.eye[3], "lens", self.lens, 0.45, 2.5)?;
        set(&mut v.sun[2], "lift", self.lift, -60., 60.)?;
        set(&mut v.sun[3], "exposure", self.exposure, 0.03, 4.)?;
        v.grade[3] = v.sun[3];
        if let Some(rgb) = self.tint {
            v.grade[..3].copy_from_slice(&check("tint", rgb, 0., 4.)?);
        }
        if let Some(rgb) = self.fog_color {
            v.fog[..3].copy_from_slice(&check("fog_color", rgb, 0., 2.)?);
        }
        set(&mut v.weather[0], "cloud", self.cloud, 0., 1.)?;
        set(&mut v.weather[1], "wind", self.wind, 0., 4.)?;
        set(&mut v.weather[2], "wet", self.wet, 0., 1.)?;
        set(&mut v.fog[3], "fog", self.fog, 0., 1.)?;
        set(&mut v.optics[0], "softness", self.softness, 0.2, 3.)?;
        set(&mut v.optics[1], "reflection", self.reflection, 0., 2.)?;
        set(&mut v.optics[2], "refraction", self.refraction, 0., 2.)?;
        set(&mut v.optics[3], "dust", self.dust, 0., 3.)?;
        Ok(Key {
            at: self.at,
            linear: matches!(self.ease, Ease::Linear),
            value: *v,
        })
    }
}

impl SceneFile {
    pub(super) fn compile(self, source: &[u8]) -> Result<Theme, String> {
        if self.version != 2
            || self
                .schema
                .is_some_and(|p| p != "../theme.schema.json" && p != "forma-scene.schema.json")
        {
            return Err("主题标识无效。只支持本地格式说明".into());
        }
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
            return Err("主题名称需为 1 到 60 个可见字符".into());
        }
        if !(0.1..=900.).contains(&self.duration) {
            return Err("主题时长需在 0.1 到 900 秒之间".into());
        }
        check("seed", [self.seed], 0., 100.)?;
        check("director.strength", [self.director.strength], 0., 1.)?;
        if self.blocks.len() > MAX_BLOCKS {
            return Err("空间最多容纳 64 个构件".into());
        }
        let mut blocks = Vec::with_capacity(self.blocks.len());
        for b in self.blocks {
            let [x, y, z] = check("min", b.min, -256., 256.)?;
            let [r, s, t] = check("max", b.max, -256., 256.)?;
            if x >= r || y >= s || z >= t {
                return Err("构件的每一维都需满足 min < max".into());
            }
            blocks.push(Block {
                low: [x, y, z, b.material as u8 as f32],
                high: [r, s, t, u8::from(b.lift) as f32],
            });
        }
        if !(1..=MAX_SHOTS).contains(&self.shots.len()) || self.shots[0].at != 0. {
            return Err("需要 1 到 64 个镜头，第一个镜头从 0 秒开始".into());
        }
        let mut iter = self.shots.into_iter().peekable();
        let mut shots = Vec::new();
        let mut total = 0;
        while let Some(s) = iter.next() {
            let len = iter.peek().map_or(self.duration, |n| n.at) - s.at;
            let number = shots.len() + 1;
            if len + 1e-9 < 0.05 || s.at < 0. || !len.is_finite() {
                return Err(format!("镜头 {number} 至少持续 0.05 秒，请核对顺序"));
            }
            let surface = s.surface.unwrap_or(self.surface);
            if self.surface.glass() != surface.glass() {
                return Err("同一主题内不能混用雨窗和实体表面".into());
            }
            let (transition, effect) = if let Some(t) = s.transition {
                if shots.is_empty() || t.duration < 0.05 || t.duration > len {
                    return Err(format!(
                        "镜头 {number} 的转场须在新镜头内完成，首个镜头无需转场"
                    ));
                }
                (t.duration, t.kind as u8)
            } else {
                (0., 0)
            };
            let mut value = Look::default();
            value.weather[3] = self.seed;
            value.kind[0] = match surface {
                Surface::Wall => 0.,
                Surface::Space => 1.,
                Surface::Rain => 2.,
            };
            value.kind[1] = s.material as u8 as f32;
            if value.is_space() {
                value.flags = [
                    blocks.len() as f32,
                    u8::from(s.horizon == Horizon::Mountains) as f32,
                    u8::from(s.floor == Floor::Ocean) as f32,
                    u8::from(s.rig == Rig::Gate) as f32,
                ];
                value.kind[2] = 2.;
                value.optics[3] = 0.2;
            } else if surface == Surface::Wall {
                let p = s.projections;
                value.projections = check(
                    "projections",
                    [p.clock, p.flock, p.train, p.eclipse],
                    0.,
                    1.,
                )?;
                value.flags[0] = check("extinction", [p.extinction], 0., 1.)?[0];
            } else {
                value.optics[3] = 0.;
                value.sun = [-0.31, -0.57, 45.6, 1.];
                value.weather[..3].copy_from_slice(&[0.5, 1., 1.]);
            }
            if let Some(ink) = s.ink {
                value.kind[2] = ink.finish as u8 as f32;
                if let Some(color) = ink.color {
                    value.ink[..3].copy_from_slice(&check("ink.color", color, 0., 1.)?)
                }
                set(&mut value.ink[3], "ink.strength", ink.strength, 0.2, 2.)?;
            }
            total += s.keys.len();
            if total > MAX_KEYS || s.keys.is_empty() || s.keys[0].at != 0. {
                return Err(format!(
                    "镜头 {number} 的关键帧需从 0 秒开始，全部关键帧最多 256 个"
                ));
            }
            let mut keys = Vec::<Key>::new();
            for k in s.keys {
                if k.at > len + 1e-9 || keys.last().is_some_and(|prev| k.at - prev.at + 1e-9 < 0.05)
                {
                    return Err(format!("镜头 {number} 的关键帧超出镜头或间隔不足 0.05 秒"));
                }
                keys.push(
                    k.apply(&mut value)
                        .map_err(|e| format!("镜头 {number}，{e}"))?,
                );
            }
            shots.push(Shot {
                at: s.at,
                keys,
                transition,
                effect,
            });
        }
        Ok(Theme {
            name: name.to_owned(),
            surface: self.surface,
            duration: self.duration,
            blocks,
            shots,
            direction: self.director,
            source: source.into(),
        })
    }
}
