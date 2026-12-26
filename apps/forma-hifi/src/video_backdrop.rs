//! Bounded, silent video backgrounds through the Windows Media Foundation reader.

use gpui::RenderImage;
use std::error::Error;
use std::mem::ManuallyDrop;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Variant::VT_I8;
use windows::core::{GUID, Interface, PCWSTR};

type VideoResult<T> = Result<T, Box<dyn Error>>;
type BackgroundFrame = Result<Arc<RenderImage>, String>;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Viewport {
    pub pixels: (u32, u32),
    pub save_resources: bool,
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const FRAME_INTERVAL: i64 = 333_333; // 30 fps in Media Foundation's 100 ns units.
const SAVING_FRAME_INTERVAL: i64 = 416_667; // 24 fps in Media Foundation's 100 ns units.

pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
}

pub fn open(
    path: PathBuf,
    viewport: watch::Receiver<Option<Viewport>>,
) -> mpsc::Receiver<BackgroundFrame> {
    // Keep only one frame ahead of the renderer. Late frames can be skipped.
    let (sender, receiver) = mpsc::channel(1);
    let worker_sender = sender.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("forma-video-backdrop".into())
        .spawn(move || {
            if let Err(error) = play(&path, &worker_sender, viewport) {
                let _ = worker_sender.blocking_send(Err(error.to_string()));
            }
        })
    {
        let _ = sender.try_send(Err(error.to_string()));
    }
    receiver
}

fn wait_for_viewport(viewport: &mut watch::Receiver<Option<Viewport>>) -> Option<Viewport> {
    loop {
        // A closed channel means the background was replaced or the window closed.
        viewport.has_changed().ok()?;
        if let Some(size) = *viewport.borrow_and_update() {
            return Some(size);
        }
        gpui::block_on(viewport.changed()).ok()?;
    }
}

struct MediaFoundation;

impl MediaFoundation {
    fn start() -> VideoResult<Self> {
        // The reader and every COM sample live and are released on this thread.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(error.into());
            }
        }
        Ok(Self)
    }
}

impl Drop for MediaFoundation {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn open_reader(path: &Path) -> VideoResult<(IMFSourceReader, (u32, u32))> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.ok_or(crate::i18n::text("无法创建视频解码配置", "Can’t configure video decoder"))?;
        attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attributes)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(VIDEO, true)?;

        let native = reader.GetNativeMediaType(VIDEO, 0)?;
        let size = native.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (width, height) = ((size >> 32) as u32, size as u32);
        if width < 2 || height < 2 {
            return Err(crate::i18n::text("视频没有有效的画面尺寸", "Invalid video dimensions").into());
        }
        Ok((reader, (width, height)))
    }
}

fn cover_extent(source: (u32, u32), viewport: Viewport) -> (u32, u32) {
    let (width, height) = source;
    let (vw, vh) = viewport.pixels;
    let (long, short) = (width.max(height) as f64, width.min(height) as f64);
    let limit = if viewport.save_resources {
        (1280.0 / long).min(720.0 / short)
    } else {
        1.0
    };
    // Decode enough to cover the window while retaining the source aspect ratio.
    let scale = (f64::from(vw.max(2)) / f64::from(width))
        .max(f64::from(vh.max(2)) / f64::from(height))
        .min(limit)
        .min(1.0);
    let even = |edge: u32| {
        ((edge as f64 * scale).ceil() as u32)
            .next_multiple_of(2)
            .min(edge)
    };
    (even(width), even(height))
}

fn configure_output(reader: &IMFSourceReader, (width, height): (u32, u32)) -> VideoResult<i32> {
    unsafe {
        let output = MFCreateMediaType()?;
        output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        output.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        output.SetUINT64(&MF_MT_FRAME_SIZE, ((width as u64) << 32) | height as u64)?;
        reader.SetCurrentMediaType(VIDEO, None, &output)?;
        let negotiated = reader.GetCurrentMediaType(VIDEO)?;
        let size = negotiated.GetUINT64(&MF_MT_FRAME_SIZE)?;
        if size != (((width as u64) << 32) | height as u64) {
            return Err(crate::i18n::text("Windows 解码器未接受背景尺寸", "Windows rejected the background dimensions").into());
        }
        Ok(negotiated
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|value| value as i32)
            .unwrap_or(-(width as i32 * 4)))
    }
}

fn copy_frame(
    sample: IMFSample,
    width: u32,
    height: u32,
    default_stride: i32,
) -> VideoResult<Arc<RenderImage>> {
    let row_bytes = (width as usize).checked_mul(4).ok_or(crate::i18n::text("视频行宽超出范围", "Video stride is out of range"))?;
    let rows = height as usize;
    let frame_bytes = row_bytes.checked_mul(rows).ok_or(crate::i18n::text("视频帧尺寸超出范围", "Frame size is out of range"))?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(frame_bytes)?;
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        if let Ok(surface) = buffer.cast::<IMF2DBuffer2>() {
            let (mut scanline, mut pitch, mut start, mut length) =
                (std::ptr::null_mut(), 0, std::ptr::null_mut(), 0);
            surface.Lock2DSize(
                MF2DBuffer_LockFlags_Read,
                &mut scanline,
                &mut pitch,
                &mut start,
                &mut length,
            )?;
            let copied = copy_rows(
                &mut pixels,
                row_bytes,
                rows,
                scanline,
                pitch,
                start,
                length as usize,
            );
            surface.Unlock2D()?;
            copied?;
        } else {
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut start, None, Some(&mut length))?;
            let first_row_offset = if default_stride < 0 {
                default_stride.unsigned_abs() as usize * (rows - 1)
            } else {
                0
            };
            let copied = copy_rows(
                &mut pixels,
                row_bytes,
                rows,
                start.wrapping_add(first_row_offset),
                default_stride,
                start,
                length as usize,
            );
            buffer.Unlock()?;
            copied?;
        }
    }
    let image = image::RgbaImage::from_raw(width, height, pixels).ok_or(crate::i18n::text("视频帧尺寸无效", "Invalid frame size"))?;
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(image)
    ])))
}

fn copy_rows(
    pixels: &mut Vec<u8>,
    row_bytes: usize,
    rows: usize,
    scanline: *const u8,
    pitch: i32,
    start: *const u8,
    length: usize,
) -> VideoResult<()> {
    let first = (scanline as usize)
        .checked_sub(start as usize)
        .ok_or(crate::i18n::text("视频帧首行无效", "Invalid first row"))?;
    let last = first
        .checked_add_signed(pitch as isize * (rows - 1) as isize)
        .ok_or(crate::i18n::text("视频帧末行无效", "Invalid last row"))?;
    if start.is_null()
        || (pitch.unsigned_abs() as usize) < row_bytes
        || first.max(last).saturating_add(row_bytes) > length
    {
        return Err(crate::i18n::text("视频帧缓冲区不完整", "Incomplete frame buffer").into());
    }
    // The first and last scan lines have been checked against the locked buffer.
    if pitch as isize == row_bytes as isize {
        let source = unsafe { std::slice::from_raw_parts(start.add(first), row_bytes * rows) };
        append_opaque_pixels(pixels, source);
        return Ok(());
    }
    for index in 0..rows {
        let offset = (first as isize + pitch as isize * index as isize) as usize;
        let source = unsafe { std::slice::from_raw_parts(start.add(offset), row_bytes) };
        append_opaque_pixels(pixels, source);
    }
    Ok(())
}

fn append_opaque_pixels(pixels: &mut Vec<u8>, source: &[u8]) {
    let start = pixels.len();
    pixels.extend_from_slice(source);
    // Media Foundation produces BGRX. GPUI uses premultiplied BGRA.
    for alpha in pixels[start + 3..].iter_mut().step_by(4) {
        *alpha = 255;
    }
}

fn play(
    path: &Path,
    sender: &mpsc::Sender<BackgroundFrame>,
    mut viewport: watch::Receiver<Option<Viewport>>,
) -> VideoResult<()> {
    if !path.is_file() {
        return Err(crate::i18n::text("找不到本地 MP4 文件", "Local MP4 not found").into());
    }
    let Some(initial) = wait_for_viewport(&mut viewport) else {
        return Ok(());
    };
    let _mf = MediaFoundation::start()?;
    let (reader, source) = open_reader(path)?;
    let mut size = cover_extent(source, initial);
    let mut save_resources = initial.save_resources;
    let mut stride = match configure_output(&reader, size) {
        Ok(stride) => stride,
        Err(error) => {
            let fallback = cover_extent(source, Viewport { save_resources: true, ..initial });
            if fallback == size {
                return Err(error);
            }
            size = fallback;
            configure_output(&reader, fallback)?
        }
    };
    let mut resize = None;
    let zero = PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_I8,
                Anonymous: PROPVARIANT_0_0_0 { hVal: 0 },
                ..Default::default()
            }),
        },
    };
    let mut clock: Option<(i64, Instant)> = None;
    let mut next_frame = 0;
    let mut frames_seen = false;
    'decode: while !sender.is_closed() {
        if viewport.has_changed().unwrap_or(true) {
            if viewport.borrow().is_none() {
                // Resume timing from the next decoded sample without catching up
                // the time spent hidden. The reader stays at its current position.
                clock = None;
            }
            let Some(view) = wait_for_viewport(&mut viewport) else {
                return Ok(());
            };
            let requested = cover_extent(source, view);
            save_resources = view.save_resources;
            resize = (size != requested).then_some((requested, Instant::now()));
        }
        if let Some((requested, since)) = resize
            && since.elapsed() >= Duration::from_millis(140)
        {
            match configure_output(&reader, requested) {
                Ok(next_stride) => {
                    stride = next_stride;
                    size = requested;
                }
                Err(error) => {
                    stride = configure_output(&reader, size)
                        .map_err(|restore| crate::ui_format!("无法调整视频分辨率（{error}），恢复原尺寸失败（{restore}）", "Can’t resize video ({error}) or restore its original size ({restore})"))?;
                }
            }
            resize = None;
        }
        let (mut flags, mut timestamp, mut sample) = (0, 0, None);
        unsafe {
            reader.ReadSample(
                VIDEO,
                0,
                None,
                Some(&mut flags),
                Some(&mut timestamp),
                Some(&mut sample),
            )?;
        }
        if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            return Err(crate::i18n::text("Windows 解码器报告视频错误", "Windows reported a video decoding error").into());
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            if !frames_seen {
                return Err(crate::i18n::text("MP4 中没有可播放的视频帧", "No playable frames in the MP4").into());
            }
            frames_seen = false;
            clock = None;
            unsafe {
                reader.SetCurrentPosition(&GUID::zeroed(), &zero)?;
            }
            continue;
        }
        let Some(sample) = sample else { continue };
        frames_seen = true;
        if clock.is_none() {
            next_frame = timestamp;
        }
        let (origin, start) = *clock.get_or_insert_with(|| (timestamp, Instant::now()));
        if timestamp + 1000 < next_frame {
            continue;
        }
        next_frame = timestamp + if save_resources { SAVING_FRAME_INTERVAL } else { FRAME_INTERVAL };
        let ticks = timestamp.saturating_sub(origin).max(0) as u64;
        let time = Duration::from_nanos(ticks.saturating_mul(100));
        while let Some(wait) = time.checked_sub(start.elapsed()) {
            if sender.is_closed() {
                return Ok(());
            }
            if viewport.borrow().is_none() {
                clock = None;
                continue 'decode;
            }
            std::thread::sleep(wait.min(Duration::from_millis(24)));
        }
        if viewport.borrow().is_none() {
            clock = None;
            continue;
        }
        if let Ok(permit) = sender.try_reserve() {
            permit.send(Ok(copy_frame(sample, size.0, size.1, stride)?));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Viewport, cover_extent};

    #[test]
    fn cover_extent_matches_physical_pixels_unless_resource_saving_is_enabled() {
        let viewport = Viewport { pixels: (3840, 2160), save_resources: false };
        assert_eq!(cover_extent((3840, 2160), viewport), (3840, 2160));
        assert_eq!(cover_extent((1920, 1080), viewport), (1920, 1080));
        let saving = Viewport { save_resources: true, ..viewport };
        assert_eq!(cover_extent((3840, 2160), saving), (1280, 720));
        assert_eq!(cover_extent((2160, 3840), saving), (720, 1280));
    }
}
