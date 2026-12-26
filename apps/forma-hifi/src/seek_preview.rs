//! The dock inspects the local file on demand, independently of the audio engine.
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use forma_audio::Decoder;
use forma_ui::{GlassSheet, GlassTier, RadiusScale, ScrubInspector};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px, rgb};

use crate::{immersive::LINE_CLEARANCE, state::AppState, surface_preferences::SurfaceTarget, visual::clock};

#[derive(Default)]
pub(crate) struct SeekPreview {
    pub inspector: ScrubInspector,
    pub waveform: Option<Arc<[f32]>>,
    song: u64,
    request: Option<Arc<AtomicBool>>,
}

impl Drop for SeekPreview {
    fn drop(&mut self) {
        if let Some(request) = &self.request {
            request.store(true, Ordering::Relaxed);
        }
    }
}

const BINS: usize = 512;

/// RMS over all channels in a bounded buffer. No decoded track is retained.
pub(crate) fn waveform(path: &Path, start: f64, seconds: f64, cancelled: &AtomicBool) -> Option<Arc<[f32]>> {
    let mut decoder = Decoder::open(path).ok()?;
    let channels = decoder.spec().channels as usize;
    let frames = (seconds * decoder.spec().sample_rate as f64).round() as usize;
    if channels == 0 || frames == 0 {
        return None;
    }
    if start > 0.0 {
        decoder.seek(start).ok()?;
    }
    let mut energy = [0.0_f64; BINS];
    let mut counts = [0_usize; BINS];
    let mut chunk = Vec::new();
    let mut pos = 0;
    while pos < frames {
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        chunk.clear();
        let eof = decoder.next_chunk(&mut chunk).ok()?;
        for frame in chunk.chunks_exact(channels).take(frames - pos) {
            let bin = pos * BINS / frames;
            energy[bin] += frame.iter().map(|v| f64::from(v * v)).sum::<f64>();
            counts[bin] += channels;
            pos += 1;
        }
        if eof {
            break;
        }
    }
    if pos == 0 {
        return None;
    }
    let mut rms: [f32; BINS] =
        std::array::from_fn(|i| (energy[i] / counts[i].max(1) as f64).sqrt() as f32);
    let peak = rms.iter().copied().fold(0.00001_f32, f32::max);
    for level in &mut rms {
        *level = (*level / peak).clamp(0.0, 1.0);
    }
    Some(Arc::from(rms))
}

impl AppState {
    pub(crate) fn update_seek_preview(
        &mut self,
        song: u64,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.seek_ui.song != song {
            self.seek_ui = SeekPreview::default();
            self.seek_ui.song = song;
        }
        let seconds = self.transport_duration();
        // A pointer can inspect an inactive player without giving it keyboard
        // focus. Keep the readout while it is actually on the rail, but do not
        // start a background file decode for this hover alone.
        let idle = !window.is_window_active() && self.full_seek_preview.get().is_none();
        if (idle && !self.over_seek_bar()) || seconds <= 0.0
            || self.immersive.sheet_open
            || self.search_open
        {
            self.seek_ui.inspector.clear();
            return;
        }
        if idle || self.seek_ui.inspector.point().is_none()
            || self.seek_ui.request.is_some()
            || self.now_online.is_some()
        {
            return;
        }
        let Some(track) = self.current_track() else {
            return;
        };
        let path = track.path.clone();
        let start = track.cue_start.unwrap_or_default();
        let cancel = Arc::new(AtomicBool::new(false));
        self.seek_ui.request = Some(cancel.clone());
        let worker = cx
            .background_executor()
            .spawn(async move { waveform(&path, start, seconds, &cancel) });
        cx.spawn(async move |weak, cx| {
            let levels = worker.await;
            let _ = weak.update(cx, |state, cx| {
                if state.seek_ui.song == song && levels.is_some() {
                    state.seek_ui.waveform = levels;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn seek_hint(&self) -> Option<Div> {
        let point = self.seek_ui.inspector.point()?;
        let position = f64::from(point.seconds);
        let time = self.lyric_time_for_position(position);
        let line = self.lyric.as_ref().and_then(|stage| {
            let row = &stage.lyrics.lines[stage.lyrics.active(time)?];
            (time < row.end && !row.text.trim().is_empty()).then(|| row.text.trim().to_owned())
        });
        let palette = self.palette();
        let active = self.full_seek_preview.get().is_some();
        let width = if line.is_some() {
            268.0
        } else if active {
            if crate::i18n::wide() { 218.0 } else { 174.0 }
        } else {
            84.0
        };
        let x = (point.anchor_x - width * 0.5).clamp(12.0, (self.vw - width - 12.0).max(12.0));
        let timestamp = if point.fine {
            format!(
                "{}.{:01}",
                clock(position.floor()),
                (position.fract() * 10.0) as u32
            )
        } else {
            clock(position)
        };
        Some(
            div()
                .absolute()
                .bottom(px(LINE_CLEARANCE + 5.0))
                .left(px(x))
                .w(px(width))
                .px(px(13.0))
                .py(px(8.0))
                .rounded(px(RadiusScale::TILE))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.0))
                .child(
                    GlassSheet::new("seek:hint:face".into(), GlassTier::Popover)
                        .material_config(self.surfaces.sheet(SurfaceTarget::Dock, self.reduced))
                        .backdrop(self.surface_backdrop(self.immersive.stage_visible()))
                        .radius(RadiusScale::TILE)
                        .background(palette),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.0))
                        .child(
                            div()
                                .font_family("Consolas")
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(13.0))
                                .text_color(rgb(palette.text))
                                .child(timestamp),
                        )
                        .when(active, |d| {
                            d.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgb(palette.glass_text_muted()))
                                    .child(if point.fine {
                                        crate::i18n::text("精细定位 ×0.1", "Fine seek ×0.1")
                                    } else {
                                        crate::i18n::text("上拖精细定位", "Drag up for fine seek")
                                    }),
                            )
                        }),
                )
                .when_some(line, |d, line| {
                    d.child(
                        div()
                            .w_full()
                            .text_center()
                            .truncate()
                            .text_size(px(13.0))
                            .text_color(rgb(palette.text))
                            .child(line),
                    )
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_waveform_is_bounded_and_cancellable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.wav");
        forma_audio::decode::tests_support::write_wav(&path, 44100, 1.0);
        let cancel = AtomicBool::new(false);
        let levels = waveform(&path, 0.0, 1.0, &cancel).unwrap();
        assert_eq!(levels.len(), BINS);
        assert!(levels.iter().all(|x| *x > 0.8 && *x <= 1.0));
        cancel.store(true, Ordering::Relaxed);
        assert!(waveform(&path, 0.0, 1.0, &cancel).is_none());
    }
}
