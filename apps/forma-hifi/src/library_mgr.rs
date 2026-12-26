//! Full in-app Hi-Fi music library management:
//! - Single-track and batch-album metadata + embedded cover editor
//! - Multi-folder library sources, ReplayGain/DR background analyzer, and lossless-first duplicate finder
//! - Local custom playlists, favorites, and `.m3u8` import/export dialogs
//! - Windows-native Explorer reveal & Recycle Bin helpers

use forma_ui::ControlFeedback as _;
use crate::i18n::text as t;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

use forma_library::{
    Cover, DuplicateGroup, LoudnessAnalysis, PlaylistStore, Track, TrackKey, TrackTagPatch,
};
use forma_ui::{
    Button, ButtonVariant, ControlPalette, Dialog, GlassSheet, GlassTier, Icon, IconKind,
    IconSource, RadiusScale, ReliefKind, ReliefMotion, SurfaceMaterial, TabLeading, Tabs,
    TabsVariant, TextInput,
};
use gpui::{
    div, prelude::*, px, rgb, rgba, AnyElement, ClickEvent, Context, ElementId, Entity,
    FontWeight, RenderImage, Window,
};

use crate::state::AppState;

mod review;

const PLAYLIST_PICKER_WIDTH: f32 = 420.;

fn playlist_name_width(metrics: forma_ui::ControlMetrics) -> f32 {
    // The dialog panel has a one-pixel border on both sides.
    PLAYLIST_PICKER_WIDTH - 2. * (metrics.card_padding + 1.)
}

fn color_alpha(hex: u32, alpha: u32) -> gpui::Rgba {
    rgba((hex << 8) | (alpha & 0xff))
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Reveals a file or directory in Windows Explorer (`explorer.exe /select,<path>`).
pub(crate) fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let normalized = path
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_string();
        let arg = if path.is_dir() {
            normalized
        } else {
            format!("/select,{normalized}")
        };
        std::process::Command::new("explorer.exe")
            .arg(arg)
            .spawn()
            .map_err(|e| crate::ui_format!("无法打开资源管理器: {e}", "Couldn’t open File Explorer. {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err(t("当前平台暂不支持定位文件", "Show in folder is unavailable on this platform").into())
    }
}

/// Safely moves a file to the Windows Recycle Bin (`SHFileOperationW` with `FOF_ALLOWUNDO`).
pub(crate) fn move_to_recycle_bin(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::{
            SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
            FO_DELETE, SHFILEOPSTRUCTW,
        };

        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        };
        let clean = abs.to_string_lossy().trim_start_matches(r"\\?\").to_string();
        let mut wide: Vec<u16> = std::ffi::OsStr::new(&clean).encode_wide().collect();
        wide.push(0);
        wide.push(0);

        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(wide.as_ptr()),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
            ..Default::default()
        };
        let code = unsafe { SHFileOperationW(&mut op) };
        if code != 0 || op.fAnyOperationsAborted.as_bool() {
            return Err(crate::ui_format!("移入回收站失败（错误码 {code}）", "Couldn’t move to Recycle Bin (error {code})"));
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::fs::remove_file(path).map_err(|e| crate::ui_format!("删除文件失败: {e}", "Couldn’t delete the file. {e}"))
    }
}

/// Retries moving a file to the Recycle Bin briefly when playback was just
/// stopped so the audio decoder thread has time to release its Windows handle.
pub(crate) fn move_to_recycle_bin_with_retry(
    path: &Path,
    wait_for_release: bool,
) -> Result<(), String> {
    if !wait_for_release {
        return move_to_recycle_bin(path);
    }
    std::thread::sleep(std::time::Duration::from_millis(30));
    let mut last_err = String::new();
    for attempt in 0..8 {
        match move_to_recycle_bin(path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e;
                if attempt + 1 < 8 {
                    std::thread::sleep(std::time::Duration::from_millis(35));
                }
            }
        }
    }
    Err(last_err)
}

pub(crate) struct TagEditorState {
    pub(crate) indices: Vec<usize>,
    pub(crate) batch: bool,
    pub(crate) header_title: String,
    pub(crate) file_summary: String,
    pub(crate) tech_summary: String,
    pub(crate) first_path: PathBuf,
    pub(crate) title_input: Entity<TextInput>,
    pub(crate) artist_input: Entity<TextInput>,
    pub(crate) album_input: Entity<TextInput>,
    pub(crate) album_artist_input: Entity<TextInput>,
    pub(crate) genre_input: Entity<TextInput>,
    pub(crate) track_no_input: Entity<TextInput>,
    pub(crate) disc_no_input: Entity<TextInput>,
    pub(crate) year_input: Entity<TextInput>,
    pub(crate) cover_bytes: Option<Vec<u8>>,
    pub(crate) cover_preview: Option<Arc<RenderImage>>,
    pub(crate) saving: bool,
    pub(crate) error: Option<String>,
}

pub(crate) enum LoudnessScanEvent {
    Progress {
        done: usize,
        total: usize,
        title: String,
    },
    TrackUpdated {
        path: PathBuf,
        cue_start: Option<f64>,
        rg_track_gain: f32,
        rg_track_peak: f32,
        rg_album_gain: Option<f32>,
        rg_album_peak: Option<f32>,
        dr: u8,
    },
    Finished {
        analyzed: usize,
        written: usize,
        failed: usize,
        cancelled: bool,
    },
}

pub(crate) struct LoudnessScanJob {
    pub(crate) done: usize,
    pub(crate) total: usize,
    pub(crate) current: String,
    pub(crate) cancelled: Arc<AtomicBool>,
    pub(crate) rx: mpsc::Receiver<LoudnessScanEvent>,
}

impl Drop for LoudnessScanJob {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LibraryToolsTab {
    Folders,
    Loudness,
    Duplicates,
    Metadata,
}

pub(crate) enum PlaylistPromptKind {
    Create { initial_track: Option<usize> },
    Rename { id: String },
}

pub(crate) struct PlaylistPromptState {
    pub(crate) kind: PlaylistPromptKind,
    pub(crate) input: Entity<TextInput>,
    pub(crate) error: Option<String>,
}

pub(crate) struct PlaylistPickerState {
    pub(crate) track_index: usize,
    pub(crate) track_title: String,
    pub(crate) quick_input: Entity<TextInput>,
}

pub(crate) struct DeleteConfirmState {
    pub(crate) indices: Vec<usize>,
    pub(crate) heading: String,
    pub(crate) detail: String,
    pub(crate) sample_paths: Vec<PathBuf>,
    pub(crate) has_cue: bool,
}

#[derive(Default)]
pub(crate) struct LibraryManagerUi {
    pub(crate) tag_editor: Option<TagEditorState>,
    pub(crate) tools_open: bool,
    pub(crate) tools_tab: LibraryToolsTab,
    pub(crate) duplicates: Vec<DuplicateGroup>,
    review: review::Review,
    pub(crate) loudness_job: Option<LoudnessScanJob>,
    pub(crate) playlist_prompt: Option<PlaylistPromptState>,
    pub(crate) playlist_picker: Option<PlaylistPickerState>,
    pub(crate) delete_confirm: Option<DeleteConfirmState>,
    pub(crate) pending_artwork_invalidation: bool,
}

impl Default for LibraryToolsTab {
    fn default() -> Self {
        Self::Folders
    }
}

impl LibraryManagerUi {
    fn close_tools(&mut self) {
        self.tools_open = false;
        self.review = Default::default();
    }

    pub(crate) fn has_open_modal(&self) -> bool {
        self.tag_editor.is_some()
            || self.tools_open
            || self.playlist_prompt.is_some()
            || self.playlist_picker.is_some()
            || self.delete_confirm.is_some()
    }
}

pub(crate) fn new_field(
    id: &'static str,
    placeholder: &str,
    initial: &str,
    width: f32,
    palette: ControlPalette,
    cx: &mut Context<AppState>,
) -> Entity<TextInput> {
    cx.new(|cx| {
        let mut input = TextInput::new(ElementId::Name(id.into()), placeholder, palette, cx)
            .width(width);
        if !initial.is_empty() {
            input.set_value(initial, cx);
        }
        input
    })
}

fn decode_preview_image(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let img = image::load_from_memory(bytes).ok()?;
    let thumb = img.thumbnail(200, 200).to_rgba8();
    let (width, height) = thumb.dimensions();
    let cover = Cover {
        width,
        height,
        rgba: thumb.into_raw().into(),
    };
    Some(crate::visual::cover_image(&cover))
}

impl AppState {
    pub(crate) fn has_library_modal_open(&self) -> bool {
        self.playlist_manager.is_some() || self.library_mgr.has_open_modal() || self.versions_open() || self.album_info_open() || self.maintenance_open()
    }

    pub(crate) fn close_library_modals(&mut self, cx: &mut Context<Self>) -> bool {
        if self.playlist_manager.is_some() { self.playlist_back(cx); return true; }
        if self.versions_open() { self.close_versions(cx); return true; }
        if self.album_info_open() { self.close_album_info(cx); return true; }
        if self.maintenance_open() { self.close_maintenance(cx); return true; }
        let mut closed = false;
        if self.library_mgr.delete_confirm.take().is_some() {
            closed = true;
        } else if self.library_mgr.playlist_prompt.take().is_some() {
            closed = true;
        } else if self.library_mgr.playlist_picker.take().is_some() {
            closed = true;
        } else if self.library_mgr.tag_editor.take().is_some() {
            closed = true;
        } else if self.library_mgr.tools_open {
            self.library_mgr.close_tools();
            closed = true;
        }
        if closed {
            cx.notify();
        }
        closed
    }

    pub(crate) fn poll_library_manager(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(job) = self.library_mgr.loudness_job.as_mut() else {
            return false;
        };
        let mut events = Vec::new();
        while let Ok(evt) = job.rx.try_recv() {
            events.push(evt);
        }
        if events.is_empty() {
            return true;
        }
        let mut finished: Option<(usize, usize, usize, bool)> = None;
        for evt in events {
            match evt {
                LoudnessScanEvent::Progress { done, total, title } => {
                    if let Some(job) = self.library_mgr.loudness_job.as_mut() {
                        job.done = done;
                        job.total = total;
                        job.current = title;
                    }
                }
                LoudnessScanEvent::TrackUpdated {
                    path,
                    cue_start,
                    rg_track_gain,
                    rg_track_peak,
                    rg_album_gain,
                    rg_album_peak,
                    dr,
                } => {
                    if let Some(idx) = self.find_local_track(&path, cue_start)
                        && let Some(track) = self.tracks.get_mut(idx)
                    {
                        track.rg_track_gain = Some(rg_track_gain);
                        track.rg_track_peak = Some(rg_track_peak);
                        if rg_album_gain.is_some() {
                            track.rg_album_gain = rg_album_gain;
                        }
                        if rg_album_peak.is_some() {
                            track.rg_album_peak = rg_album_peak;
                        }
                        if dr > 0 {
                            track.dr = Some(dr);
                        }
                        if self.selected == Some(idx) {
                            let rg = track.replay_gain();
                            self.engine.command(forma_audio::Command::SetTrackReplayGain(rg));
                        }
                    }
                }
                LoudnessScanEvent::Finished {
                    analyzed,
                    written,
                    failed,
                    cancelled,
                } => {
                    finished = Some((analyzed, written, failed, cancelled));
                }
            }
        }
        if let Some((analyzed, written, failed, cancelled)) = finished {
            self.library_mgr.loudness_job = None;
            let msg = if cancelled {
                crate::ui_format!("已取消响度扫描（已完成 {written}/{analyzed} 首）", "Loudness scan canceled · {written}/{analyzed} saved")
            } else if failed > 0 {
                crate::ui_format!("响度与 DR 扫描完成：{written} 首已写回，{failed} 首跳过", "Loudness and DR scan complete · {written} saved, {failed} skipped")
            } else {
                crate::ui_format!("响度与 DR 扫描完成：已写入 {written} 首标签", "Loudness and DR scan complete · {written} saved")
            };
            let accent = if cancelled {
                self.palette().text_muted
            } else if failed > 0 {
                0xe59f24
            } else {
                0x2fb36d
            };
            self.show_toast(msg, accent, cx);
            return false;
        }
        cx.notify();
        true
    }

    pub(crate) fn open_library_tools(&mut self, tab: LibraryToolsTab, cx: &mut Context<Self>) {
        self.library_mgr.tools_open = true;
        self.library_mgr.tools_tab = tab;
        if tab == LibraryToolsTab::Duplicates {
            self.library_mgr.duplicates = forma_library::find_duplicates(&self.tracks);
        }
        cx.notify();
    }

    pub(crate) fn refresh_duplicates(&mut self, cx: &mut Context<Self>) {
        self.library_mgr.duplicates = forma_library::find_duplicates(&self.tracks);
        cx.notify();
    }

    pub(crate) fn start_loudness_scan(
        &mut self,
        indices: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        if self.library_mgr.loudness_job.is_some() {
            self.show_toast(t("响度扫描正在进行中", "A loudness scan is already running"), 0xe59f24, cx);
            return;
        }
        let targets: Vec<Track> = indices
            .into_iter()
            .filter_map(|idx| self.tracks.get(idx).cloned())
            .filter(|t| !forma_library::is_ncm(&t.path))
            .collect();
        if targets.is_empty() {
            self.show_toast(t("没有需要分析的曲目", "No tracks need analysis"), self.palette().text_muted, cx);
            return;
        }
        let total = targets.len();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_worker = cancelled.clone();
        let (tx, rx) = mpsc::channel();
        self.library_mgr.loudness_job = Some(LoudnessScanJob {
            done: 0,
            total,
            current: targets[0].title.clone(),
            cancelled,
            rx,
        });
        std::thread::spawn(move || {
            // Group by album directory + album title so album ReplayGain is accurate.
            let mut groups: BTreeMap<(String, String), Vec<Track>> = BTreeMap::new();
            for t in targets {
                let dir_key = t
                    .path
                    .parent()
                    .map(|p| p.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let alb_key = t.album.trim().to_lowercase();
                groups.entry((dir_key, alb_key)).or_default().push(t);
            }

            let mut done = 0usize;
            let mut analyzed = 0usize;
            let mut written = 0usize;
            let mut failed = 0usize;

            for (_key, album_tracks) in groups {
                if cancel_worker.load(Ordering::Relaxed) {
                    break;
                }
                let mut results: Vec<(Track, LoudnessAnalysis)> = Vec::new();
                for track in album_tracks {
                    if cancel_worker.load(Ordering::Relaxed) {
                        break;
                    }
                    let _ = tx.send(LoudnessScanEvent::Progress {
                        done,
                        total,
                        title: track.title.clone(),
                    });
                    match forma_library::analyze_track_loudness(&track.path, &cancel_worker) {
                        Ok(res) => {
                            analyzed += 1;
                            results.push((track, res));
                        }
                        Err(_) => {
                            if !cancel_worker.load(Ordering::Relaxed) {
                                failed += 1;
                            }
                        }
                    }
                    done += 1;
                }
                if cancel_worker.load(Ordering::Relaxed) {
                    break;
                }
                let album_rg = if results.len() > 1 {
                    let slice: Vec<LoudnessAnalysis> = results.iter().map(|(_, r)| *r).collect();
                    forma_library::compute_album_gain(&slice)
                } else {
                    None
                };
                for (track, res) in results {
                    let (alb_gain, alb_peak) = album_rg
                        .map(|(g, p)| (Some(g), Some(p)))
                        .unwrap_or((None, None));
                    // CUE virtual tracks share one audio file; only write container tags for standalone files.
                    let write_ok = if track.cue_start.is_none() {
                        forma_library::write_track_tags(
                            &track.path,
                            &TrackTagPatch {
                                rg_track_gain: Some(res.track_gain_db),
                                rg_track_peak: Some(res.sample_peak),
                                rg_album_gain: alb_gain,
                                rg_album_peak: alb_peak,
                                dr: Some(res.dr),
                                ..Default::default()
                            },
                        )
                        .is_ok()
                    } else {
                        true
                    };
                    if write_ok {
                        written += 1;
                    } else {
                        failed += 1;
                    }
                    let _ = tx.send(LoudnessScanEvent::TrackUpdated {
                        path: track.path,
                        cue_start: track.cue_start,
                        rg_track_gain: res.track_gain_db,
                        rg_track_peak: res.sample_peak,
                        rg_album_gain: alb_gain,
                        rg_album_peak: alb_peak,
                        dr: res.dr,
                    });
                }
            }
            let _ = tx.send(LoudnessScanEvent::Finished {
                analyzed,
                written,
                failed,
                cancelled: cancel_worker.load(Ordering::Relaxed),
            });
        });
        self.show_toast(crate::ui_format!("开始分析 {total} 首曲目的响度与动态范围", "Analyzing loudness and dynamic range · {total} in queue"), 0x2fb36d, cx);
    }

    pub(crate) fn cancel_loudness_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.library_mgr.loudness_job {
            job.cancelled.store(true, Ordering::Relaxed);
            cx.notify();
        }
    }

    pub(crate) fn open_tag_editor_for_track(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(track) = self.tracks.get(index).cloned() else {
            return;
        };
        let palette = self.palette();
        let half_w = 236.0;
        let full_w = 486.0;
        let title_input = new_field("tag:title", t("曲目标题", "Track title"), &track.title, full_w, palette, cx);
        let artist_input = new_field("tag:artist", t("艺术家", "Artist"), &track.artist, half_w, palette, cx);
        let album_input = new_field("tag:album", t("专辑名称", "Album title"), &track.album, half_w, palette, cx);
        let album_artist_input = new_field(
            "tag:album-artist",
            t("专辑艺术家（可选）", "Album artist (optional)"),
            track.album_artist.as_deref().unwrap_or(""),
            half_w,
            palette,
            cx,
        );
        let genre_input = new_field(
            "tag:genre",
            t("流派（如 Jazz / Classical）", "Genre, e.g. Jazz or Classical"),
            track.genre.as_deref().unwrap_or(""),
            half_w,
            palette,
            cx,
        );
        let track_no_input = new_field(
            "tag:track-no",
            t("音轨号", "Track number"),
            &if track.track_no > 0 {
                track.track_no.to_string()
            } else {
                String::new()
            },
            152.0,
            palette,
            cx,
        );
        let disc_no_input = new_field(
            "tag:disc-no",
            t("碟号", "Disc number"),
            &if track.disc_no > 0 {
                track.disc_no.to_string()
            } else {
                String::new()
            },
            152.0,
            palette,
            cx,
        );
        let year_str = track
            .published
            .and_then(crate::hub::release_year)
            .map(|y| y.to_string())
            .unwrap_or_default();
        let year_input = new_field("tag:year", t("年份（如 2025）", "Year, e.g. 2025"), &year_str, 152.0, palette, cx);
        let cover_preview = self.cover_of(index);
        let mut tech = vec![crate::hub::track_spec_tag(&track)];
        if let Some(g) = track.rg_track_gain {
            tech.push(format!("RG {g:+.2} dB"));
        }
        if let Some(dr) = track.dr {
            tech.push(format!("DR{dr}"));
        }
        let file_summary = track.path.display().to_string();
        self.library_mgr.tag_editor = Some(TagEditorState {
            indices: vec![index],
            batch: false,
            header_title: t("编辑曲目标签与封面", "Edit tags and artwork").into(),
            file_summary,
            tech_summary: tech.join(" · "),
            first_path: track.path,
            title_input,
            artist_input,
            album_input,
            album_artist_input,
            genre_input,
            track_no_input,
            disc_no_input,
            year_input,
            cover_bytes: None,
            cover_preview,
            saving: false,
            error: None,
        });
        cx.notify();
    }

    pub(crate) fn open_tag_editor_for_album(
        &mut self,
        indices: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        if indices.len() <= 1 {
            if let Some(&first) = indices.first() {
                self.open_tag_editor_for_track(first, cx);
            }
            return;
        }
        let tracks: Vec<Track> = indices
            .iter()
            .filter_map(|&i| self.tracks.get(i).cloned())
            .collect();
        if tracks.is_empty() {
            return;
        }
        let first = &tracks[0];
        let common_str = |f: fn(&Track) -> &str| -> String {
            let v = f(first);
            if tracks.iter().all(|t| f(t) == v) {
                v.to_string()
            } else {
                String::new()
            }
        };
        let palette = self.palette();
        let half_w = 236.0;
        let title_input = new_field("tag:title", t("批量模式保留各自标题", "Each track keeps its title"), "", 486.0, palette, cx);
        let artist_input = new_field(
            "tag:artist",
            t("留空保留各曲原艺术家", "Leave blank to keep each artist"),
            &common_str(|t| t.artist.as_str()),
            half_w,
            palette,
            cx,
        );
        let album_input = new_field(
            "tag:album",
            t("批量设置专辑名称", "Set album for all tracks"),
            &common_str(|t| t.album.as_str()),
            half_w,
            palette,
            cx,
        );
        let album_artist_init = first.album_artist.as_deref().unwrap_or("");
        let album_artist_same = tracks
            .iter()
            .all(|t| t.album_artist.as_deref().unwrap_or("") == album_artist_init);
        let album_artist_input = new_field(
            "tag:album-artist",
            t("专辑艺术家", "Album artist"),
            if album_artist_same { album_artist_init } else { "" },
            half_w,
            palette,
            cx,
        );
        let genre_init = first.genre.as_deref().unwrap_or("");
        let genre_same = tracks
            .iter()
            .all(|t| t.genre.as_deref().unwrap_or("") == genre_init);
        let genre_input = new_field(
            "tag:genre",
            t("流派", "Genre"),
            if genre_same { genre_init } else { "" },
            half_w,
            palette,
            cx,
        );
        let track_no_input = new_field("tag:track-no", t("保留原音轨号", "Keep track number"), "", 152.0, palette, cx);
        let disc_no_input = new_field("tag:disc-no", t("留空保留碟号", "Keep disc number"), "", 152.0, palette, cx);
        let year_input = new_field("tag:year", t("年份（如 2025）", "Year, e.g. 2025"), "", 152.0, palette, cx);
        let cover_preview = self.album_cover_of(&indices);
        let dir_label = first
            .path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| first.path.display().to_string());
        self.library_mgr.tag_editor = Some(TagEditorState {
            indices: indices.clone(),
            batch: true,
            header_title: crate::ui_format!("批量编辑专辑标签（{} 首）", "Edit album tags · {} selected", tracks.len()),
            file_summary: dir_label,
            tech_summary: t("仅写入非空字段与新选择的封面，留空字段保持原值", "Only filled fields and newly selected artwork will be saved.").into(),
            first_path: first.path.clone(),
            title_input,
            artist_input,
            album_input,
            album_artist_input,
            genre_input,
            track_no_input,
            disc_no_input,
            year_input,
            cover_bytes: None,
            cover_preview,
            saving: false,
            error: None,
        });
        cx.notify();
    }

    pub(crate) fn pick_tag_editor_cover(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("选择嵌入封面图片（JPG / PNG / WebP）", "Choose artwork to embed (JPG, PNG or WebP)").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
                && let Ok(bytes) = std::fs::read(&path)
            {
                let preview = decode_preview_image(&bytes);
                let _ = this.update(cx, |state, cx| {
                    if let Some(editor) = state.library_mgr.tag_editor.as_mut() {
                        if let Some(img) = preview {
                            editor.cover_bytes = Some(bytes);
                            editor.cover_preview = Some(img);
                            editor.error = None;
                        } else {
                            editor.error = Some(t("无法解析所选图片，请选择 JPG / PNG / WebP", "Can’t read this image. Choose a JPG, PNG or WebP.").into());
                        }
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn save_tag_editor(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.library_mgr.tag_editor.as_mut() else {
            return;
        };
        if editor.saving {
            return;
        }
        let batch = editor.batch;
        let indices = editor.indices.clone();
        let read_trimmed = |e: &Entity<TextInput>, cx: &Context<Self>| {
            e.read(cx).value().trim().to_string()
        };
        let title_v = read_trimmed(&editor.title_input, cx);
        let artist_v = read_trimmed(&editor.artist_input, cx);
        let album_v = read_trimmed(&editor.album_input, cx);
        let album_artist_v = read_trimmed(&editor.album_artist_input, cx);
        let genre_v = read_trimmed(&editor.genre_input, cx);
        let track_no_raw = read_trimmed(&editor.track_no_input, cx);
        let disc_no_raw = read_trimmed(&editor.disc_no_input, cx);
        let year_raw = read_trimmed(&editor.year_input, cx);

        let parse_opt_u32 = |raw: &str, name: &str| -> Result<Option<u32>, String> {
            if raw.is_empty() {
                Ok(None)
            } else {
                raw.parse::<u32>()
                    .map(Some)
                    .map_err(|_| crate::ui_format!("{name}必须是有效数字", "{name} must be a valid number"))
            }
        };
        let track_no = match parse_opt_u32(&track_no_raw, t("音轨号", "Track number")) {
            Ok(v) => v,
            Err(e) => {
                editor.error = Some(e);
                cx.notify();
                return;
            }
        };
        let disc_no = match parse_opt_u32(&disc_no_raw, t("碟号", "Disc number")) {
            Ok(v) => v,
            Err(e) => {
                editor.error = Some(e);
                cx.notify();
                return;
            }
        };
        let year = match parse_opt_u32(&year_raw, t("年份", "Year")) {
            Ok(v) => v,
            Err(e) => {
                editor.error = Some(e);
                cx.notify();
                return;
            }
        };

        let patch = TrackTagPatch {
            title: (!batch && !title_v.is_empty()).then_some(title_v),
            artist: (!artist_v.is_empty()).then_some(artist_v),
            album: (!album_v.is_empty()).then_some(album_v),
            album_artist: if batch {
                (!album_artist_v.is_empty()).then_some(album_artist_v)
            } else {
                Some(album_artist_v)
            },
            genre: if batch {
                (!genre_v.is_empty()).then_some(genre_v)
            } else {
                Some(genre_v)
            },
            track_no: if batch { None } else { track_no },
            disc_no,
            year,
            cover_bytes: editor.cover_bytes.clone(),
            ..Default::default()
        };

        if patch.is_empty() {
            self.library_mgr.tag_editor = None;
            cx.notify();
            return;
        }

        let paths: Vec<PathBuf> = indices
            .iter()
            .filter_map(|&i| self.tracks.get(i).map(|t| t.path.clone()))
            .collect();
        if paths.is_empty() {
            self.library_mgr.tag_editor = None;
            cx.notify();
            return;
        }

        editor.saving = true;
        editor.error = None;
        let cover_changed = patch.cover_bytes.is_some();
        let patch_for_write = patch.clone();
        let write_task = cx.background_executor().spawn(async move {
            if paths.len() == 1 {
                forma_library::write_track_tags(&paths[0], &patch_for_write)
                    .map(|()| (1usize, Vec::new()))
            } else {
                let (ok, errs) = forma_library::batch_write_album_tags(&paths, &patch_for_write);
                if ok == 0 && !errs.is_empty() {
                    Err(errs[0].1.clone())
                } else {
                    Ok((ok, errs))
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let result = write_task.await;
            let _ = this.update(cx, |state, cx| match result {
                Ok((ok, errs)) => {
                    state.apply_tag_patch_in_memory(&indices, &patch);
                    if cover_changed {
                        state.library_mgr.pending_artwork_invalidation = true;
                    }
                    state.library_mgr.tag_editor = None;
                    let msg = if errs.is_empty() {
                        if ok > 1 {
                            crate::ui_format!("已批量写入 {ok} 首曲目标签", "Updated tags · {ok} saved")
                        } else {
                            t("已写入音频标签与封面", "Tags and artwork saved").into()
                        }
                    } else {
                        crate::ui_format!("已写入 {ok} 首，{} 首写入失败", "{ok} saved · {} failed", errs.len())
                    };
                    state.show_toast(msg, 0x2fb36d, cx);
                }
                Err(err) => {
                    if let Some(editor) = state.library_mgr.tag_editor.as_mut() {
                        editor.saving = false;
                        editor.error = Some(err);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn apply_tag_patch_in_memory(&mut self, indices: &[usize], patch: &TrackTagPatch) {
        for &idx in indices {
            let Some(track) = self.tracks.get_mut(idx) else {
                continue;
            };
            if let Some(t) = patch.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                track.title = t.to_string();
            }
            if let Some(a) = patch.artist.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                track.artist = a.to_string();
            }
            if let Some(al) = patch.album.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                track.album = al.to_string();
            }
            if let Some(aa) = patch.album_artist.as_deref().map(str::trim) {
                track.album_artist = (!aa.is_empty()).then(|| aa.to_string());
            }
            if let Some(g) = patch.genre.as_deref().map(str::trim) {
                track.genre = (!g.is_empty()).then(|| g.to_string());
            }
            if let Some(no) = patch.track_no {
                track.track_no = no;
            }
            if let Some(disc) = patch.disc_no {
                track.disc_no = disc;
            }
        }
        // Tag edits leave both track indices and their decoded audio intact.
        self.refresh_local_metadata();
    }

    pub(crate) fn request_delete_tracks(
        &mut self,
        indices: Vec<usize>,
        heading: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        let tracks: Vec<Track> = indices
            .iter()
            .filter_map(|&i| self.tracks.get(i).cloned())
            .collect();
        if tracks.is_empty() {
            return;
        }
        let has_cue = tracks.iter().any(|t| t.cue_start.is_some());
        let standalone_count = tracks.iter().filter(|t| t.cue_start.is_none()).count();
        let detail = if standalone_count == 0 {
            t("所选曲目属于 CUE 整轨分轨，为防止误删整张无损镜像，请先定位文件后手动处理。", "These CUE tracks share one audio file. Locate the file to manage it manually and avoid deleting the whole album.").to_string()
        } else if tracks.len() == 1 {
            crate::ui_format!(
                "将把「{} — {}」移入 Windows 回收站（可随时还原），并同步从曲库和本地歌单移除。", "Move “{} — {}” to the Windows Recycle Bin and remove it from your library and local playlists? You can restore the file later.",
                tracks[0].title, tracks[0].artist
            )
        } else {
            crate::ui_format!(
                "将把 {standalone_count} 个本地音频文件安全移入 Windows 回收站（可随时还原），并同步从曲库与本地歌单移除。", "Move {standalone_count} local audio files to the Windows Recycle Bin and remove them from your library and local playlists? You can restore the files later."
            )
        };
        let mut sample_paths: Vec<PathBuf> = Vec::new();
        for t in &tracks {
            if !sample_paths.contains(&t.path) {
                sample_paths.push(t.path.clone());
                if sample_paths.len() >= 4 {
                    break;
                }
            }
        }
        self.library_mgr.delete_confirm = Some(DeleteConfirmState {
            indices,
            heading: heading.into(),
            detail,
            sample_paths,
            has_cue,
        });
        cx.notify();
    }

    pub(crate) fn confirm_delete_tracks(&mut self, cx: &mut Context<Self>) {
        let Some(confirm) = self.library_mgr.delete_confirm.take() else {
            return;
        };
        let mut targets: Vec<PathBuf> = Vec::new();
        let mut skipped_cue = 0usize;
        for idx in &confirm.indices {
            let Some(track) = self.tracks.get(*idx) else {
                continue;
            };
            if track.cue_start.is_some() {
                skipped_cue += 1;
                continue;
            }
            if !targets.contains(&track.path) {
                targets.push(track.path.clone());
            }
        }
        if targets.is_empty() {
            self.show_toast(t("未删除 CUE 分轨镜像，请定位文件后处理", "CUE image kept. Locate the file to manage it manually."), 0xe59f24, cx);
            return;
        }
        let stopped_path = self
            .current_track()
            .filter(|cur| targets.contains(&cur.path))
            .map(|cur| cur.path.clone());
        if stopped_path.is_some() {
            self.engine.command(forma_audio::Command::Stop);
            self.selected = None;
        }
        let mut deleted_paths: Vec<PathBuf> = Vec::new();
        let mut failed = 0usize;
        for path in targets {
            let was_playing = stopped_path.as_ref().is_some_and(|p| p == &path);
            match move_to_recycle_bin_with_retry(&path, was_playing) {
                Ok(()) => deleted_paths.push(path),
                Err(_) => failed += 1,
            }
        }
        if !deleted_paths.is_empty() {
            self.prune_deleted_local_tracks(&deleted_paths, cx);
        }
        let ok = deleted_paths.len();
        let (msg, accent) = if ok == 0 {
            (t("移入回收站失败，文件可能正被占用", "Couldn’t move to Recycle Bin. A file may be in use.").to_string(), 0xe24a4a)
        } else if failed > 0 || skipped_cue > 0 {
            (
                crate::ui_format!("已移入回收站 {ok} 个文件（跳过 {skipped_cue} 个 CUE / 失败 {failed} 个）", "{ok} moved to Recycle Bin · {skipped_cue} CUE skipped · {failed} failed"),
                0xe59f24,
            )
        } else if ok == 1 {
            (t("已将曲目安全移入回收站", "Track moved to Recycle Bin").to_string(), 0x2fb36d)
        } else {
            (crate::ui_format!("已将 {ok} 个音频文件移入回收站", "Moved {ok} audio files to Recycle Bin"), 0x2fb36d)
        };
        self.show_toast(msg, accent, cx);
    }

    pub(crate) fn delete_track_to_recycle_bin(&mut self, track_index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.tracks.get(track_index).cloned() else {
            return;
        };
        if track.cue_start.is_some() {
            self.show_toast(t("CUE 分轨音轨共享整轨音频，请定位文件后手动处理", "CUE tracks share one audio file. Locate the file to manage it manually."), 0xe59f24, cx);
            return;
        }
        let was_playing = self.selected == Some(track_index);
        if was_playing {
            self.engine.command(forma_audio::Command::Stop);
            self.selected = None;
        }
        match move_to_recycle_bin_with_retry(&track.path, was_playing) {
            Ok(()) => {
                self.prune_deleted_local_tracks(&[track.path.clone()], cx);
                self.show_toast(crate::ui_format!("已移入回收站：{}", "Moved to Recycle Bin · {}", track.title), 0x2fb36d, cx);
            }
            Err(e) => {
                self.show_toast(e, 0xe24a4a, cx);
            }
        }
    }

    /* ══════════ Local Playlists UI Triggers ══════════ */

    pub(crate) fn open_create_playlist_dialog(
        &mut self,
        initial_track: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let palette = self.palette();
        let input = new_field("pl:name", t("输入歌单名称（如 深夜试音）", "Playlist name, e.g. Late Night"), "", 360.0, palette, cx);
        self.library_mgr.playlist_prompt = Some(PlaylistPromptState {
            kind: PlaylistPromptKind::Create { initial_track },
            input,
            error: None,
        });
        cx.notify();
    }

    pub(crate) fn open_rename_playlist_dialog(
        &mut self,
        id: String,
        current_name: &str,
        cx: &mut Context<Self>,
    ) {
        let palette = self.palette();
        let input = new_field("pl:rename", t("输入新歌单名称", "New playlist name"), current_name, 360.0, palette, cx);
        self.library_mgr.playlist_prompt = Some(PlaylistPromptState {
            kind: PlaylistPromptKind::Rename { id },
            input,
            error: None,
        });
        cx.notify();
    }

    pub(crate) fn open_playlist_picker(&mut self, track_index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.tracks.get(track_index) else {
            return;
        };
        let palette = self.palette();
        let quick_input = new_field("pl:quick-new", t("或输入新歌单名直接创建…", "Or type a new playlist name…"), "", playlist_name_width(self.metrics()), palette, cx);
        self.library_mgr.playlist_picker = Some(PlaylistPickerState {
            track_index,
            track_title: track.title.clone(),
            quick_input,
        });
        cx.notify();
    }

    pub(crate) fn import_m3u8_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("导入 M3U8 / M3U 播放列表", "Import M3U8 or M3U playlist").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |state, cx| {
                    match PlaylistStore::import_m3u8(&path) {
                        Ok((name, keys)) => {
                            let pl_id = state.playlist_store.create_playlist(name);
                            let mut matched = 0usize;
                            for key in keys {
                                if state.tracks.iter().any(|t| key.matches_track(t)) {
                                    matched += 1;
                                }
                                state.playlist_store.add_track(&pl_id, key);
                            }
                            state.persist_playlists();
                            state.show_toast(
                                crate::ui_format!("已导入本地歌单（匹配当前曲库 {matched} 首）", "Local playlist imported · {matched} matched in your library"),
                                0x2fb36d,
                                cx,
                            );
                        }
                        Err(e) => state.show_toast(e, 0xe24a4a, cx),
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn export_m3u8_dialog(
        &mut self,
        playlist_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pl) = self
            .playlist_store
            .playlists
            .iter()
            .find(|p| p.id == playlist_id)
            .cloned()
        else {
            return;
        };
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t("选择导出 M3U8 的文件夹", "Choose a folder for the M3U8 file").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dir) = paths.into_iter().next()
            {
                let _ = this.update(cx, |state, cx| {
                    let safe_name: String = pl
                        .name
                        .chars()
                        .map(|c| {
                            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                                '_'
                            } else {
                                c
                            }
                        })
                        .collect();
                    let filename = if safe_name.trim().is_empty() {
                        "playlist.m3u8".to_string()
                    } else {
                        format!("{}.m3u8", safe_name.trim())
                    };
                    let out = dir.join(filename);
                    match state
                        .playlist_store
                        .export_m3u8(Some(&pl.id), &state.tracks, &out)
                    {
                        Ok(count) => state.show_toast(
                            crate::ui_format!(
                                "已导出 {}（{}）", "Exported {} · {}",
                                out.file_name().unwrap_or_default().to_string_lossy(),
                                crate::i18n::tracks(count)
                            ),
                            0x2fb36d,
                            cx,
                        ),
                        Err(e) => state.show_toast(e, 0xe24a4a, cx),
                    }
                });
            }
        })
        .detach();
    }

    /* ══════════ Modals Rendering ══════════ */

    pub(crate) fn render_library_modals(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.playlist_manager.is_some() { return self.render_playlist_manager(cx); }
        if self.versions_open() { return self.render_versions(cx); }
        if self.album_info_open() { return self.render_album_info(cx); }
        if self.maintenance_open() { return self.render_maintenance(cx); }
        let mut layer = div().absolute().inset_0();
        if self.library_mgr.tools_open {
            layer = layer.child(self.render_library_tools_dialog(cx));
        }
        if self.library_mgr.tag_editor.is_some() {
            layer = layer.child(self.render_tag_editor_dialog(cx));
        }
        if self.library_mgr.playlist_picker.is_some() {
            layer = layer.child(self.render_playlist_picker_dialog(cx));
        }
        if self.library_mgr.playlist_prompt.is_some() {
            layer = layer.child(self.render_playlist_prompt_dialog(cx));
        }
        if self.library_mgr.delete_confirm.is_some() {
            layer = layer.child(self.render_delete_confirm_dialog(cx));
        }
        layer.into_any_element()
    }

    fn render_tag_editor_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let Some(editor) = self.library_mgr.tag_editor.as_ref() else {
            return div().into_any_element();
        };
        let batch = editor.batch;
        let header_title = editor.header_title.clone();
        let file_summary = editor.file_summary.clone();
        let tech_summary = editor.tech_summary.clone();
        let first_path = editor.first_path.clone();
        let cover_preview = editor.cover_preview.clone();
        let saving = editor.saving;
        let error = editor.error.clone();

        let title_input = editor.title_input.clone();
        let artist_input = editor.artist_input.clone();
        let album_input = editor.album_input.clone();
        let album_artist_input = editor.album_artist_input.clone();
        let genre_input = editor.genre_input.clone();
        let track_no_input = editor.track_no_input.clone();
        let disc_no_input = editor.disc_no_input.clone();
        let year_input = editor.year_input.clone();

        let dialog_width = (self.vw - 32.).clamp(304., 536.);
        let inner = (dialog_width - 2. * metrics.card_padding - 4.).max(240.);
        let half = (inner - 12.) / 2.;
        let number_width = if batch { half } else { (inner - 24.) / 3. };
        for (input, width) in [
            (&title_input, inner),
            (&artist_input, half),
            (&album_input, half),
            (&album_artist_input, half),
            (&genre_input, half),
            (&track_no_input, number_width),
            (&disc_no_input, number_width),
            (&year_input, number_width),
        ] {
            input.update(cx, |ti, cx| {
                ti.set_width(width, cx);
                ti.set_palette(palette, cx);
                ti.set_surface(SurfaceMaterial::DewFrost, self.reduced, cx);
            });
        }

        let labeled = |label: &str, field: Entity<TextInput>| {
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_muted))
                        .child(label.to_string()),
                )
                .child(field)
        };

        let cover_box = Self::collection_artwork(cover_preview, 84.0, palette);

        let top_row = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.0))
            .p(px(10.0))
            .rounded(px(RadiusScale::TILE))
            .bg(rgba(palette.elevation().well_bg))
            .border_1()
            .border_color(rgba(palette.elevation().hairline))
            .child(cover_box)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .truncate()
                            .font_family("Consolas")
                            .text_size(px(10.5))
                            .text_color(rgb(palette.text))
                            .child(file_summary),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_muted))
                            .child(tech_summary),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .pt(px(2.0))
                            .child(
                                Button::new("tag:pick-cover".into(), t("更换封面", "Change cover"))
                                    .leading_icon(IconSource::builtin(IconKind::Image), 13.0)
                                    .variant(ButtonVariant::Secondary)
                                    .disabled(saving)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.pick_tag_editor_cover(window, cx);
                                    }))
                                    .into_animated_element(palette, metrics, self.reduced),
                            )
                            .child(
                                Button::new("tag:reveal".into(), t("定位文件", "Show in folder"))
                                    .leading_icon(IconSource::builtin(IconKind::External), 12.5)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if let Err(e) = reveal_in_explorer(&first_path) {
                                            this.show_toast(e, 0xe24a4a, cx);
                                        }
                                    }))
                                    .into_animated_element(palette, metrics, self.reduced),
                            )
                            .when(!batch, |row| {
                                let del_indices = editor.indices.clone();
                                row.child(
                                    Button::new("tag:delete".into(), t("移入回收站", "Move to Recycle Bin"))
                                        .leading_icon(IconSource::builtin(IconKind::Trash), 12.5)
                                        .variant(ButtonVariant::Ghost)
                                        .disabled(saving)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.request_delete_tracks(
                                                del_indices.clone(),
                                                t("删除本地曲目", "Delete local track"),
                                                cx,
                                            );
                                        }))
                                        .into_animated_element(palette, metrics, self.reduced),
                                )
                            }),
                    ),
            );

        let mut form = div().w_full().flex().flex_col().gap(px(10.0)).child(top_row);
        if !batch {
            form = form.child(labeled(t("标题", "Title"), title_input));
        }
        form = form
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .child(labeled(t("艺术家", "Artist"), artist_input))
                    .child(labeled(t("专辑", "Album"), album_input)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .child(labeled(t("专辑艺术家", "Album artist"), album_artist_input))
                    .child(labeled(t("流派", "Genre"), genre_input)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .when(!batch, |row| row.child(labeled(t("音轨号", "Track number"), track_no_input)))
                    .child(labeled(t("碟号", "Disc number"), disc_no_input))
                    .child(labeled(t("发行年份", "Release year"), year_input)),
            );

        if let Some(err) = error {
            form = form.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(color_alpha(0xe24a4a, 0x22))
                    .text_size(px(11.5))
                    .text_color(rgb(0xe24a4a))
                    .child(err),
            );
        }

        let focus = self.focus.get("hub.tag.dialog", cx);
        let cancel_btn = Button::new("tag:cancel".into(), t("取消", "Cancel"))
            .variant(ButtonVariant::Ghost)
            .disabled(saving)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.library_mgr.tag_editor = None;
                cx.notify();
            }))
            .into_animated_element(palette, metrics, self.reduced);
        let save_btn = Button::new("tag:save".into(), if saving { t("正在写入…", "Saving…") } else { t("保存到音频文件", "Save to file") })
            .leading_icon(IconSource::builtin(IconKind::Check), 13.5)
            .variant(ButtonVariant::Primary)
            .disabled(saving)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.save_tag_editor(cx);
            }))
            .into_animated_element(palette, metrics, self.reduced);

        Dialog::<Self>::new(ElementId::Name("hub:tag:dlg".into()), header_title, &focus)
            .width(dialog_width)
            .content(
                div()
                    .id("hub:tag:scroll")
                    .w_full()
                    .max_h(px((self.vh - 156.).max(132.)))
                    .overflow_y_scroll()
                    .child(form),
            )
            .action(cancel_btn)
            .action(save_btn)
            .reduced_motion(self.reduced)
            .backed_glass(
                GlassSheet::new("hub.tag.glass".into(), GlassTier::Popover)
                    .material(SurfaceMaterial::DewFrost)
                    .backdrop(self.surface_backdrop(false)),
            )
            .on_close(|this, _, cx| {
                this.library_mgr.tag_editor = None;
                cx.notify();
            })
            .into_element(palette, metrics, cx)
            .into_any_element()
    }

    fn render_library_tools_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let tab_idx = match self.library_mgr.tools_tab {
            LibraryToolsTab::Folders => 0,
            LibraryToolsTab::Loudness => 1,
            LibraryToolsTab::Duplicates => 2,
            LibraryToolsTab::Metadata => 3,
        };
        let tab_focus = self.focus.get("hub.tools.tabs", cx);
        let tabs = Tabs::<Self>::new(
            ElementId::Name("hub:tools:tabs".into()),
            vec![t("曲库目录", "Folders").into(), t("响度与 DR", "Loudness & DR").into(),
                t("重复曲目", "Duplicates").into(), t("资料缺项", "Missing tags").into()],
            tab_idx,
            &tab_focus,
            |this, idx, _, cx| {
                let next = [
                    LibraryToolsTab::Folders,
                    LibraryToolsTab::Loudness,
                    LibraryToolsTab::Duplicates,
                    LibraryToolsTab::Metadata,
                ][idx];
                this.library_mgr.tools_tab = next;
                if next == LibraryToolsTab::Duplicates {
                    this.library_mgr.duplicates = forma_library::find_duplicates(&this.tracks);
                }
                cx.notify();
            },
        )
        .variant(TabsVariant::Segmented)
        .leading(vec![
            Some(TabLeading::Icon(IconSource::builtin(IconKind::Folder))),
            Some(TabLeading::Icon(IconSource::builtin(IconKind::WaveScan))),
            Some(TabLeading::Icon(IconSource::builtin(IconKind::CopyCheck))),
            Some(TabLeading::Icon(IconSource::builtin(IconKind::Tag))),
        ])
        .reduced_motion(self.reduced)
        .into_element(palette, metrics, cx);

        let panel: AnyElement = match self.library_mgr.tools_tab {
            LibraryToolsTab::Folders => self.render_tools_folders(palette, metrics, cx),
            LibraryToolsTab::Loudness => self.render_tools_loudness(palette, metrics, cx),
            LibraryToolsTab::Duplicates => self.render_tools_duplicates(palette, metrics, cx),
            LibraryToolsTab::Metadata => self.render_metadata_review(palette, metrics, cx),
        };

        let body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(tabs)
            .child(self.maintenance_shortcuts(cx))
            .child(panel);

        let focus = self.focus.get("hub.tools.dialog", cx);
        let close_btn = Button::new("tools:close".into(), t("完成", "Done"))
            .variant(ButtonVariant::Elevated)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.library_mgr.close_tools();
                cx.notify();
            }))
            .into_animated_element(palette, metrics, self.reduced);

        Dialog::<Self>::new(ElementId::Name("hub:tools:dlg".into()), t("曲库管理与音频体检", "Library tools"), &focus)
            .width((self.vw - 32.).clamp(310., 610.))
            .content(body)
            .action(close_btn)
            .reduced_motion(self.reduced)
            .backed_glass(
                GlassSheet::new("hub.tools.glass".into(), GlassTier::Popover)
                    .material(SurfaceMaterial::DewFrost)
                    .backdrop(self.surface_backdrop(false)),
            )
            .on_close(|this, _, cx| {
                this.library_mgr.close_tools();
                cx.notify();
            })
            .into_element(palette, metrics, cx)
            .into_any_element()
    }

    fn render_tools_folders(
        &mut self,
        palette: ControlPalette,
        metrics: forma_ui::ControlMetrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dir_count = self.library_dirs.len();
        let mut list = div()
            .id("tools:folders:list")
            .w_full()
            .when(dir_count > 0, |list| {
                list.rounded(px(RadiusScale::TILE))
                    .bg(rgba(palette.elevation().well_bg))
                    .border_1()
                    .border_color(rgba(palette.elevation().hairline))
            })
            .max_h(px((self.vh - 320.).clamp(90., 280.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(6.0));
        for (i, dir) in self.library_dirs.clone().into_iter().enumerate() {
            let count = self
                .tracks
                .iter()
                .filter(|t| t.path.starts_with(&dir))
                .count();
            let reveal_dir = dir.clone();
            let can_remove = dir_count > 1;
            list = list.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Icon::new(IconSource::builtin(IconKind::Folder), 16.0, palette.accent)
                            .into_element(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(palette.text))
                                            .child(dir.display().to_string()),
                                    )
                                    .when(i == 0, |row| {
                                        row.child(
                                            div()
                                                .flex_none()
                                                .px(px(6.0))
                                                .py(px(1.5))
                                                .rounded(px(99.0))
                                                .bg(color_alpha(palette.accent, 0x22))
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(palette.accent))
                                                .child(t("主目录", "Main folder")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgb(palette.text_muted))
                                    .child(crate::ui_format!("已索引 {count} 首曲目", "Indexed · {count}")),
                            ),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("tools:dir:open:{i}").into()), t("打开", "Open"))
                            .with_icon(IconSource::builtin(IconKind::External), 13.5)
                            .variant(ButtonVariant::Ghost)
                            .square(true)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Err(e) = reveal_in_explorer(&reveal_dir) {
                                    this.show_toast(e, 0xe24a4a, cx);
                                }
                            }))
                            .into_animated_element(palette, metrics, self.reduced),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("tools:dir:del:{i}").into()), t("移除目录", "Remove"))
                            .with_icon(IconSource::builtin(IconKind::Trash), 13.5)
                            .variant(ButtonVariant::Ghost)
                            .square(true)
                            .disabled(!can_remove)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_library_dir(i, cx);
                            }))
                            .into_animated_element(palette, metrics, self.reduced),
                    ),
            );
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(palette.text_muted))
                            .child(crate::ui_format!(
                                "{dir_count} 个目录 · {} 首曲目", "Folders {dir_count} · Tracks {}",
                                self.tracks.len()
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Button::new("tools:dir:add".into(), t("添加目录", "Add folder"))
                                    .leading_icon(IconSource::builtin(IconKind::FolderPlus), 13.5)
                                    .variant(ButtonVariant::Primary)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.pick_add_library_folder(window, cx);
                                    }))
                                    .into_animated_element(palette, metrics, self.reduced),
                            )
                            .child(
                                Button::new("tools:dir:rescan".into(), if self.scan_rx.is_some() { t("扫描中…", "Scanning…") } else { t("增量扫描", "Scan changes") })
                                    .disabled(self.scan_rx.is_some())
                                    .leading_icon(IconSource::builtin(IconKind::Refresh), 13.0)
                                    .variant(ButtonVariant::Secondary)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.rescan_library(cx);
                                    }))
                                    .into_animated_element(palette, metrics, self.reduced),
                            ),
                    ),
            )
            .child(list)
            .into_any_element()
    }

    fn render_tools_loudness(
        &mut self,
        palette: ControlPalette,
        metrics: forma_ui::ControlMetrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let total = self.tracks.len();
        let with_rg = self.tracks.iter().filter(|t| t.rg_track_gain.is_some()).count();
        let with_dr = self.tracks.iter().filter(|t| t.dr.is_some()).count();
        let missing_count = self
            .tracks
            .iter()
            .filter(|t| t.rg_track_gain.is_none() || t.dr.is_none())
            .count();
        let running = self.library_mgr.loudness_job.is_some();

        let stat = |label: &str, value: String| {
            div()
                .flex_1()
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgb(palette.text_muted))
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text))
                        .child(value),
                )
        };

        let mut col = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .rounded(px(RadiusScale::TILE))
                    .bg(rgba(palette.elevation().well_bg))
                    .border_1()
                    .border_color(rgba(palette.elevation().hairline))
                    .flex()
                    .gap(px(8.0))
                    .child(stat(t("本地总曲目", "Local tracks"), format!("{total}")))
                    .child(stat(t("已含 ReplayGain", "ReplayGain"), format!("{with_rg}")))
                    .child(stat(t("已含 DR 动态范围", "DR tagged"), format!("{with_dr}")))
                    .child(stat(t("待补齐", "Missing tags"), format!("{missing_count}"))),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(palette.text_muted))
                    .child(t("采用 ITU-R BS.1770-4 / EBU R128 K-计权算法计算音轨/专辑响度增益、峰值与 TT-DR 动态范围，结果直接写回音频文件标签，可被 DSP 响度均衡实时读取。", "Uses ITU-R BS.1770-4 and EBU R128 K-weighting to measure track and album gain, peaks and TT-DR dynamic range. Saves tags in each file for live DSP normalization.")),
            );

        if let Some(job) = &self.library_mgr.loudness_job {
            let ratio = if job.total > 0 {
                (job.done as f32 / job.total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            col = col.child(
                div()
                    .w_full()
                    .p(px(10.0))
                    .rounded(px(RadiusScale::TILE))
                    .bg(rgba(palette.elevation().well_bg))
                    .border_1()
                    .border_color(rgba(palette.elevation().cap_border))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(palette.text))
                                    .child(crate::ui_format!("正在分析：{}", "Analyzing {}", job.current)),
                            )
                            .child(
                                div()
                                    .font_family("Consolas")
                                    .text_size(px(11.0))
                                    .text_color(rgb(palette.accent))
                                    .child(format!("{} / {}", job.done, job.total)),
                            ),
                    )
                    .child(
                        forma_ui::ProgressBar::new("tools:loudness:progress".into(), ratio)
                            .surface(SurfaceMaterial::DewFrost)
                            .height(6.)
                            .indeterminate(job.total == 0)
                            .label(t("响度分析进度", "Loudness analysis progress"))
                            .into_element(palette, metrics),
                    ),
            );
        }

        col = col.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    Button::new("tools:rg:missing".into(), crate::ui_format!("补写缺失标签（{missing_count}）", "Fill missing tags ({missing_count})"))
                        .leading_icon(IconSource::builtin(IconKind::WaveScan), 14.0)
                        .variant(ButtonVariant::Primary)
                        .disabled(running || missing_count == 0)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let indices = this.tracks.iter().enumerate()
                                .filter(|(_, t)| t.rg_track_gain.is_none() || t.dr.is_none())
                                .map(|(i, _)| i)
                                .collect();
                            this.start_loudness_scan(indices, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new("tools:rg:all".into(), t("全库分析并写入", "Scan and save all"))
                        .leading_icon(IconSource::builtin(IconKind::Refresh), 13.0)
                        .variant(ButtonVariant::Secondary)
                        .disabled(running || total == 0)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.start_loudness_scan((0..this.tracks.len()).collect(), cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .when(running, |row| {
                    row.child(
                        Button::new("tools:rg:cancel".into(), t("取消扫描", "Cancel scan"))
                            .leading_icon(IconSource::builtin(IconKind::Close), 12.5)
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.cancel_loudness_scan(cx);
                            }))
                            .into_animated_element(palette, metrics, self.reduced),
                    )
                }),
        );

        col.into_any_element()
    }

    fn render_tools_duplicates(
        &mut self,
        palette: ControlPalette,
        metrics: forma_ui::ControlMetrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let groups = self.library_mgr.duplicates.clone();
        let extra_copies: usize = groups.iter().map(|g| g.items.len().saturating_sub(1)).sum();
        let header = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(rgb(palette.text_muted))
                    .child(if groups.is_empty() {
                        t("未检测到重复曲目，曲库整洁度极佳", "No duplicate tracks found").to_string()
                    } else {
                        crate::ui_format!(
                            "发现 {} 组相似曲目，共 {extra_copies} 个候选版本 · 可对比试听后判断", "Similar groups · {}    Extra versions · {extra_copies}    Preview to compare",
                            groups.len()
                        )
                    }),
            )
            .child(
                Button::new("tools:dedupe:refresh".into(), t("重新检测", "Scan again"))
                    .leading_icon(IconSource::builtin(IconKind::Refresh), 13.0)
                    .variant(ButtonVariant::Secondary)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.refresh_duplicates(cx);
                    }))
                    .into_animated_element(palette, metrics, self.reduced),
            );

        let mut list = div()
            .id("tools:dedupe:list")
            .w_full()
            .max_h(px((self.vh - 312.).clamp(112., 300.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(8.0));

        if groups.is_empty() {
            list = list.child(
                div()
                    .w_full()
                    .py(px(34.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        Icon::new(IconSource::builtin(IconKind::CopyCheck), 28.0, 0x2fb36d)
                            .into_element(),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.text))
                            .child(t("没有发现重复曲目", "No duplicate tracks found")),
                    ),
            );
        } else {
            for (gi, group) in groups.into_iter().enumerate() {
                let mut card = div()
                    .w_full()
                    .p(px(10.0))
                    .rounded(px(RadiusScale::TILE))
                    .bg(rgba(palette.elevation().well_bg))
                    .border_1()
                    .border_color(rgba(palette.elevation().hairline))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(palette.text))
                                    .child(format!("{} — {}", group.title, group.artist)),
                            )
                            .child(
                                Button::new(ElementId::Name(format!("tools:compare:{gi}").into()),
                                    crate::ui_format!("对比试听 · {} 版", "Compare · {} versions", group.items.len()))
                                    .variant(ButtonVariant::Tinted)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_version_group(gi, cx);
                                    }))
                                    .into_animated_element(palette, metrics, self.reduced),
                            ),
                    );

                for (ii, item) in group.items.into_iter().enumerate() {
                    let ti = item.track_index;
                    let Some(track) = self.tracks.get(ti).cloned() else {
                        continue;
                    };
                    let spec = crate::hub::track_spec_tag(&track);
                    let size_txt = format_bytes(item.file_bytes);
                    let reveal_path = track.path.clone();
                    card = card.child(
                        div()
                            .w_full()
                            .px(px(8.0))
                            .py(px(6.0))
                            .when(item.keep_recommended, |row| {
                                row.rounded(px(RadiusScale::CONTROL))
                                    .bg(color_alpha(0x2fb36d, 0x12))
                            })
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .when(item.keep_recommended, |row| {
                                                row.child(
                                                    div()
                                                        .flex_none()
                                                        .text_size(px(10.5))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(rgb(palette.text))
                                                        .child(t("推荐保留", "Best copy")),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .font_family("Consolas")
                                                    .text_size(px(10.5))
                                                    .text_color(rgb(palette.text))
                                                    .child(format!("{spec} · {size_txt}")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(10.0))
                                            .text_color(rgb(palette.text_muted))
                                            .child(track.path.display().to_string()),
                                    ),
                            )
                            .child(
                                Button::new(
                                    ElementId::Name(format!("tools:dup:play:{gi}:{ii}").into()),
                                    t("试听", "Preview"),
                                )
                                .with_icon(IconSource::builtin(IconKind::Play), 12.5)
                                .variant(ButtonVariant::Ghost)
                                .square(true)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.play_index_in(ti, false, cx);
                                }))
                                .into_animated_element(palette, metrics, self.reduced),
                            )
                            .child(
                                Button::new(
                                    ElementId::Name(format!("tools:dup:open:{gi}:{ii}").into()),
                                    t("定位", "Locate"),
                                )
                                .with_icon(IconSource::builtin(IconKind::External), 12.5)
                                .variant(ButtonVariant::Ghost)
                                .square(true)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Err(e) = reveal_in_explorer(&reveal_path) {
                                        this.show_toast(e, 0xe24a4a, cx);
                                    }
                                }))
                                .into_animated_element(palette, metrics, self.reduced),
                            )
                            .child(
                                Button::new(
                                    ElementId::Name(format!("tools:dup:del:{gi}:{ii}").into()),
                                    t("回收站", "Recycle"),
                                )
                                .with_icon(IconSource::builtin(IconKind::Trash), 12.5)
                                .variant(if item.keep_recommended {
                                    ButtonVariant::Ghost
                                } else {
                                    ButtonVariant::Recessed
                                })
                                .square(true)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.delete_track_to_recycle_bin(ti, cx);
                                }))
                                .into_animated_element(palette, metrics, self.reduced),
                            ),
                    );
                }
                list = list.child(card);
            }
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(header)
            .child(list)
            .into_any_element()
    }

    fn render_playlist_picker_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let Some(picker) = self.library_mgr.playlist_picker.as_ref() else {
            return div().into_any_element();
        };
        let track_index = picker.track_index;
        let track_title = picker.track_title.clone();
        let quick_input = picker.quick_input.clone();
        quick_input.update(cx, |ti, cx| {
            ti.set_width(playlist_name_width(metrics), cx);
            ti.set_placeholder(t("或输入新歌单名直接创建…", "Or type a new playlist name…"), cx);
            ti.set_palette(palette, cx);
            ti.set_surface(SurfaceMaterial::DewFrost, self.reduced, cx);
        });

        let key = self.tracks.get(track_index).map(TrackKey::from_track);
        let is_fav = self.is_local_track_favorite(track_index);
        let playlists = self.playlist_store.playlists.clone();

        let legend = |motion: &ReliefMotion, icon: Icon, name: &str, detail: String, ink| {
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon.relief(motion.clone(), palette).into_element())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .child(motion.lettering(name, palette.text, palette)),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .child(motion.lettering(detail, ink, palette)),
                )
        };
        let fav = ReliefMotion::default();
        let fav_ink = if is_fav { 0xe24a4a } else { palette.text_muted };
        let heart = if is_fav { IconKind::HeartFilled } else { IconKind::Heart };
        let fav_title = t("我喜欢的音乐", "Liked songs");
        let fav_status = if is_fav { t("已收藏", "Liked") } else { t("点击收藏", "Like") };
        let mut list = div()
            .id("pl:picker:list")
            .w_full()
            .max_h(px(240.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .id("pl:picker:fav")
                    .relative()
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(RadiusScale::CONTROL))
                    .cursor_pointer()
                    .role(gpui::Role::CheckBox)
                    .aria_label(fav_title)
                    .aria_toggled(if is_fav { gpui::Toggled::True } else { gpui::Toggled::False })
                    .tab_index(0)
                    .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                    .relief_feedback(palette, is_fav, self.reduced, ReliefKind::Inscription, fav.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.toggle_local_favorite(track_index, cx);
                    }))
                    .child(fav.wrap(legend(
                        &fav, Icon::builtin(heart, 15., fav_ink), fav_title, fav_status.to_owned(), fav_ink,
                    ))),
            );

        for pl in playlists {
            let contains = key.as_ref().is_some_and(|k| pl.tracks.contains(k));
            let pl_id = pl.id.clone();
            let motion = ReliefMotion::default();
            let icon = if contains { IconKind::Check } else { IconKind::Playlist };
            let ink = if contains { palette.accent } else { palette.text_muted };
            list = list.child(
                div()
                    .id(ElementId::Name(format!("pl:picker:item:{pl_id}").into()))
                    .relative()
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(RadiusScale::CONTROL))
                    .cursor_pointer()
                    .role(gpui::Role::CheckBox)
                    .aria_label(pl.name.clone())
                    .aria_toggled(if contains { gpui::Toggled::True } else { gpui::Toggled::False })
                    .tab_index(0)
                    .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                    .relief_feedback(palette, contains, self.reduced, ReliefKind::Inscription, motion.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if contains {
                            this.remove_track_from_playlist_by_index(&pl_id, track_index, cx);
                        } else {
                            this.add_track_to_playlist(&pl_id, track_index, cx);
                        }
                    }))
                    .child(motion.wrap(legend(
                        &motion, Icon::builtin(icon, 14.5, ink), &pl.name,
                        crate::i18n::tracks(pl.tracks.len()), palette.text_muted,
                    ))),
            );
        }

        let quick_create_input = quick_input.clone();
        let body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(rgb(palette.text_muted))
                    .child(crate::ui_format!("曲目：{track_title}", "Track · {track_title}")),
            )
            .child(list)
            .child(quick_input);
        let create_btn = Button::new("pl:picker:create".into(), t("新建并加入", "Create and add"))
            .leading_icon(IconSource::builtin(IconKind::Plus), 12.5)
            .variant(ButtonVariant::Primary)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                let name = quick_create_input.read(cx).value().trim().to_string();
                if name.is_empty() {
                    this.show_toast(t("请输入歌单名称", "Enter a playlist name"), 0xe59f24, cx);
                    return;
                }
                if let Some(id) = this.create_local_playlist(name, cx) {
                    this.add_track_to_playlist(&id, track_index, cx);
                    quick_create_input.update(cx, |ti, cx| ti.set_value("", cx));
                }
            }))
            .into_animated_element(palette, metrics, self.reduced);

        let focus = self.focus.get("hub.pl.picker", cx);
        let done_btn = Button::new("pl:picker:done".into(), t("完成", "Done"))
            .variant(ButtonVariant::Elevated)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.library_mgr.playlist_picker = None;
                cx.notify();
            }))
            .into_animated_element(palette, metrics, self.reduced);

        Dialog::<Self>::new(ElementId::Name("hub:pl:picker:dlg".into()), t("添加到本地歌单", "Add to local playlist"), &focus)
            .width(PLAYLIST_PICKER_WIDTH)
            .content(body)
            .action(create_btn)
            .action(done_btn)
            .reduced_motion(self.reduced)
            .backed_glass(
                GlassSheet::new("hub.pl.picker.glass".into(), GlassTier::Popover)
                    .material(SurfaceMaterial::DewFrost)
                    .backdrop(self.surface_backdrop(false)),
            )
            .on_close(|this, _, cx| {
                this.library_mgr.playlist_picker = None;
                cx.notify();
            })
            .into_element(palette, metrics, cx)
            .into_any_element()
    }

    fn render_playlist_prompt_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let Some(prompt) = self.library_mgr.playlist_prompt.as_ref() else {
            return div().into_any_element();
        };
        let is_create = matches!(prompt.kind, PlaylistPromptKind::Create { .. });
        let input = prompt.input.clone();
        let error = prompt.error.clone();
        input.update(cx, |ti, cx| {
            let hint = if is_create {
                t("输入歌单名称（如 深夜试音）", "Playlist name, e.g. Late Night")
            } else {
                t("输入新歌单名称", "New playlist name")
            };
            ti.set_placeholder(hint, cx);
            ti.set_palette(palette, cx);
            ti.set_surface(SurfaceMaterial::DewFrost, self.reduced, cx);
        });

        let mut body = div().w_full().flex().flex_col().gap(px(8.0)).child(input);
        if let Some(err) = error {
            body = body.child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(0xe24a4a))
                    .child(err),
            );
        }

        let focus = self.focus.get("hub.pl.prompt", cx);
        let cancel = Button::new("pl:prompt:cancel".into(), t("取消", "Cancel"))
            .variant(ButtonVariant::Ghost)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.library_mgr.playlist_prompt = None;
                cx.notify();
            }))
            .into_animated_element(palette, metrics, self.reduced);
        let confirm = Button::new("pl:prompt:ok".into(), if is_create { t("创建", "Create") } else { t("保存", "Save") })
            .leading_icon(IconSource::builtin(IconKind::Check), 13.0)
            .variant(ButtonVariant::Primary)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let Some(prompt) = this.library_mgr.playlist_prompt.as_ref() else {
                    return;
                };
                let name = prompt.input.read(cx).value().trim().to_string();
                if name.is_empty() {
                    if let Some(p) = this.library_mgr.playlist_prompt.as_mut() {
                        p.error = Some(t("歌单名称不能为空", "Enter a playlist name").into());
                    }
                    cx.notify();
                    return;
                }
                let kind = match this.library_mgr.playlist_prompt.take() {
                    Some(p) => p.kind,
                    None => return,
                };
                match kind {
                    PlaylistPromptKind::Create { initial_track } => {
                        if let Some(id) = this.create_local_playlist(name, cx)
                            && let Some(ti) = initial_track
                        {
                            this.add_track_to_playlist(&id, ti, cx);
                        }
                    }
                    PlaylistPromptKind::Rename { id } => {
                        this.rename_local_playlist(&id, name, cx);
                    }
                }
            }))
            .into_animated_element(palette, metrics, self.reduced);

        Dialog::<Self>::new(
            ElementId::Name("hub:pl:prompt:dlg".into()),
            if is_create { t("新建本地歌单", "New local playlist") } else { t("重命名歌单", "Rename playlist") },
            &focus,
        )
        .width(400.0)
        .content(body)
        .action(cancel)
        .action(confirm)
        .reduced_motion(self.reduced)
        .backed_glass(
            GlassSheet::new("hub.pl.prompt.glass".into(), GlassTier::Popover)
                .material(SurfaceMaterial::DewFrost)
                .backdrop(self.surface_backdrop(false)),
        )
        .on_close(|this, _, cx| {
            this.library_mgr.playlist_prompt = None;
            cx.notify();
        })
        .into_element(palette, metrics, cx)
        .into_any_element()
    }

    fn render_delete_confirm_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let Some(confirm) = self.library_mgr.delete_confirm.as_ref() else {
            return div().into_any_element();
        };
        let heading = confirm.heading.clone();
        let detail = confirm.detail.clone();
        let paths = confirm.sample_paths.clone();
        let total_selected = confirm.indices.len();
        let only_cue = confirm.has_cue
            && confirm
                .indices
                .iter()
                .filter_map(|&i| self.tracks.get(i))
                .all(|t| t.cue_start.is_some());
        let first_path = paths.first().cloned();

        let mut path_list = div()
            .w_full()
            .p(px(10.0))
            .rounded(px(RadiusScale::TILE))
            .bg(rgba(palette.elevation().well_bg))
            .border_1()
            .border_color(rgba(palette.elevation().hairline))
            .flex()
            .flex_col()
            .gap(px(4.0));
        for p in &paths {
            path_list = path_list.child(
                div()
                    .truncate()
                    .font_family("Consolas")
                    .text_size(px(10.5))
                    .text_color(rgb(palette.text_muted))
                    .child(p.display().to_string()),
            );
        }
        if total_selected > paths.len() {
            path_list = path_list.child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(palette.text_muted))
                    .child(crate::ui_format!("…… 以及其余 {} 首曲目", "… and {} more", total_selected - paths.len())),
            );
        }

        let body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgb(palette.text))
                    .child(detail),
            )
            .child(path_list);

        let focus = self.focus.get("hub.del.confirm", cx);
        let cancel = Button::new("del:confirm:cancel".into(), t("取消", "Cancel"))
            .variant(ButtonVariant::Ghost)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.library_mgr.delete_confirm = None;
                cx.notify();
            }))
            .into_animated_element(palette, metrics, self.reduced);

        let action_btn = if only_cue {
            let reveal_target = first_path.clone();
            Button::new("del:confirm:reveal".into(), t("定位整轨文件", "Locate source file"))
                .leading_icon(IconSource::builtin(IconKind::External), 13.0)
                .variant(ButtonVariant::Primary)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.library_mgr.delete_confirm = None;
                    if let Some(path) = &reveal_target
                        && let Err(e) = reveal_in_explorer(path)
                    {
                        this.show_toast(e, 0xe24a4a, cx);
                    }
                    cx.notify();
                }))
                .into_animated_element(palette, metrics, self.reduced)
        } else {
            let mut danger_palette = palette;
            danger_palette.accent = 0xc93535;
            danger_palette.accent_hover = 0xb52828;
            danger_palette.accent_pressed = 0x992020;
            danger_palette.on_accent = 0xffffff;
            Button::new("del:confirm:ok".into(), t("移入回收站", "Move to Recycle Bin"))
                .leading_icon(IconSource::builtin(IconKind::Trash), 13.0)
                .variant(ButtonVariant::Primary)
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.confirm_delete_tracks(cx);
                }))
                .into_animated_element(danger_palette, metrics, self.reduced)
        };

        Dialog::<Self>::new(ElementId::Name("hub:del:confirm:dlg".into()), heading, &focus)
            .width(440.0)
            .content(body)
            .action(cancel)
            .action(action_btn)
            .reduced_motion(self.reduced)
            .backed_glass(
            GlassSheet::new("hub.del.confirm.glass".into(), GlassTier::Popover)
                .material(SurfaceMaterial::DewFrost)
                    .backdrop(self.surface_backdrop(false)),
            )
            .on_close(|this, _, cx| {
                this.library_mgr.delete_confirm = None;
                cx.notify();
            })
            .into_element(palette, metrics, cx)
            .into_any_element()
    }
}
