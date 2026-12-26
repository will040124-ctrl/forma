//! A non-destructive visual editor. The preview has its own clock and native
//! surfaces, so editing never starts playback, performs a seek or saves a cue.
mod project;
mod ui;
use super::{AppState, Entry, StageBackdropMode, Theme, performance, tr};
use crate::lyric_backdrop::{Composition, StageBackdropCache, Writing};
use crate::lyrics_page::{LoadedLine, LoadedLyrics};
use forma_scene::director::{Cuts, Plan};
use forma_ui::{ControlPalette, TextInput};
use gpui::{AnyElement, Context, Entity, FocusHandle, KeyDownEvent, Window, prelude::*, px};
use project::{Op, Project};
use std::{
    cell::Cell,
    collections::HashMap,
    io::Write,
    path::Path,
    rc::Rc,
    sync::{Arc, Weak},
    time::Instant,
};

const RAIN: &[u8] = br#"{"version":2,"name":"Mist","surface":"rain","duration":40,
    "shots":[{"at":0,"keys":[{"at":0,"cloud":0.5,"wind":1,"wet":1},{"at":40}]}]}"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Light,
    Camera,
    Surface,
    Cut,
}
#[derive(Clone, Copy)]
enum Act {
    Edit(Op),
    Seek(f64),
    Pick(usize, usize),
    Play,
    Close,
    Discard,
    Keep,
    Save,
    Apply,
    Page(Page),
    Audition,
    Lyrics,
    Back,
    Forward,
}

pub(super) struct Studio {
    project: Project,
    name: Entity<TextInput>,
    last_name: String,
    saved_id: Option<String>,
    proof: Arc<LoadedLyrics>,
    origin: String,
    focus: FocusHandle,
    drag: HashMap<&'static str, Rc<Cell<bool>>>,
    page: Page,
    last_frame: Instant,
    playing: bool,
    audition: bool,
    lyrics: bool,
    saving: bool,
    discard: bool,
    notice: String,
    failure: bool,
    preview: StageBackdropCache,
    cuts: Cuts,
    plan: Weak<Plan>,
    theme: Weak<Theme>,
}

// When there is no song, proof the material with the theme title. The
// temporary inscription never enters a lyric file or the exported scene.
fn proof(name: &str) -> Arc<LoadedLyrics> {
    let text = name.trim().chars().take(60).collect::<String>();
    Arc::new(LoadedLyrics {
        word_timed: false,
        lines: vec![LoadedLine {
            text,
            start: 0.,
            end: 30.,
            ..Default::default()
        }],
    })
}
fn preview_length(state: &AppState, theme: &Theme) -> f64 {
    let duration = state.transport_duration();
    if duration.is_finite() && duration > 0. {
        duration
    } else {
        state
            .scenes
            .cache
            .data
            .as_deref()
            .map_or(theme.duration(), |plan| plan.duration)
    }
}
pub(super) fn write_copy(
    directory: &Path,
    bytes: &[u8],
    reserved: &[String],
    prefix: &'static str,
) -> Result<(String, Arc<Theme>), String> {
    let theme = Arc::new(Theme::parse(bytes)?);
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let count = std::fs::read_dir(directory)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && e.path()
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("json"))
                && !e
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(super::SCHEMA)
        })
        .take(super::LIMIT)
        .count();
    if count >= super::LIMIT {
        return Err(tr(
            "最多读取 32 个主题，请先整理主题目录。",
            "The folder holds 32 themes. Move an unused theme out first.",
        )
        .into());
    }
    let mut temp = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
    temp.write_all(bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    for serial in 1..=1000 {
        let name = format!("{prefix}-{serial:03}.json");
        // A file moved out since the last scan can still be active in memory.
        if reserved.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            continue;
        }
        match temp.persist_noclobber(directory.join(&name)) {
            Ok(_) => return Ok((name, theme)),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => temp = e.file,
            Err(e) => return Err(e.error.to_string()),
        }
    }
    Err(tr("未找到空闲文件名", "No free file name").into())
}

impl Studio {
    fn notice(&mut self, message: String, failure: bool) {
        self.failure = failure;
        self.notice = message;
    }
    fn run(&mut self, act: Act) {
        match act {
            Act::Play => {
                if !self.playing && self.project.cursor >= self.project.theme.duration() {
                    self.project.seek(0.);
                }
                self.playing = !self.playing;
                self.last_frame = Instant::now();
            }
            Act::Page(page) => self.page = page,
            Act::Keep => self.discard = false,
            Act::Lyrics => self.lyrics = !self.lyrics,
            Act::Audition => {
                self.audition = !self.audition;
                self.playing = false;
            }
            Act::Back | Act::Forward => {
                self.playing = false;
                self.audition = false;
                self.project.step_key(matches!(act, Act::Forward));
            }
            Act::Pick(shot, key) => {
                self.playing = false;
                self.audition = false;
                self.project.pick(shot, key);
            }
            Act::Seek(t) => {
                self.playing = false;
                self.project.seek(t);
            }
            Act::Edit(op) => {
                self.playing = false;
                self.audition = false;
                match self.project.edit(op) {
                    Ok(()) => self.notice(String::new(), false),
                    Err(e) => self.notice(local_error(e), true),
                }
            }
            _ => {}
        }
    }

    fn render_preview(
        &mut self,
        state: &AppState,
        size: (f32, f32),
        window: &mut Window,
    ) -> AnyElement {
        let now = Instant::now();
        let dt = now
            .saturating_duration_since(self.last_frame)
            .as_secs_f64()
            .min(0.1);
        self.last_frame = now;
        if state.reduced {
            self.playing = false;
            self.audition = false;
        }
        if self.audition && state.scenes.cache.data.is_none() {
            self.audition = false;
        }
        let length = preview_length(state, &self.project.theme);
        if self.playing && !self.discard && window.is_visible() {
            let scale = if self.audition {
                self.project.theme.duration() / length
            } else {
                1.
            };
            self.project.seek(self.project.cursor + dt * scale);
            if self.project.cursor >= self.project.theme.duration() {
                self.playing = false;
            }
            window.request_animation_frame();
        }
        let theme = &self.project.theme;
        let duration = theme.duration();
        let glass = theme.surface().glass();
        let mode = if glass {
            StageBackdropMode::NebbiaNight
        } else {
            StageBackdropMode::Relief
        };
        let pos = self.project.cursor;
        let song_at = pos / duration * length;
        let preview = if self.audition && !state.reduced {
            state.scenes.cache.data.as_ref().map(|plan| {
                if self.plan.as_ptr() != Arc::as_ptr(plan)
                    || self.theme.as_ptr() != Arc::as_ptr(theme)
                {
                    self.cuts = plan.cuts(theme);
                    self.theme = Arc::downgrade(theme);
                    self.plan = Arc::downgrade(plan);
                }
                performance::perform(
                    Some(theme),
                    plan,
                    &self.cuts,
                    state.scenes.prefs.director,
                    song_at,
                    length,
                )
            })
        } else {
            None
        };
        let song_text = state
            .lyric
            .as_ref()
            .map(|s| &s.lyrics)
            .filter(|l| !l.lines.is_empty());
        let use_proof = song_text.is_none();
        let lyrics = self.lyrics.then(|| song_text.unwrap_or(&self.proof));
        let time = if use_proof {
            2.
        } else {
            state.lyric_time_for_position(song_at)
        };
        let writing = if glass {
            lyrics.map(|l| Writing {
                lyrics: l.clone(),
                time,
                mode: if use_proof || state.reduced {
                    crate::lyric_ink::Reveal::Line
                } else {
                    state.writing.glass
                },
                scale: 1.,
            })
        } else {
            None
        };
        let seed = state.stage_song_id();
        let pane = &mut self.preview;
        pane.poll_worker(now, window);
        pane.step_time(
            Default::default(),
            self.playing && !self.discard,
            false,
            dt as f32,
        );
        // A still frame must show the exact cursor even with reduced motion.
        // Smooth play is opt-in only, disabled in reduced-motion mode.
        pane.configure_scene(
            preview.or_else(|| Some(self.project.preview())),
            Some(theme.clone()),
            state.scenes.prefs.quality,
            pos,
            duration,
            false,
        );
        #[cfg(windows)]
        if !glass {
            pane.relief.submit_scaled(
                lyrics,
                pos,
                if use_proof { 30. } else { length },
                time,
                if use_proof {
                    crate::lyric_ink::Reveal::Line
                } else {
                    state.writing.wall
                },
                state.reduced,
                1.,
            );
        }
        let result = pane.render_stage_element(
            mode,
            seed,
            Composition::from_seed(seed),
            [0x222831, 0x68717c, 0x957455],
            None,
            false,
            pos as f32,
            Default::default(),
            false,
            1.,
            px(14.),
            Some(size),
            writing,
            window,
        );
        if pane.step_transition(dt as f32, state.reduced, window) || pane.has_inflight_work() {
            window.request_animation_frame();
        }
        result
    }
}
fn local_error(reason: String) -> String {
    if crate::i18n::wide() {
        super::english_issue(&reason)
    } else {
        reason
    }
}

impl AppState {
    pub(crate) fn open_theme_studio(
        &mut self,
        glass: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.scenes.busy() {
            return;
        }
        let mode = if glass {
            StageBackdropMode::NebbiaNight
        } else {
            StageBackdropMode::Relief
        };
        let base = self.scenes.active(mode).cloned().unwrap_or_else(|| {
            Arc::new(if glass {
                Theme::parse(RAIN).expect("embedded rain timeline")
            } else {
                super::wall().clone()
            })
        });
        let origin = self
            .scenes
            .active_name(mode)
            .unwrap_or_else(|| {
                if glass {
                    tr("雾笺雨窗", "Mist")
                } else {
                    tr("末日留痕", "Afterglow")
                }
            })
            .to_string();
        let project = match Project::from_theme(base) {
            Ok(project) => project,
            Err(e) => {
                self.show_toast(local_error(e), self.palette().accent, cx);
                return;
            }
        };
        let mut n = 1;
        let last_name = loop {
            let mut name = origin.chars().take(54).collect::<String>();
            name.push_str(&format!(" · {n:02}"));
            if !self.scenes.entries.iter().any(|e| e.theme.name() == name) {
                break name;
            }
            n += 1;
        };
        let p = self.palette();
        let name = cx.new(|cx| {
            let mut input =
                TextInput::new("director:name".into(), tr("主题名称", "Theme name"), p, cx)
                    .width(224.);
            input.set_value(&last_name, cx);
            input
        });
        let focus = cx.focus_handle();
        self.close_control_center(cx);
        if self.search_open {
            self.close_search(cx);
        }
        self.hub_focus_pending = false;
        self.stage_backdrop.clear(window);
        focus.focus(window, cx);
        self.scenes.studio = Some(Box::new(Studio {
            project,
            name,
            proof: proof(&last_name),
            last_name,
            saved_id: None,
            origin,
            focus,
            drag: HashMap::new(),
            page: Page::Light,
            last_frame: Instant::now(),
            playing: false,
            audition: false,
            lyrics: true,
            saving: false,
            discard: false,
            notice: String::new(),
            failure: false,
            preview: Default::default(),
            cuts: Default::default(),
            plan: Weak::new(),
            theme: Weak::new(),
        }));
        cx.notify();
    }

    fn studio_act(&mut self, act: Act, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.scenes.studio.as_deref_mut() else {
            return;
        };
        if ed.saving
            || (ed.discard
                && !matches!(
                    act,
                    Act::Discard | Act::Keep | Act::Close | Act::Save | Act::Apply
                ))
        {
            return;
        }
        match act {
            Act::Close if ed.discard => ed.discard = false,
            Act::Close if ed.project.dirty() || ed.name.read(cx).value() != ed.last_name => {
                ed.discard = true;
                ed.playing = false;
                ed.focus.focus(w, cx);
            }
            Act::Close | Act::Discard => {
                ed.preview.clear(w);
                self.scenes.studio = None;
                if self.immersive.enabled {
                    self.immersive.stage_focus.focus(w, cx);
                } else {
                    self.hub_focus.focus(w, cx);
                }
            }
            Act::Save | Act::Apply => self.save_studio(matches!(act, Act::Apply), cx),
            other => ed.run(other),
        }
        cx.notify();
    }
    fn save_studio(&mut self, apply: bool, cx: &mut Context<Self>) {
        let Some(ed) = self.scenes.studio.as_deref_mut() else {
            return;
        };
        ed.discard = false;
        if self.scenes.loading || ed.saving {
            return;
        }
        if ed.name.read(cx).is_composing() {
            return;
        }
        let name = ed.name.read(cx).value().trim().to_string();
        if let Some(id) = ed.saved_id.clone().filter(|id| {
            !ed.project.dirty()
                && ed.last_name == name
                && self
                    .scenes
                    .entries
                    .iter()
                    .any(|entry| entry.id == *id && entry.theme.name() == name)
        }) {
            if apply {
                let glass = ed.project.theme.surface().glass();
                self.apply_studio_copy(glass, &id, cx);
            } else {
                ed.notice(
                    format!(
                        "{} · {}",
                        tr("已另存", "Copy saved"),
                        id.trim_start_matches("file/")
                    ),
                    false,
                );
            }
            return;
        }
        if self
            .scenes
            .entries
            .iter()
            .any(|entry| entry.theme.name() == name || entry.display_name() == name)
        {
            ed.notice(
                tr(
                    "这个名称已使用，请为副本换个名字。",
                    "Choose a different name for the copy.",
                )
                .into(),
                true,
            );
            return;
        }
        let bytes = match ed.project.export(&name) {
            Ok(b) => b,
            Err(e) => {
                ed.notice(local_error(e), true);
                return;
            }
        };
        let Some(path) = super::directory() else {
            ed.notice(
                tr("主题目录不可用", "Themes folder unavailable").into(),
                true,
            );
            return;
        };
        ed.playing = false;
        ed.saving = true;
        let reserved = self.scenes.reserved_names();
        let task = cx
            .background_executor()
            .spawn(async move { write_copy(&path, &bytes, &reserved, "studio") });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |state, cx| {
                let Some(ed) = state.scenes.studio.as_deref_mut() else {
                    return;
                };
                ed.saving = false;
                match result {
                    Ok((file, theme)) => {
                        if ed.name.read(cx).value().trim() == name {
                            ed.name.update(cx, |entry, cx| entry.set_value(&name, cx));
                        }
                        ed.last_name = name;
                        ed.project.saved();
                        let glass = theme.surface().glass();
                        let id = format!("file/{file}");
                        ed.saved_id = Some(id.clone());
                        ed.notice(format!("{} · {file}", tr("已另存", "Copy saved")), false);
                        state.scenes.entries.push(Entry {
                            id: id.clone(),
                            theme,
                        });
                        if apply {
                            state.apply_studio_copy(glass, &id, cx);
                        }
                    }
                    Err(e) => ed.notice(local_error(e), true),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn apply_studio_copy(&mut self, glass: bool, id: &str, cx: &mut Context<Self>) {
        let file = id.trim_start_matches("file/");
        self.choose_theme(glass, id, cx);
        if let Some(ed) = self.scenes.studio.as_mut() {
            if self.scenes.prefs.selected[usize::from(glass)] == id {
                ed.notice(
                    format!("{} · {file}", tr("已保存并应用", "Saved and applied")),
                    false,
                );
            } else {
                ed.notice(
                    tr(
                        "副本已保存，未能应用",
                        "Saved the copy but could not apply it.",
                    )
                    .into(),
                    true,
                );
            }
        }
    }
    pub(crate) fn studio_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ed) = self.scenes.studio.as_ref() else {
            return;
        };
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let input = ed.name.read(cx);
        let editing = input.focus_handle().is_focused(w);
        let op = match key {
            "escape" if !event.is_held && !input.is_composing() => Act::Close,
            "s" if mods.control && !event.is_held && !input.is_composing() => Act::Save,
            _ if editing => return,
            "z" if mods.control && !mods.shift => Act::Edit(Op::Undo),
            "y" if mods.control => Act::Edit(Op::Redo),
            "z" if mods.control && mods.shift => Act::Edit(Op::Redo),
            "space" if !event.is_held && !self.reduced && ed.focus.is_focused(w) => Act::Play,
            _ => return,
        };
        cx.stop_propagation();
        self.studio_act(op, w, cx);
    }
    pub(crate) fn render_theme_studio(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut ed = self.scenes.studio.take().expect("open scene editor");
        let result = ed.view(self, window, cx);
        self.scenes.studio = Some(ed);
        result
    }
}
