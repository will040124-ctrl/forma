//! Copy-on-write editor. Invalid edits never reach either the GPU or disk.
use super::{Theme, tr};
use forma_scene::{Look, MAX_BYTES};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

const HISTORY: usize = 28;
const EPS: f64 = 1e-6;
fn at(v: &Value) -> f64 {
    v["at"].as_f64().unwrap_or(0.)
}
fn round(t: f64) -> f64 {
    (t * 10000.).round() / 10000.
}

#[derive(Clone)]
struct Snapshot {
    theme: Arc<Theme>,
    cursor: f64,
    key_target: Option<(usize, usize)>,
}
pub(super) struct Project {
    pub theme: Arc<Theme>,
    pub doc: Value,
    pub cursor: f64,
    key_target: Option<(usize, usize)>,
    past: VecDeque<Snapshot>,
    future: Vec<Snapshot>,
    group: Option<(&'static str, Instant)>,
    saved: Arc<Theme>,
}

#[derive(Clone, Copy)]
pub(super) enum Op {
    Value(&'static str, f64),
    Type(&'static str, &'static str),
    Add,
    Delete,
    Split,
    DeleteShot,
    Undo,
    Redo,
}

fn capture(v: Look, when: f64) -> Value {
    // Freeze inherited values at the split, so the new shot doesn't reset
    // earlier settings when the preceding key is edited later.
    json!({"at":when,"eye":&v.eye[..3],"lens":v.eye[3],"sun":&v.sun[..2],
        "lift":v.sun[2],"exposure":v.sun[3],"tint":&v.grade[..3],
        "cloud":v.weather[0],"wind":v.weather[1],"wet":v.weather[2],
        "fog_color":&v.fog[..3],"fog":v.fog[3],"softness":v.optics[0],
        "reflection":v.optics[1],"refraction":v.optics[2],"dust":v.optics[3]})
}

impl Project {
    pub fn from_theme(theme: Arc<Theme>) -> Result<Self, String> {
        let doc = theme.document()?;
        Ok(Self {
            saved: theme.clone(),
            theme,
            doc,
            cursor: 0.,
            key_target: None,
            past: VecDeque::new(),
            future: vec![],
            group: None,
        })
    }
    pub fn dirty(&self) -> bool {
        !Arc::ptr_eq(&self.theme, &self.saved)
    }
    pub fn saved(&mut self) {
        self.saved = self.theme.clone();
        self.group = None;
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
    pub fn shots(&self) -> &[Value] {
        self.doc["shots"].as_array().unwrap()
    }
    pub fn shot(&self) -> usize {
        if let Some((i, _)) = self.key_target {
            return i;
        }
        self.shots()
            .partition_point(|v| at(v) <= self.cursor + EPS)
            .saturating_sub(1)
    }
    pub fn keys(&self) -> &[Value] {
        self.shots()[self.shot()]["keys"].as_array().unwrap()
    }
    pub fn position(&self) -> f64 {
        self.cursor - self.start()
    }
    pub fn start(&self) -> f64 {
        at(&self.shots()[self.shot()])
    }
    pub fn end(&self) -> f64 {
        self.shots()
            .get(self.shot() + 1)
            .map_or(self.theme.duration(), at)
    }
    pub fn key(&self) -> usize {
        if let Some((_, i)) = self.key_target {
            return i;
        }
        self.keys()
            .partition_point(|k| at(k) <= self.position() + EPS)
            .saturating_sub(1)
    }
    pub fn selected(&self) -> Look {
        self.theme.key_look(self.shot(), self.key()).unwrap()
    }
    // The outgoing end key and incoming first key may share an exact time.
    // Selection is always by identity. Scrubbing instead follows the play head.
    pub fn pick(&mut self, shot: usize, key: usize) {
        let Some(s) = self.shots().get(shot) else {
            return;
        };
        let Some(k) = s["keys"].get(key) else {
            return;
        };
        self.cursor = at(s) + at(k);
        self.key_target = Some((shot, key));
        self.group = None;
    }
    pub fn step_key(&mut self, forward: bool) {
        let (i, k) = (self.shot(), self.key());
        if forward {
            if k + 1 < self.keys().len() {
                self.pick(i, k + 1);
            } else if i + 1 < self.shots().len() {
                self.pick(i + 1, 0);
            } else {
                self.seek(self.theme.duration());
            }
        } else if self.cursor > self.key_time() + EPS {
            self.pick(i, k);
        } else if k > 0 {
            self.pick(i, k - 1);
        } else if i > 0 {
            let n = self.shots()[i - 1]["keys"].as_array().unwrap().len();
            self.pick(i - 1, n - 1);
        }
    }
    pub fn preview(&self) -> forma_scene::Frame {
        let mut frame = self.theme.sample(self.cursor, self.theme.duration(), false);
        if let Some((i, _)) = self.key_target
            && let Some(look) = self.theme.shot_look(i, self.position())
        {
            frame.from = look;
            frame.to = look;
            frame.mix[0] = 0.;
            frame.mix[1] = 0.;
        }
        frame
    }
    pub fn seek(&mut self, t: f64) {
        self.key_target = None;
        self.cursor = t.clamp(0., self.theme.duration());
        self.group = None;
    }
    pub fn insertable(&self) -> bool {
        self.keys()
            .iter()
            .all(|v| (at(v) - self.position()).abs() + EPS >= 0.05)
    }
    pub fn can_split(&self) -> bool {
        let at_cursor = self.position();
        let transition = self.shots()[self.shot()]["transition"]["duration"]
            .as_f64()
            .unwrap_or(0.);
        at_cursor >= transition
            && at_cursor >= 0.05
            && self.end() - self.cursor >= 0.05
            && self.keys().iter().all(|v| {
                let d = (at(v) - at_cursor).abs();
                d < EPS || d + EPS >= 0.05
            })
    }
    pub fn key_time(&self) -> f64 {
        self.start() + at(&self.keys()[self.key()])
    }
    pub fn span(&self) -> (f64, f64) {
        let idx = self.key();
        let min = if idx == 0 {
            0.
        } else {
            at(&self.keys()[idx - 1]) + 0.05
        };
        let end = self.end() - self.start();
        let max = self.keys().get(idx + 1).map_or(end, |k| at(k) - 0.05);
        (min, max.max(min))
    }
    fn snap(&self) -> Snapshot {
        Snapshot {
            theme: self.theme.clone(),
            cursor: self.cursor,
            key_target: self.key_target,
        }
    }
    fn restore(&mut self, s: Snapshot) -> Result<(), String> {
        self.doc = s.theme.document()?;
        self.theme = s.theme;
        self.cursor = s.cursor;
        self.key_target = s.key_target;
        self.group = None;
        Ok(())
    }
    pub fn edit(&mut self, op: Op) -> Result<(), String> {
        if matches!(op, Op::Undo | Op::Redo) {
            if matches!(op, Op::Undo) {
                if let Some(old) = self.past.pop_back() {
                    self.future.push(self.snap());
                    self.restore(old)?;
                }
            } else if let Some(new) = self.future.pop() {
                self.past.push_back(self.snap());
                self.restore(new)?;
            }
            return Ok(());
        }
        let shot = self.shot();
        let key = self.key();
        let local = self.position().max(0.);
        let mut cursor = self.cursor;
        let mut target = self.key_target;
        let mut doc = self.doc.clone();
        let spec = &mut doc["shots"][shot];
        let mut group = None;
        match op {
            Op::Value(field, x) => {
                let x = round(x);
                let look = self.selected();
                let key_spec = &mut spec["keys"][key];
                group = Some(field);
                match field {
                    "at" if key > 0 => {
                        let (a, b) = self.span();
                        let x = x.clamp(a, b);
                        key_spec["at"] = json!(x);
                        cursor = self.start() + x;
                        target = Some((shot, key));
                    }
                    "at" => return Ok(()),
                    "strength" => doc["director"]["strength"] = json!(x),
                    "seed" => doc["seed"] = json!(x),
                    "red" | "green" | "blue" => {
                        let mut ink = [look.ink[0], look.ink[1], look.ink[2]];
                        ink[match field {
                            "red" => 0,
                            "green" => 1,
                            _ => 2,
                        }] = x as f32;
                        match spec["ink"]["finish"].as_str() {
                            None if look.is_space() => spec["ink"]["finish"] = json!("glow"),
                            None | Some("native") => spec["ink"]["finish"] = json!("ink"),
                            _ => {}
                        }
                        spec["ink"]["color"] = json!(ink);
                    }
                    "fade" => {
                        let seconds = x.clamp(0.05, self.end() - self.start());
                        target = None;
                        cursor = self.start() + seconds * 0.5;
                        spec["transition"]["duration"] = json!(seconds)
                    }
                    "ink_power" => {
                        if spec["ink"].is_null() {
                            spec["ink"] =
                                json!({"finish":if look.is_space() {"glow"}else{"native"}});
                        }
                        spec["ink"]["strength"] = json!(x)
                    }
                    "clock" | "flock" | "train" | "eclipse" | "extinction" => {
                        spec["projections"][field] = json!(x)
                    }
                    _ => {
                        // Editing a key always previews that key, even if the
                        // pointer was halfway to its neighbour before the edit.
                        cursor = self.key_time();
                        target = Some((shot, key));
                        match field {
                            "warmth" => {
                                let v = x as f32;
                                key_spec["tint"] =
                                    json!([1. + 0.34 * v, 1. - 0.09 * v.abs(), 1. - 0.48 * v]);
                            }
                            "sun_x" | "sun_y" => {
                                let mut value = [look.sun[0], look.sun[1]];
                                value[usize::from(field == "sun_y")] = x as f32;
                                key_spec["sun"] = json!(value);
                            }
                            "eye_x" | "eye_y" | "eye_z" => {
                                let mut eye = [look.eye[0], look.eye[1], look.eye[2]];
                                eye[match field {
                                    "eye_x" => 0,
                                    "eye_y" => 1,
                                    _ => 2,
                                }] = x as f32;
                                key_spec["eye"] = json!(eye);
                            }
                            _ => key_spec[field] = json!(x),
                        }
                    }
                }
            }
            Op::Type(field, kind) => match field {
                "sync" => doc["director"]["sync"] = json!(kind == "on"),
                "ease" => spec["keys"][key]["ease"] = json!(kind),
                "transition" if shot == 0 => return Ok(()),
                "transition" if kind == "cut" => {
                    spec.as_object_mut().unwrap().remove("transition");
                    cursor = self.start();
                }
                "transition" => {
                    let d = spec["transition"]["duration"]
                        .as_f64()
                        .unwrap_or(1.4)
                        .min(self.end() - self.start());
                    spec["transition"] = json!({"kind":kind,"duration":d});
                    cursor = self.start() + d * 0.5;
                }
                "finish" => spec["ink"]["finish"] = json!(kind),
                _ => spec[field] = json!(kind),
            },
            Op::Add => {
                if !self.insertable() {
                    return Err(tr(
                        "与相邻关键帧至少相隔 0.05 秒",
                        "Keep keyframes at least 0.05 s apart.",
                    )
                    .into());
                }
                let value = self.theme.shot_look(shot, local).unwrap();
                let mut k = capture(value, local);
                if spec["keys"][key]["ease"] == "linear" {
                    k["ease"] = json!("linear");
                }
                spec["keys"].as_array_mut().unwrap().insert(key + 1, k);
            }
            Op::Delete => {
                if key == 0 {
                    return Ok(());
                }
                spec["keys"].as_array_mut().unwrap().remove(key);
                cursor = self.start() + at(&spec["keys"][key - 1]);
            }
            Op::Split => {
                if !self.can_split() {
                    return Err(tr(
                        "请避开已有转场和镜头边界",
                        "Move outside transitions and shot boundaries.",
                    )
                    .into());
                }
                let mut right = spec.clone();
                let value = self.theme.shot_look(shot, local).unwrap();
                let mut key0 = capture(value, 0.);
                if spec["keys"][key]["ease"] == "linear" {
                    key0["ease"] = json!("linear");
                }
                let mut rest = vec![key0];
                for next in self.keys().iter().filter(|k| at(k) > local + EPS) {
                    let mut next = next.clone();
                    next["at"] = json!(at(&next) - local);
                    rest.push(next);
                }
                let left = spec["keys"].as_array_mut().unwrap();
                left.retain(|v| at(v) < local - EPS);
                left.push(capture(value, local));
                right["at"] = json!(self.cursor);
                right["keys"] = Value::Array(rest);
                right.as_object_mut().unwrap().remove("transition");
                doc["shots"].as_array_mut().unwrap().insert(shot + 1, right);
            }
            Op::DeleteShot => {
                if shot == 0 {
                    return Ok(());
                }
                doc["shots"].as_array_mut().unwrap().remove(shot);
                cursor = at(&self.shots()[shot - 1]);
            }
            Op::Undo | Op::Redo => unreachable!(),
        }
        if self.doc == doc {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
        let compiled = Theme::parse(&bytes)?;
        let now = Instant::now();
        let merged = group.is_some_and(|g| {
            self.group
                .is_some_and(|(f, t)| g == f && t.elapsed() < Duration::from_millis(700))
        });
        if !merged {
            if self.past.len() >= HISTORY {
                self.past.pop_front();
            }
            self.past.push_back(self.snap());
        }
        self.group = group.map(|name| (name, now));
        self.future.clear();
        self.theme = Arc::new(compiled);
        self.doc = doc;
        self.key_target = match op {
            Op::Type("transition", _) | Op::Split | Op::DeleteShot => None,
            Op::Add => Some((shot, key + 1)),
            Op::Delete => Some((shot, key - 1)),
            _ => target,
        };
        self.cursor = cursor.clamp(0., self.theme.duration());
        Ok(())
    }
    pub fn export(&self, name: &str) -> Result<Vec<u8>, String> {
        let mut data = self.doc.clone();
        data["name"] = json!(name.trim());
        data["$schema"] = json!("forma-scene.schema.json");
        let mut bytes = serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_BYTES {
            bytes = serde_json::to_vec(&data).map_err(|e| e.to_string())?;
        }
        Theme::parse(&bytes)?;
        Ok(bytes)
    }
}
