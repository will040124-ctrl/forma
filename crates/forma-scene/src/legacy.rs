//! Import the static wall and standard v1 scenes. Fixture lyrics belong to
//! the standalone viewer and are never used to replace a track's text.
use super::{format::*, *};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    #[serde(rename = "$schema")]
    schema: Option<String>,
    version: u32,
    name: String,
    performance: Option<String>,
    seed: Option<f32>,
    horizon: Horizon,
    floor: Floor,
    rig: Rig,
    tint: [f32; 3],
    cloud: f32,
    wind: f32,
    wet: f32,
    projections: Option<Projections>,
    blocks: Vec<Solid>,
    keys: Vec<LegacyKey>,
    #[serde(default, rename = "lyrics")]
    _lyrics: Vec<serde::de::IgnoredAny>,
    sequence: Option<serde::de::IgnoredAny>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyKey {
    at: f64,
    eye: [f32; 3],
    lens: f32,
    sun: [f32; 2],
    lift: f32,
    exposure: f32,
    #[serde(default)]
    ease: Ease,
}

pub(super) fn read(bytes: &[u8]) -> Result<Theme, String> {
    let v = decode::<Legacy>(bytes)?;
    let surface = match v.performance.as_deref() {
        None | Some("standard") => Surface::Space,
        Some("relief") => Surface::Wall,
        _ => return Err("旧版建筑组仅可在独立预览器中使用".into()),
    };
    if v.version != 1 || v.sequence.is_some() || v.keys.len() < 2 {
        return Err("仅支持标准场景和固定墙面，至少需要两个关键帧".into());
    }
    let duration = v.keys.last().unwrap().at;
    let keys = v
        .keys
        .into_iter()
        .map(|k| KeySpec {
            at: k.at,
            ease: k.ease,
            eye: Some(k.eye),
            lens: Some(k.lens),
            sun: Some(k.sun),
            lift: Some(k.lift),
            exposure: Some(k.exposure),
            tint: Some(v.tint),
            cloud: Some(v.cloud),
            wind: Some(v.wind),
            wet: Some(v.wet),
            ..Default::default()
        })
        .collect();
    let scene = SceneFile {
        director: Default::default(),
        version: 2,
        schema: v.schema,
        name: v.name,
        surface,
        duration,
        seed: v.seed.unwrap_or(0.),
        blocks: v.blocks,
        shots: vec![ShotSpec {
            horizon: v.horizon,
            floor: v.floor,
            rig: v.rig,
            keys,
            projections: v.projections.unwrap_or_default(),
            ..Default::default()
        }],
    };
    // The editor writes version 2 only. Keep all inherited values and omit
    // absent fields (in particular the first shot can have no transition).
    fn compact(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                fields.retain(|_, v| !v.is_null());
                fields.values_mut().for_each(compact);
            }
            serde_json::Value::Array(list) => list.iter_mut().for_each(compact),
            _ => {}
        }
    }
    let mut json = serde_json::to_value(&scene).map_err(|e| e.to_string())?;
    compact(&mut json);
    scene.compile(&serde_json::to_vec(&json).map_err(|e| e.to_string())?)
}
