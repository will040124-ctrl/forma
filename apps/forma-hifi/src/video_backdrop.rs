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
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const FRAME_INTERVAL: i64 = 333_333; // 30 fps in Media Foundation's 100 ns units.

pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
}

pub fn open(
    path: PathBuf,
    viewport: watch::Receiver<(u32, u32)>,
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
        let attributes = attributes.ok_or("无法创建视频解码配置")?;
        attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attributes)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(VIDEO, true)?;

        let native = reader.GetNativeMediaType(VIDEO, 0)?;
        let size = native.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (width, height) = ((size >> 32) as u32, size as u32);
        if width < 2 || height < 2 {
            return Err("视频没有有效的画面尺寸".into());
        }
        Ok((reader, (width, height)))
    }
}

fn cover_extent(source: (u32, u32), viewport: (u32, u32)) -> (u32, u32) {
    let (width, height) = source;
    // Cover the physical viewport without stretching or inventing source pixels.
    let scale = (viewport.0 as f64 / width as f64)
        .max(viewport.1 as f64 / height as f64)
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
            return Err("Windows 解码器未接受背景尺寸".into());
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
    let row_bytes = width as usize * 4;
    let rows = height as usize;
    let mut pixels = vec![0; row_bytes * rows];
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
                start.wrapping_add(first_row_offset),
                default_stride,
                start,
                length as usize,
            );
            buffer.Unlock()?;
            copied?;
        }
    }
    // MF RGB32 is BGRX, while GPUI expects opaque BGRA for this surface.
    pixels[3..]
        .iter_mut()
        .step_by(4)
        .for_each(|alpha| *alpha = 255);
    let image = image::RgbaImage::from_raw(width, height, pixels).ok_or("视频帧尺寸无效")?;
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(image)
    ])))
}

fn copy_rows(
    pixels: &mut [u8],
    row_bytes: usize,
    scanline: *const u8,
    pitch: i32,
    start: *const u8,
    length: usize,
) -> VideoResult<()> {
    let row_count = pixels.len() / row_bytes;
    let first = (scanline as usize)
        .checked_sub(start as usize)
        .ok_or("视频帧首行无效")?;
    let last = first
        .checked_add_signed(pitch as isize * (row_count - 1) as isize)
        .ok_or("视频帧末行无效")?;
    if start.is_null()
        || (pitch.unsigned_abs() as usize) < row_bytes
        || first.max(last).saturating_add(row_bytes) > length
    {
        return Err("视频帧缓冲区不完整".into());
    }
    // The first and last scan lines have been checked against the locked buffer.
    for (index, row) in pixels.chunks_exact_mut(row_bytes).enumerate() {
        let offset = (first as isize + pitch as isize * index as isize) as usize;
        row.copy_from_slice(unsafe { std::slice::from_raw_parts(start.add(offset), row_bytes) });
    }
    Ok(())
}

fn play(
    path: &Path,
    sender: &mpsc::Sender<BackgroundFrame>,
    mut viewport: watch::Receiver<(u32, u32)>,
) -> VideoResult<()> {
    if !path.is_file() {
        return Err("找不到本地 MP4 文件".into());
    }
    let _mf = MediaFoundation::start()?;
    let (reader, source) = open_reader(path)?;
    let mut size = cover_extent(source, *viewport.borrow_and_update());
    let mut stride = configure_output(&reader, size)?;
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
    while !sender.is_closed() {
        if viewport.has_changed().unwrap_or(false) {
            let requested = cover_extent(source, *viewport.borrow_and_update());
            resize = (size != requested).then_some((requested, Instant::now()));
        }
        if let Some((requested, since)) = resize
            && since.elapsed() >= Duration::from_millis(140)
        {
            stride = configure_output(&reader, requested)?;
            size = requested;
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
            return Err("Windows 解码器报告视频错误".into());
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            if clock.take().is_none() {
                return Err("MP4 中没有可播放的视频帧".into());
            }
            unsafe {
                reader.SetCurrentPosition(&GUID::zeroed(), &zero)?;
            }
            continue;
        }
        let Some(sample) = sample else { continue };
        if clock.is_none() {
            next_frame = timestamp;
        }
        let (origin, start) = *clock.get_or_insert_with(|| (timestamp, Instant::now()));
        if timestamp + 1000 < next_frame {
            continue;
        }
        next_frame = timestamp + FRAME_INTERVAL;
        let ticks = timestamp.saturating_sub(origin).max(0) as u64;
        let time = Duration::from_nanos(ticks.saturating_mul(100));
        while let Some(wait) = time.checked_sub(start.elapsed()) {
            if sender.is_closed() {
                return Ok(());
            }
            std::thread::sleep(wait.min(Duration::from_millis(24)));
        }
        if let Ok(permit) = sender.try_reserve() {
            permit.send(Ok(copy_frame(sample, size.0, size.1, stride)?));
        }
    }
    Ok(())
}
