//! Publish Forma's own playback session to Windows.

use gpui::{Context, ImageId, RenderImage, Task, Window};
use image::{ImageBuffer, ImageEncoder, Rgba, codecs::png::PngEncoder, imageops};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus as Status, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    SystemMediaTransportControls as Controls, SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{IRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::{
    BSOS_DEFAULT, CreateRandomAccessStreamOverStream, ISystemMediaTransportControlsInterop,
    RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{HSTRING, Result, factory};

use crate::state::AppState;

pub(crate) enum MediaCommand {
    Play,
    Pause,
    Step(i64),
    Seek(f32),
}

struct Runtime;

impl Runtime {
    fn initialize() -> Result<Self> {
        // GPUI's window thread uses the same single-threaded apartment.
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        Ok(Self)
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub(crate) struct MediaControls {
    controls: Controls,
    buttons: i64,
    seek: Option<i64>,
    track: Option<u64>,
    status: Status,
    can_step: (bool, bool),
    timeline: Option<(Instant, f64, u64)>,
    artwork: Option<ImageId>,
    artwork_task: Option<Task<()>>,
    _runtime: Runtime,
}

pub(crate) fn attach(window: &Window, cx: &mut Context<AppState>) -> Option<MediaControls> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(hwnd) = handle.as_raw() else {
        return None;
    };
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let session = MediaControls::new(HWND(hwnd.hwnd.get() as *mut _), sender).ok()?;
    cx.spawn(async move |owner, cx| {
        while let Some(command) = receiver.recv().await {
            if owner
                .update(cx, |state, cx| {
                    state.apply_system_media_command(command, cx)
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
    Some(session)
}

impl MediaControls {
    fn new(hwnd: HWND, sender: tokio::sync::mpsc::UnboundedSender<MediaCommand>) -> Result<Self> {
        let runtime = Runtime::initialize()?;
        let interop = factory::<Controls, ISystemMediaTransportControlsInterop>()?;
        let controls: Controls = unsafe { interop.GetForWindow(hwnd)? };
        controls.SetIsEnabled(false)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsNextEnabled(false)?;
        controls.SetIsPreviousEnabled(false)?;
        let button_sender = sender.clone();
        let buttons = controls.ButtonPressed(&TypedEventHandler::<
            Controls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, event| {
            if let Some(event) = event.as_ref() {
                let command = match event.Button()? {
                    Button::Play => MediaCommand::Play,
                    Button::Pause => MediaCommand::Pause,
                    Button::Next => MediaCommand::Step(1),
                    Button::Previous => MediaCommand::Step(-1),
                    _ => return Ok(()),
                };
                let _ = button_sender.send(command);
            }
            Ok(())
        }))?;
        let seek = controls
            .PlaybackPositionChangeRequested(&TypedEventHandler::<
                Controls,
                PlaybackPositionChangeRequestedEventArgs,
            >::new(move |_, event| {
                if let Some(event) = event.as_ref() {
                    let seconds = event.RequestedPlaybackPosition()?.Duration as f64 / 10_000_000.0;
                    let _ = sender.send(MediaCommand::Seek(seconds as f32));
                }
                Ok(())
            }))
            .ok();
        Ok(Self {
            controls,
            buttons,
            seek,
            track: None,
            status: Status::Closed,
            can_step: (false, false),
            timeline: None,
            artwork: None,
            artwork_task: None,
            _runtime: runtime,
        })
    }

    pub(crate) fn update(
        &mut self,
        track: Option<(u64, &str, &str, &str)>,
        can_step: (bool, bool),
        opening: bool,
        ready: bool,
        playback: &forma_audio::Snapshot,
    ) -> Result<()> {
        let Some((generation, title, artist, album)) = track else {
            if self.track.is_some() {
                self.controls.SetIsEnabled(false)?;
                self.controls.DisplayUpdater()?.ClearAll()?;
                self.track = None;
                self.artwork = None;
                self.artwork_task = None;
            }
            return Ok(());
        };
        let changed = self.track != Some(generation);
        if changed {
            let updater = self.controls.DisplayUpdater()?;
            updater.ClearAll()?;
            updater.SetType(MediaPlaybackType::Music)?;
            let music = updater.MusicProperties()?;
            music.SetTitle(&HSTRING::from(title))?;
            music.SetArtist(&HSTRING::from(artist))?;
            music.SetAlbumTitle(&HSTRING::from(album))?;
            updater.Update()?;
            self.controls.SetIsEnabled(true)?;
            self.track = Some(generation);
            self.timeline = None;
            self.artwork = None;
            self.artwork_task = None;
        }
        if self.can_step != can_step {
            self.controls.SetIsNextEnabled(can_step.0)?;
            self.controls.SetIsPreviousEnabled(can_step.1)?;
            self.can_step = can_step;
        }
        let status = if opening {
            Status::Changing
        } else if ready && playback.playing {
            Status::Playing
        } else if ready && playback.ended {
            Status::Stopped
        } else {
            Status::Paused
        };
        let status_changed = changed || status != self.status;
        if status_changed {
            self.controls.SetPlaybackStatus(status)?;
            self.status = status;
        }
        let duration = if ready {
            playback.duration.max(0.0)
        } else {
            0.0
        };
        let now = Instant::now();
        if status_changed
            || self.timeline.is_none_or(|(last, previous_duration, seek)| {
                previous_duration != duration
                    || seek != playback.completed_seek
                    || (status == Status::Playing
                        && now.duration_since(last) >= Duration::from_secs(1))
            })
        {
            let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
            let span = |seconds: f64| TimeSpan {
                Duration: (seconds * 10_000_000.0) as i64,
            };
            timeline.SetEndTime(span(duration))?;
            timeline.SetMaxSeekTime(span(duration))?;
            let position = if ready {
                playback.position.clamp(0.0, duration)
            } else {
                0.0
            };
            timeline.SetPosition(span(position))?;
            self.controls.UpdateTimelineProperties(&timeline)?;
            self.timeline = Some((now, duration, playback.completed_seek));
        }
        Ok(())
    }

    pub(crate) fn sync_artwork(
        &mut self,
        generation: u64,
        image: Arc<RenderImage>,
        cx: &mut Context<AppState>,
    ) {
        let id = image.id;
        if self.track != Some(generation) || self.artwork == Some(id) {
            return;
        }
        self.artwork = Some(id);
        let encode = cx
            .background_executor()
            .spawn(async move { encode_thumbnail(&image) });
        self.artwork_task = Some(cx.spawn(async move |owner, cx| {
            let Some(encoded) = encode.await else { return };
            let _ = owner.update(cx, |state, _| {
                if state.playback_generation != generation {
                    return;
                }
                if let Some(session) = &state.media_controls
                    && session.track == Some(generation)
                    && session.artwork == Some(id)
                {
                    let _ = session.publish_thumbnail(&encoded);
                }
            });
        }));
    }

    fn publish_thumbnail(&self, bytes: &[u8]) -> Result<()> {
        let stream = unsafe { SHCreateMemStream(Some(bytes)) }.ok_or_else(|| {
            windows::core::Error::from_hresult(windows::Win32::Foundation::E_OUTOFMEMORY)
        })?;
        let stream: IRandomAccessStream =
            unsafe { CreateRandomAccessStreamOverStream(&stream, BSOS_DEFAULT)? };
        let thumbnail = RandomAccessStreamReference::CreateFromStream(&stream)?;
        let updater = self.controls.DisplayUpdater()?;
        updater.SetThumbnail(&thumbnail)?;
        updater.Update()?;
        Ok(())
    }
}

fn encode_thumbnail(image: &RenderImage) -> Option<Vec<u8>> {
    let size = image.size(0);
    let width = u32::try_from(size.width.0).ok()?;
    let height = u32::try_from(size.height.0).ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let pixels = ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, image.as_bytes(0)?)?;
    let scale = (256.0 / f64::from(width.max(height))).min(1.0);
    let mut cover = imageops::thumbnail(
        &pixels,
        (width as f64 * scale).round().max(1.0) as u32,
        (height as f64 * scale).round().max(1.0) as u32,
    );
    // GPUI stores BGRA. PNG encodes RGBA.
    for pixel in cover.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let mut encoded = Vec::new();
    PngEncoder::new(&mut encoded)
        .write_image(
            cover.as_raw(),
            cover.width(),
            cover.height(),
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(encoded)
}

impl Drop for MediaControls {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.buttons);
        if let Some(seek) = self.seek {
            let _ = self.controls.RemovePlaybackPositionChangeRequested(seek);
        }
        let _ = self.controls.SetIsEnabled(false);
    }
}
