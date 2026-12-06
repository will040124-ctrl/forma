# Forma HiFi 音乐播放器 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在 Forma UI（Rust + GPUI）上实现一个真实出声的本地 HiFi 音乐播放器：无损解码、WASAPI 独占 bit-perfect 输出、无缝切歌、空间化音乐库浏览、Aether 材质浮层与弹簧动效。

**Architecture:** 三个新单元：`crates/forma-audio`（解码线程 → 条件变量环形缓冲 → 输出线程，位置由已消费帧数推导，与 UI 完全解耦、可 headless 测试）、`crates/forma-library`（lofty 标签 + 封面 + 递归扫描 + LRC/逐字歌词解析，不依赖 GPUI）、`apps/forma-hifi`（GPUI 外壳：首页【内嵌专辑空间画布】/ 音乐库 / 正在播放【封面/歌词双视图】+ 常驻底部播放条）。UI 只读 `Engine::snapshot()` 与抽头样本，不碰音频线程内部。歌词舞台为类 folia 的行聚焦 + 逐字裁切点亮，用本库弹簧驱动；时间轴分层参考 Folia-rust 的 `folia-lyrics`（lrc → sentences/paragraphs/graphemes → clock/align → layout），**不抄其 AGPL 代码**。

**Tech Stack:** Rust edition 2024 / stable MSVC Windows；`gpui-pre =0.3.14`（vendor patch）；`symphonia =0.6.1`（MPL-2.0）、`wasapi =0.28`（MIT）、`lofty =0.25`（MIT/Apache）、`realfft =3.5`（MIT）、`image =0.25`；forma-ui 全层组件。

**Spec:** 设计示意 [docs/hifi-mockup.html](../../hifi-mockup.html)（空间/材质/动效交互原型）；约束来自 [docs/design-usage.md](../../design-usage.md) 与 [docs/library-usage.md](../../library-usage.md)。

## Global Constraints

- 工具链：stable Rust ≥1.92，edition 2024，Windows MSVC；GPUI 固定 `gpui-pre =0.3.14` + `[patch.crates-io]` vendor（见根 Cargo.toml），不得升级。
- 许可证（用户已确认开源并直接复用 Folia-rust）：**`apps/forma-hifi` 许可以 `AGPL-3.0-only` 发布**（因其链接 AGPL 的 folia-lyrics/folia-core）；`crates/forma-*` 与 `forma-audio`/`forma-library` 保持 Apache-2.0（Apache 代码可并入 AGPL 作品）。app 目录附 `LICENSE`（AGPL-3.0 全文）与 `NOTICE.md`（Folia-rust 署名 + 上游 rev + 其余第三方声明）。**AGPL 代码只允许出现在 app crate**，不得进入 Apache 的 crates。仍禁止 GPL/LGPL 来源（termusic、CamillaDSP、cue_sheet、replaygain、libcue）。symphonia MPL-2.0 仅调用 API 无义务；wasapi/lofty/realfft MIT 保留署名。
- Folia-rust 复用方式：git 依赖钉 rev `cdb110dcd54db5cc41c1052f866d1ddac1a044d3`（2026-11-30 main），只取 `folia-lyrics` + `folia-core`；不取 folia-render/folia-ui/cryoglyph（wgpu 渲染栈，与 GPUI 不兼容）。渲染仍用本库弹簧 + 裁切双绘。
- 复用代价（如实记录）：`icu_segmenter` 会带入 ICU4X 数据，二进制体积约 +10–20 MB；若实测不可接受，回退方案为仅复用其 lrc/clock 解析思路、grapheme 改用 workspace 已有的 `unicode-segmentation`（需把相应文件以 AGPL 保留于 app crate）。
- 歌词时钟：一律用 `Engine::snapshot().position`（已消费帧数/采样率），禁止墙钟或独立计时器；seek 后歌词立即重对齐。
- 依赖精确版本：`symphonia = { version = "=0.6.1", features = ["mp3","alac","aac","isomp4"] }`、`wasapi = "=0.28.0"`、`lofty = "=0.25.5"`、`realfft = "=3.5.1"`、`image = "0.25"`。不引入 rodio/cpal/kira（仅共享混音，非 bit-perfect）、不引入 souvlaki/rubato/ebur128（YAGNI）。
- UI token：颜色/圆角/字号一律 `ControlPalette::{DARK,LIGHT}` + `ControlMetrics::DEFAULT`；字号 11/13/15/20/30/44；间距 4 的倍数；正文 ≥13。
- 焦点：一个可聚焦实例一个 `FocusHandle`，用 `FocusBank::get(key, cx)`；禁止共享 handle。
- 材质：只用于浮层/专注态（队列抽屉、输出 Dialog、空间详情面）；内容卡实心 `card`；一次只一层材质。
- 动效：弹簧必须在 `render()` 内 `step(dt)` 并在未收敛时 `window.request_animation_frame()`；支持 `ControlMotion::REDUCED` / reduce-motion 直接落目标；禁止装饰性循环动画。
- 音频诚实：输出模式如实上报（Exclusive/Shared）；独占失败回退共享并在 UI 标注，不假装 bit-perfect；播放位置 = 已消费帧数 / 采样率，不用墙钟。
- 文案中文；错误态有可见文案；空状态说明原因与下一步。
- wasapi/symphonia 的个别方法签名以 docs.rs 0.28.0 / 0.6.1 为准；若编译报签名不符，按编译器修正调用点，**不得改变本计划的线程/缓冲架构**。

## File Structure

| 文件 | 职责 |
|---|---|
| `crates/forma-audio/Cargo.toml` | 新 crate；symphonia / wasapi(windows) / realfft |
| `crates/forma-audio/src/lib.rs` | 重导出 + `AudioSpec`/`OutputMode`/错误类型 |
| `crates/forma-audio/src/ring.rs` | `SharedRing`：Mutex+Condvar SPSC 环，push 阻塞 / pop 非阻塞 |
| `crates/forma-audio/src/bands.rs` | realfft → 48 段对数频带归一化 |
| `crates/forma-audio/src/decode.rs` | symphonia probe / Decoder / seek / 交错 f32 转换 |
| `crates/forma-audio/src/sink.rs` | `Sink` trait + `NullSink`（headless 测试与无设备回退） |
| `crates/forma-audio/src/wasapi_sink.rs` | `WasapiSink`：独占优先、共享回退、按曲目重开流 |
| `crates/forma-audio/src/engine.rs` | 解码线程 + 输出线程 + 命令通道 + `Snapshot` + 抽头 |
| `crates/forma-library/Cargo.toml` | 新 crate；lofty / image / forma-audio |
| `crates/forma-library/src/lib.rs` | `Track`/`Cover` 类型 |
| `crates/forma-library/src/scan.rs` | 递归扫描 + 标签读取 + 文件名回退 |
| `crates/forma-library/src/cover.rs` | 内嵌封面解码 + 等比缩放 RGBA |
| `crates/forma-library/src/lyrics.rs` | 歌词**来源提取**（不解析）：侧车 .lrc/.vtt/.ttml/.yrc/.qrc/.krc + lofty 内嵌；`lyrics_source -> LyricSource` |
| `apps/forma-hifi/Cargo.toml` | 新 app；forma-ui / forma-audio / forma-library |
| `apps/forma-hifi/src/main.rs` | 入口 + 窗口 + `Render` 总装 + 帧时钟 |
| `apps/forma-hifi/src/state.rs` | `AppState`：引擎句柄、库、页面、焦点库、主题/材质/动效选择 |
| `apps/forma-hifi/src/shell.rs` | 顶栏弹性导航 + 搜索 + 输出选择 + 底部播放条 + 状态栏 |
| `apps/forma-hifi/src/home.rs` | 首页：继续播放 hero / 概览 / 专辑入口 / 最近添加 |
| `apps/forma-hifi/src/library_page.rs` | 库页：过滤 chips + 虚拟化列表/表格 |
| `apps/forma-hifi/src/stage_page.rs` | 播放页：封面/规格五格/信号链/频谱/传输/材质队列 |
| `apps/forma-hifi/src/spatial_page.rs` | **首页内嵌**专辑空间画布：`SpatialStage` 语义缩放 + 材质详情 + HUD（不单独成页） |
| `apps/forma-hifi/src/lyrics_page.rs` | 歌词舞台：行聚焦弹簧 + 逐字裁切点亮 + 封面/歌词视图切换 |
| `apps/forma-hifi/src/settings.rs` | 输出 Dialog（材质浮层 + `OverlayState`） |
| `apps/forma-hifi/src/visual.rs` | `Spectrum` 自定义 Element + `PeakHold`（已存在草稿，纳入 crate） |

---

### Task 1: forma-audio 环形缓冲与频谱频带（headless）

**Files:**
- Create: `crates/forma-audio/Cargo.toml`, `crates/forma-audio/src/lib.rs`, `crates/forma-audio/src/ring.rs`, `crates/forma-audio/src/bands.rs`
- Modify: 根 `Cargo.toml`（workspace members + workspace.dependencies 增加 forma-audio 依赖项）
- Test: `crates/forma-audio/src/ring.rs` 与 `bands.rs` 内 `#[cfg(test)]`

**Interfaces:**
- Produces: `SharedRing::new(cap_samples: usize) -> Arc<SharedRing>`；`push_blocking(&self, &[f32])`；`pop_try(&self, &mut [f32]) -> usize`；`clear(&self)`；`len(&self) -> usize`；`close(&self)`。`bands::BANDS: usize = 48`；`bands::compute(mono: &[f32], sample_rate: u32, out: &mut [f32])`。

- [ ] **Step 1: 建 crate 与 workspace 接线**

`crates/forma-audio/Cargo.toml`：
```toml
[package]
name = "forma-audio"
version.workspace = true
edition.workspace = true
license.workspace = true

[dependencies]
symphonia = { version = "=0.6.1", features = ["mp3", "alac", "aac", "isomp4"] }
realfft = "=3.5.1"

[target.'cfg(windows)'.dependencies]
wasapi = "=0.28.0"
```
根 `Cargo.toml`：members 增加 `"crates/forma-audio"`；`[workspace.dependencies]` 增加 `forma-audio = { path = "crates/forma-audio" }`。

- [ ] **Step 2: 写失败测试（ring）**

`ring.rs` 测试模块：
```rust
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn push_pop_roundtrip() {
        let r = SharedRing::new(8);
        r.push_blocking(&[1.0, 2.0, 3.0, 4.0]);
        let mut out = [0.0f32; 4];
        assert_eq!(r.pop_try(&mut out), 4);
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(r.pop_try(&mut out), 0);
    }
    #[test]
    fn clear_empties() {
        let r = SharedRing::new(8);
        r.push_blocking(&[0.5; 6]);
        r.clear();
        assert_eq!(r.len(), 0);
    }
    #[test]
    fn push_blocks_until_consumed() {
        let r = SharedRing::new(4);
        r.push_blocking(&[0.0; 4]);
        let r2 = r.clone();
        let h = std::thread::spawn(move || { r2.push_blocking(&[1.0; 4]); });
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(!h.is_finished(), "push must wait for space");
        let mut out = [0.0f32; 4];
        assert_eq!(r.pop_try(&mut out), 4);
        h.join().unwrap();
        assert_eq!(r.len(), 4);
    }
}
```

- [ ] **Step 3: 运行确认失败**

Run: `cargo test -p forma-audio ring`
Expected: FAIL（`SharedRing` 未定义）。

- [ ] **Step 4: 实现 ring.rs**

```rust
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

struct Inner { buf: VecDeque<f32>, closed: bool }

pub struct SharedRing { inner: Mutex<Inner>, space: Condvar, cap: usize }

impl SharedRing {
    pub fn new(cap: usize) -> Arc<Self> {
        Arc::new(Self { inner: Mutex::new(Inner { buf: VecDeque::new(), closed: false }), space: Condvar::new(), cap })
    }
    /// 解码线程调用：满时等待，绝不丢样本。
    pub fn push_blocking(&self, samples: &[f32]) {
        let mut g = self.inner.lock().unwrap();
        let mut i = 0;
        while i < samples.len() {
            while g.buf.len() >= self.cap && !g.closed {
                g = self.space.wait(g).unwrap();
            }
            if g.closed { return; }
            let n = (self.cap - g.buf.len()).min(samples.len() - i);
            g.buf.extend(&samples[i..i + n]);
            i += n;
        }
    }
    /// 输出线程调用：非阻塞；不足部分补静音并返回实际取到的样本数。
    pub fn pop_try(&self, out: &mut [f32]) -> usize {
        let Ok(mut g) = self.inner.try_lock() else { return 0 };
        let n = g.buf.len().min(out.len());
        for (dst, src) in out.iter_mut().zip(g.buf.drain(..n)) { *dst = src; }
        for dst in out.iter_mut().skip(n) { *dst = 0.0; }
        self.space.notify_one();
        n
    }
    pub fn clear(&self) { self.inner.lock().unwrap().buf.clear(); self.space.notify_one(); }
    pub fn len(&self) -> usize { self.inner.lock().unwrap().buf.len() }
    pub fn close(&self) { self.inner.lock().unwrap().closed = true; self.space.notify_all(); }
}
```

- [ ] **Step 5: 写失败测试（bands）**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    fn sine(freq: f32, rate: u32, n: usize) -> Vec<f32> {
        (0..n).map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin()).collect()
    }
    #[test]
    fn silence_is_zero() {
        let mut out = [0.0f32; BANDS];
        compute(&vec![0.0; 2048], 48000, &mut out);
        assert!(out.iter().all(|&v| v < 0.02));
    }
    #[test]
    fn tone_lands_in_its_band() {
        let mut out = [0.0f32; BANDS];
        compute(&sine(1000.0, 48000, 4096), 48000, &mut out);
        let peak = out.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).unwrap().0;
        // 1 kHz 落在对数刻度中段；相邻 band 明显更低
        assert!(out[peak] > 0.5, "peak band {} too low: {:?}", peak, out);
        assert!(out[peak] > out[peak.saturating_sub(4)] * 1.5);
    }
}
```

- [ ] **Step 6: 运行确认失败 → 实现 bands.rs → 通过**

```rust
use realfft::RealFftPlanner;
pub const BANDS: usize = 48;
const N: usize = 2048;
const F_MIN: f32 = 40.0;
const F_MAX: f32 = 16000.0;

pub fn compute(mono: &[f32], sample_rate: u32, out: &mut [f32]) {
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N);
    let mut input = vec![0.0f32; N];
    let take = mono.len().min(N);
    let start = mono.len().saturating_sub(N);
    for (dst, src) in input.iter_mut().zip(&mono[start..start + take]) {
        // Hann 窗，抑制谱泄漏
        let i = dst as *const f32 as usize; // placeholder removed below
        let _ = i;
        *dst = *src;
    }
    for (i, v) in input.iter_mut().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (N - 1) as f32).cos();
        *v *= w;
    }
    let mut spectrum = fft.make_output_vec();
    let _ = fft.process(&mut input, &mut spectrum);
    let bin_hz = sample_rate as f32 / N as f32;
    for (b, dst) in out.iter_mut().enumerate().take(BANDS) {
        let f0 = F_MIN * (F_MAX / F_MIN).powf(b as f32 / BANDS as f32);
        let f1 = F_MIN * (F_MAX / F_MIN).powf((b + 1) as f32 / BANDS as f32);
        let k0 = ((f0 / bin_hz) as usize).max(1);
        let k1 = (((f1 / bin_hz) as usize).max(k0 + 1)).min(spectrum.len() - 1);
        let mut acc = 0.0f32;
        for k in k0..=k1 {
            let c = spectrum[k];
            acc += (c.re * c.re + c.im * c.im).sqrt();
        }
        let mag = acc / (k1 - k0 + 1) as f32 / (N as f32 / 4.0);
        let db = 20.0 * mag.max(1e-7).log10();
        *dst = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    }
}
```
（实现时删除上面标注 placeholder 的两行——它们只是占位说明，最终代码只保留 Hann 窗循环。）
Run: `cargo test -p forma-audio` → Expected: 5 passed。

- [ ] **Step 7: Commit**

```bash
git add crates/forma-audio Cargo.toml
git commit -m "feat(audio): lock-free-consumer ring buffer and log-spaced FFT bands"
```

---

### Task 2: symphonia 解码与采样级 seek

**Files:**
- Create: `crates/forma-audio/src/decode.rs`
- Modify: `crates/forma-audio/src/lib.rs`（`mod decode; pub use decode::*;`）
- Test: `decode.rs` 内测试（自生成 WAV fixture，不依赖外部文件）

**Interfaces:**
- Consumes: Task 1 的 crate 骨架。
- Produces: `AudioSpec { sample_rate: u32, channels: u16, bit_depth: u16, codec: String }`（Clone/Debug/PartialEq）；`probe(path: &Path) -> Result<Probe, DecodeError>`，`Probe { spec, duration: f64 }`；`Decoder::open(path) -> Result<Decoder, DecodeError>`；`Decoder::next_chunk(&mut self, out: &mut Vec<f32>) -> Result<bool, DecodeError>`（true=EOF）；`Decoder::seek(&mut self, secs: f64) -> Result<(), DecodeError>`；`Decoder::spec() -> &AudioSpec`；`Decoder::duration() -> f64`。

- [ ] **Step 1: 写失败测试**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    fn write_wav(path: &std::path::Path, rate: u32, secs: f32) {
        let n = (rate as f32 * secs) as usize;
        let mut data = Vec::with_capacity(n * 4);
        for i in 0..n {
            let v = ((2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin() * 12000.0) as i16;
            data.extend_from_slice(&v.to_le_bytes());
            data.extend_from_slice(&v.to_le_bytes());
        }
        let mut f = std::fs::File::create(path).unwrap();
        use std::io::Write;
        let byte_rate = rate * 4;
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data.len() as u32).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&rate.to_le_bytes()).unwrap();
        f.write_all(&byte_rate.to_le_bytes()).unwrap();
        f.write_all(&4u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
        f.write_all(&data).unwrap();
    }
    #[test]
    fn probe_reads_spec_and_duration() {
        let dir = std::env::temp_dir().join("forma_audio_probe");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.wav");
        write_wav(&p, 44100, 0.25);
        let pr = probe(&p).unwrap();
        assert_eq!(pr.spec.sample_rate, 44100);
        assert_eq!(pr.spec.channels, 2);
        assert_eq!(pr.spec.bit_depth, 16);
        assert!((pr.duration - 0.25).abs() < 0.01);
    }
    #[test]
    fn decode_frame_count_and_seek() {
        let dir = std::env::temp_dir().join("forma_audio_decode");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("b.wav");
        write_wav(&p, 44100, 0.25);
        let mut d = Decoder::open(&p).unwrap();
        let mut all = Vec::new();
        while !d.next_chunk(&mut all).unwrap() {}
        assert!((all.len() / 2 - 11025).abs() <= 2, "frames {}", all.len() / 2);
        d.seek(0.1).unwrap();
        let mut chunk = Vec::new();
        d.next_chunk(&mut chunk).unwrap();
        // 0.1s 处 440Hz 相位 ≈ sin(2π*44) ≈ 0；首帧应接近 0 而非 0.0s 处的 0 相位导数最大点
        assert!(chunk[0].abs() < 0.35, "seek landed at wrong phase: {}", chunk[0]);
    }
}
```

- [ ] **Step 2: 运行确认失败**

Run: `cargo test -p forma-audio decode` → Expected: FAIL（未定义）。

- [ ] **Step 3: 实现 decode.rs**

```rust
use std::fs::File;
use std::path::Path;
use symphonia::core::audio::AudioBufferRef;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

#[derive(Clone, Debug, PartialEq)]
pub struct AudioSpec { pub sample_rate: u32, pub channels: u16, pub bit_depth: u16, pub codec: String }
#[derive(Clone, Debug)]
pub struct Probe { pub spec: AudioSpec, pub duration: f64 }
#[derive(Debug)]
pub enum DecodeError { Io(String), Unsupported, Decode(String) }

fn open_reader(path: &Path) -> Result<(Box<dyn symphonia::core::formats::FormatReader>, AudioSpec, f64), DecodeError> {
    let file = File::open(path).map_err(|e| DecodeError::Io(e.to_string()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) { hint.with_extension(ext); }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| DecodeError::Decode(e.to_string()))?;
    let reader = probed.format;
    let track = reader.default_track().ok_or(DecodeError::Unsupported)?;
    let p = &track.codec_params;
    let spec = AudioSpec {
        sample_rate: p.sample_rate.unwrap_or(44100),
        channels: p.channels.map(|c| c.count() as u16).unwrap_or(2),
        bit_depth: p.bits_per_sample.unwrap_or(16) as u16,
        codec: symphonia::core::codecs::codec_type_to_string(p.codec),
    };
    let duration = match (p.n_frames, p.sample_rate) {
        (Some(n), Some(r)) => n as f64 / r as f64,
        _ => 0.0,
    };
    Ok((reader, spec, duration))
}

pub fn probe(path: &Path) -> Result<Probe, DecodeError> {
    let (_, spec, duration) = open_reader(path)?;
    Ok(Probe { spec, duration })
}

pub struct Decoder {
    reader: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track_id: u32,
    spec: AudioSpec,
    duration: f64,
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Self, DecodeError> {
        let (reader, spec, duration) = open_reader(path)?;
        let track = reader.default_track().ok_or(DecodeError::Unsupported)?;
        if track.codec_params.codec == CODEC_TYPE_NULL { return Err(DecodeError::Unsupported); }
        let decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|e| DecodeError::Decode(e.to_string()))?;
        Ok(Self { reader, decoder, track_id: track.id, spec, duration })
    }
    pub fn spec(&self) -> &AudioSpec { &self.spec }
    pub fn duration(&self) -> f64 { self.duration }
    /// 追加交错 f32；返回 true 表示流结束。
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<bool, DecodeError> {
        loop {
            let packet = match self.reader.next_packet() {
                Ok(p) => p,
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(true),
                Err(e) => return Err(DecodeError::Decode(e.to_string())),
            };
            if packet.track_id() != self.track_id { continue; }
            let buf = match self.decoder.decode(&packet) {
                Ok(b) => b,
                Err(SymError::DecodeError(_)) => continue,
                Err(e) => return Err(DecodeError::Decode(e.to_string())),
            };
            push_interleaved(&buf, out);
            return Ok(false);
        }
    }
    pub fn seek(&mut self, secs: f64) -> Result<(), DecodeError> {
        let ts = (secs * self.spec.sample_rate as f64) as u64;
        self.reader.seek(SeekMode::Accurate, SeekTo::Time { time: secs.into(), track_id: Some(self.track_id) })
            .map_err(|e| DecodeError::Decode(e.to_string()))?;
        let _ = ts;
        self.decoder.reset();
        Ok(())
    }
}

fn push_interleaved(buf: &AudioBufferRef, out: &mut Vec<f32>) {
    use symphonia::core::audio::AudioBufferRef as R;
    let frames = buf.frames();
    let ch = buf.spec().channels.count();
    let base = out.len();
    out.resize(base + frames * ch, 0.0);
    let dst = &mut out[base..];
    match buf {
        R::F32(b) => { let p = b.planes().planes(); for f in 0..frames { for c in 0..ch { dst[f * ch + c] = p[c][f]; } } }
        R::S16(b) => { let p = b.planes().planes(); for f in 0..frames { for c in 0..ch { dst[f * ch + c] = p[c][f].0 as f32 / 32768.0; } } }
        R::S24(b) => { let p = b.planes().planes(); for f in 0..frames { for c in 0..ch { dst[f * ch + c] = p[c][f].0 as f32 / 8_388_608.0; } } }
        R::S32(b) => { let p = b.planes().planes(); for f in 0..frames { for c in 0..ch { dst[f * ch + c] = p[c][f].0 as f32 / 2_147_483_648.0; } } }
        _ => { for v in dst.iter_mut() { *v = 0.0; } }
    }
}
```
若 0.6.1 的 `AudioBufferRef` 变体/`planes()` 路径与上述不符，按编译器修正匹配臂与访问路径，**转换算式（/32768、/8388608、/2147483648）不变**。`codec_type_to_string` 若不存在则用 `format!("{:?}", p.codec)`。

- [ ] **Step 4: 运行通过**

Run: `cargo test -p forma-audio` → Expected: 7 passed。

- [ ] **Step 5: Commit**

```bash
git add crates/forma-audio
git commit -m "feat(audio): symphonia probe, decode and sample-accurate seek"
```

---

### Task 3: Sink 抽象 + WASAPI 独占/共享 + 引擎线程（无缝切歌）

**Files:**
- Create: `crates/forma-audio/src/sink.rs`, `crates/forma-audio/src/wasapi_sink.rs`, `crates/forma-audio/src/engine.rs`
- Modify: `crates/forma-audio/src/lib.rs`
- Test: `engine.rs` 内测试（NullSink，headless）

**Interfaces:**
- Consumes: `SharedRing`（Task 1）、`Decoder`/`AudioSpec`（Task 2）。
- Produces: `trait Sink: Send + 'static { fn open(&mut self, spec: &AudioSpec) -> Result<(), String>; fn pump(&mut self, ring: &SharedRing, frames: usize) -> usize; fn mode(&self) -> OutputMode; fn close(&mut self); }`；`NullSink::new() -> NullSink`（`written: Arc<AtomicU64>` 公开字段）；`WasapiSink::new() -> WasapiSink`；`enum OutputMode { Exclusive, Shared }`；`Engine::spawn(sink: Box<dyn Sink>) -> Engine`；`Engine::command(Command)`；`Engine::snapshot() -> Snapshot`；`Engine::tap_mono(&self, out: &mut Vec<f32>)`；`enum Command { Play(PathBuf), QueueNext(PathBuf), Pause, Resume, Seek(f64), Stop, Volume(f32) }`；`Snapshot { playing, position, duration, spec, mode, buffered, underruns, volume, track, ended }`。

- [ ] **Step 1: 写失败测试（引擎行为）**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("forma_engine");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.wav");
        if !p.exists() { crate::decode::tests_support::write_wav(&p, 44100, 0.3); }
        p
    }
    fn wait_until(mut f: impl FnMut() -> bool) {
        for _ in 0..200 { if f() { return; } std::thread::sleep(std::time::Duration::from_millis(10)); }
        panic!("condition never held");
    }
    #[test]
    fn play_pause_seek_and_gapless() {
        let sink = NullSink::new();
        let written = sink.written.clone();
        let e = Engine::spawn(Box::new(sink));
        e.command(Command::Play(fixture()));
        wait_until(|| e.snapshot().position > 0.05);
        let s = e.snapshot();
        assert!(s.playing && s.spec.sample_rate == 44100);
        e.command(Command::Pause);
        let p0 = e.snapshot().position;
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert!((e.snapshot().position - p0).abs() < 1e-6, "pause must freeze position");
        e.command(Command::Resume);
        e.command(Command::Seek(0.15));
        wait_until(|| (e.snapshot().position - 0.15).abs() < 0.03);
        // 无缝：预挂下一首，等第一首自然结束
        let next = fixture();
        e.command(Command::QueueNext(next.clone()));
        wait_until(|| e.snapshot().track == next && e.snapshot().position < 0.1);
        assert!(written.load(std::sync::atomic::Ordering::Relaxed) > 44100 / 2);
        e.command(Command::Stop);
    }
}
```
（`decode::tests_support::write_wav` 为 Task 2 测试 helper 提升为 `#[doc(hidden)] pub mod tests_support`。）

- [ ] **Step 2: 运行确认失败**

Run: `cargo test -p forma-audio engine` → Expected: FAIL。

- [ ] **Step 3: 实现 sink.rs（NullSink）**

```rust
use crate::{AudioSpec, OutputMode, SharedRing};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub trait Sink: Send + 'static {
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String>;
    fn pump(&mut self, ring: &SharedRing, frames: usize) -> usize;
    fn mode(&self) -> OutputMode;
    fn close(&mut self);
}

pub struct NullSink { pub written: Arc<AtomicU64>, rate: u32 }
impl NullSink {
    pub fn new() -> Self { Self { written: Arc::new(AtomicU64::new(0)), rate: 44100 } }
}
impl Sink for NullSink {
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String> { self.rate = spec.sample_rate; Ok(()) }
    fn pump(&mut self, ring: &SharedRing, frames: usize) -> usize {
        let mut buf = vec![0.0f32; frames * 2];
        let n = ring.pop_try(&mut buf);
        self.written.fetch_add((n / 2) as u64, Ordering::Relaxed);
        // 模拟设备时钟：按采样率消费
        std::thread::sleep(std::time::Duration::from_secs_f64(frames as f64 / self.rate as f64));
        n / 2
    }
    fn mode(&self) -> OutputMode { OutputMode::Shared }
    fn close(&mut self) {}
}
```

- [ ] **Step 4: 实现 wasapi_sink.rs（独占优先）**

```rust
#![cfg(windows)]
use crate::{AudioSpec, OutputMode, SharedRing, Sink};
use wasapi::{initialize_mta, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

pub struct WasapiSink {
    client: Option<wasapi::AudioClient>,
    render: Option<wasapi::AudioRenderClient>,
    mode: OutputMode,
    channels: usize,
    period_frames: u32,
}
impl WasapiSink {
    pub fn new() -> Self { Self { client: None, render: None, mode: OutputMode::Shared, channels: 2, period_frames: 480 } }
}
impl Sink for WasapiSink {
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String> {
        initialize_mta().ok().map_err(|e| format!("{e:?}"))?;
        let device = DeviceEnumerator::new().map_err(|e| format!("{e:?}"))?
            .get_default_device(Direction::Render).map_err(|e| format!("{e:?}"))?;
        let mut client = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
        let fmt = WaveFormat::new(32, 32, SampleType::Float, spec.sample_rate, spec.channels as usize, None);
        // 独占：先问设备是否接受该格式（含 1/2 声道与掩码 quirks）
        let exclusive = client.is_supported_exclusive_with_quirks(&fmt).is_ok();
        let (mode, stream) = if exclusive {
            let period = client.calculate_aligned_period_near(100_000, None, &fmt).map_err(|e| format!("{e:?}"))?;
            (OutputMode::Exclusive, StreamMode::PollingExclusive { buffer_duration_hns: period * 4, period_hns: period })
        } else {
            let mix = client.get_mixformat().map_err(|e| format!("{e:?}"))?;
            let (def, _) = client.get_device_period().map_err(|e| format!("{e:?}"))?;
            (OutputMode::Shared, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: def })
        };
        let fmt = if exclusive { fmt } else { client.get_mixformat().map_err(|e| format!("{e:?}"))? };
        client.initialize_client(&fmt, Direction::Render, stream, None).map_err(|e| format!("{e:?}"))?;
        self.period_frames = client.get_buffer_size().map_err(|e| format!("{e:?}"))? / 2;
        self.render = Some(client.get_audiorenderclient().map_err(|e| format!("{e:?}"))?);
        client.start_stream().map_err(|e| format!("{e:?}"))?;
        self.client = Some(client);
        self.mode = mode;
        self.channels = spec.channels as usize;
        Ok(())
    }
    fn pump(&mut self, ring: &SharedRing, frames: usize) -> usize {
        let (Some(client), Some(render)) = (self.client.as_ref(), self.render.as_mut()) else { return 0 };
        let avail = client.get_available_space_in_frames().unwrap_or(0) as usize;
        let n = avail.min(frames);
        if n == 0 { return 0; }
        let mut interleaved = vec![0.0f32; n * self.channels];
        let got = ring.pop_try(&mut interleaved) / self.channels;
        if got < n { for v in interleaved[got * self.channels..].iter_mut() { *v = 0.0; } }
        // float32 LE 字节写入设备缓冲
        let bytes: Vec<u8> = interleaved[..got * self.channels].iter().flat_map(|f| f.to_le_bytes()).collect();
        if let Ok(buf) = render.get_buffer(got as u32) {
            let copy = bytes.len().min(buf.len());
            buf[..copy].copy_from_slice(&bytes[..copy]);
            let _ = render.release_buffer(got as u32, wasapi::BufferFlags::none());
        }
        if self.mode == OutputMode::Shared {
            // 共享事件驱动：等待设备事件而非睡满周期
            if let Ok(h) = client.set_get_eventhandle() { let _ = h.wait_for_event(100); }
        } else {
            std::thread::sleep(std::time::Duration::from_secs_f64(n as f64 / 48000.0));
        }
        got
    }
    fn mode(&self) -> OutputMode { self.mode }
    fn close(&mut self) {
        if let Some(c) = self.client.take() { let _ = c.stop_stream(); }
        self.render = None;
    }
}
```
注意：独占按曲目采样率重开流由 engine 在 spec 变化时 `close()+open()` 完成；共享模式 `autoconvert:true` 由系统重采样，UI 必须标注非 bit-perfect。`get_buffer/release_buffer/wait_for_event` 签名以 docs.rs 为准修正。

- [ ] **Step 5: 实现 engine.rs（双线程 + 命令 + 抽头）**

```rust
use crate::decode::Decoder;
use crate::{AudioSpec, OutputMode, SharedRing, Sink};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};

pub enum Command { Play(PathBuf), QueueNext(PathBuf), Pause, Resume, Seek(f64), Stop, Volume(f32) }
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub playing: bool, pub position: f64, pub duration: f64, pub spec: AudioSpec,
    pub mode: OutputMode, pub buffered: f32, pub underruns: u64, pub volume: f32,
    pub track: PathBuf, pub ended: bool,
}
struct Shared {
    ring: Arc<SharedRing>,
    playing: AtomicBool,
    frames: AtomicU64,
    generation: AtomicU64,
    underruns: AtomicU64,
    state: Mutex<State>,
    tap: Mutex<Vec<f32>>,
}
#[derive(Clone)]
struct State { spec: AudioSpec, duration: f64, mode: OutputMode, volume: f32, track: PathBuf, ended: bool }

pub struct Engine { tx: mpsc::Sender<Command>, shared: Arc<Shared> }

impl Engine {
    pub fn spawn(mut sink: Box<dyn Sink>) -> Engine {
        let (tx, rx) = mpsc::channel::<Command>();
        let ring = SharedRing::new(48000 * 2 / 2); // 0.5 s @48k stereo
        let shared = Arc::new(Shared {
            ring: ring.clone(),
            playing: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            state: Mutex::new(State { spec: AudioSpec { sample_rate: 44100, channels: 2, bit_depth: 16, codec: String::new() }, duration: 0.0, mode: OutputMode::Shared, volume: 0.8, track: PathBuf::new(), ended: false }),
            tap: Mutex::new(Vec::new()),
        });
        // 输出线程：唯一消费者，位置只由它推进
        {
            let shared = shared.clone();
            let ring = ring.clone();
            std::thread::spawn(move || {
                let mut acc: u64 = 0;
                loop {
                    if !shared.playing.load(Ordering::Relaxed) { std::thread::sleep(std::time::Duration::from_millis(5)); continue; }
                    let rate = shared.state.lock().unwrap().spec.sample_rate.max(8000);
                    let frames = (rate as usize / 100).max(64); // ~10 ms
                    let got = sink.pump(&ring, frames);
                    if got == 0 { shared.underruns.fetch_add(1, Ordering::Relaxed); }
                    acc += got as u64;
                    shared.frames.store(acc, Ordering::Relaxed);
                }
            });
        }
        // 解码线程：唯一生产者
        {
            let shared = shared.clone();
            std::thread::spawn(move || {
                let mut dec: Option<Decoder> = None;
                let mut next: Option<PathBuf> = None;
                let mut pending_seek: Option<f64> = None;
                loop {
                    while let Ok(cmd) = rx.try_recv() {
                        match cmd {
                            Command::Play(p) => { dec = Decoder::open(&p).ok(); next = None; pending_seek = None;
                                if let Some(d) = &dec { let mut st = shared.state.lock().unwrap();
                                    st.spec = d.spec().clone(); st.duration = d.duration(); st.track = p; st.ended = false; }
                                shared.ring.clear(); shared.frames.store(0, Ordering::Relaxed);
                                shared.generation.fetch_add(1, Ordering::Relaxed);
                                shared.playing.store(true, Ordering::Relaxed); }
                            Command::QueueNext(p) => next = Some(p),
                            Command::Pause => shared.playing.store(false, Ordering::Relaxed),
                            Command::Resume => shared.playing.store(true, Ordering::Relaxed),
                            Command::Seek(s) => pending_seek = Some(s),
                            Command::Stop => { shared.playing.store(false, Ordering::Relaxed); dec = None; shared.ring.clear(); }
                            Command::Volume(v) => shared.state.lock().unwrap().volume = v.clamp(0.0, 1.0),
                        }
                    }
                    if let Some(s) = pending_seek.take() {
                        if let Some(d) = dec.as_mut() { let _ = d.seek(s); }
                        shared.ring.clear();
                        shared.frames.store((s * shared.state.lock().unwrap().spec.sample_rate as f64) as u64, Ordering::Relaxed);
                        shared.generation.fetch_add(1, Ordering::Relaxed);
                    }
                    let Some(d) = dec.as_mut() else { std::thread::sleep(std::time::Duration::from_millis(5)); continue };
                    if shared.ring.len() > 48000 { std::thread::sleep(std::time::Duration::from_millis(2)); continue; }
                    let mut chunk = Vec::new();
                    match d.next_chunk(&mut chunk) {
                        Ok(false) => {
                            let vol = shared.state.lock().unwrap().volume;
                            for v in chunk.iter_mut() { *v *= vol; }
                            if let Ok(mut tap) = shared.tap.try_lock() {
                                let ch = d.spec().channels as usize;
                                tap.extend(chunk.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
                                if tap.len() > 8192 { tap.drain(..tap.len() - 8192); }
                            }
                            shared.ring.push_blocking(&chunk);
                        }
                        Ok(true) => {
                            // 无缝：不关流、不清环，直接换解码器继续填
                            if let Some(p) = next.take() {
                                if let Ok(nd) = Decoder::open(&p) {
                                    let mut st = shared.state.lock().unwrap();
                                    st.spec = nd.spec().clone(); st.duration = nd.duration(); st.track = p; st.ended = false;
                                    drop(st);
                                    shared.frames.store(0, Ordering::Relaxed);
                                    shared.generation.fetch_add(1, Ordering::Relaxed);
                                    dec = Some(nd);
                                }
                            } else {
                                shared.state.lock().unwrap().ended = true;
                                shared.playing.store(false, Ordering::Relaxed);
                                dec = None;
                            }
                        }
                        Err(_) => { dec = None; shared.playing.store(false, Ordering::Relaxed); }
                    }
                }
            });
        }
        Engine { tx, shared }
    }
    pub fn command(&self, c: Command) { let _ = self.tx.send(c); }
    pub fn snapshot(&self) -> Snapshot {
        let st = self.shared.state.lock().unwrap().clone();
        let frames = self.shared.frames.load(Ordering::Relaxed);
        Snapshot {
            playing: self.shared.playing.load(Ordering::Relaxed),
            position: frames as f64 / st.spec.sample_rate.max(1) as f64,
            duration: st.duration, spec: st.spec, mode: st.mode,
            buffered: self.shared.ring.len() as f32 / 2.0 / st.spec.sample_rate.max(1) as f32,
            underruns: self.shared.underruns.load(Ordering::Relaxed),
            volume: st.volume, track: st.track, ended: st.ended,
        }
    }
    pub fn tap_mono(&self, out: &mut Vec<f32>) {
        if let Ok(t) = self.shared.tap.try_lock() { out.clear(); out.extend_from_slice(&t); }
    }
}
```
输出线程的 `acc` 在 seek/generation 变化时需重置：在 pump 循环内比较 `generation`，变化则 `acc = shared.frames.load()`。实现时补上这一行（`let mut gen = 0; ... let g = shared.generation.load(); if g != gen { gen = g; acc = shared.frames.load(); }`）。

- [ ] **Step 6: 运行通过**

Run: `cargo test -p forma-audio` → Expected: 8 passed（含引擎行为测试）。
Run: `cargo check -p forma-audio`（Windows 上编译 wasapi_sink）。

- [ ] **Step 7: Commit**

```bash
git add crates/forma-audio
git commit -m "feat(audio): wasapi exclusive/shared sink and gapless engine threads"
```

---

### Task 4: forma-library 扫描 / 标签 / 封面

**Files:**
- Create: `crates/forma-library/Cargo.toml`, `src/lib.rs`, `src/scan.rs`, `src/cover.rs`
- Modify: 根 `Cargo.toml` members + workspace.dependencies
- Test: `scan.rs` / `cover.rs` 内测试（tempdir + lofty 写标签/封面）

**Interfaces:**
- Consumes: `forma_audio::{probe, AudioSpec}`。
- Produces: `Track { path: PathBuf, title: String, artist: String, album: String, track_no: u32, duration: f64, spec: AudioSpec, lossless: bool, cover: Option<Cover> }`；`Cover { rgba: Vec<u8>, width: u32, height: u32 }`；`scan(dir: &Path) -> Vec<Track>`；`read_track(path: &Path) -> Result<Track, String>`；`cover_rgba(path: &Path, max: u32) -> Option<Cover>`。

- [ ] **Step 1: 写失败测试**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filename_fallback_and_scan() {
        let dir = std::env::temp_dir().join("forma_lib_scan");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("07 - 测试艺术家 - 无标签.wav");
        forma_audio::decode::tests_support::write_wav(&p, 48000, 0.1);
        let t = read_track(&p).unwrap();
        assert_eq!(t.title, "无标签");
        assert_eq!(t.artist, "测试艺术家");
        assert_eq!(t.spec.sample_rate, 48000);
        assert!(t.lossless);
        let all = scan(&dir);
        assert!(all.iter().any(|x| x.path == p));
    }
    #[test]
    fn tags_and_cover_roundtrip() {
        let dir = std::env::temp_dir().join("forma_lib_tags");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("tagged.flac");
        // 用 lofty 建一个带标签与封面的 FLAC：先写空标签文件再读回
        let mut tag = lofty::tag::Tag::new(lofty::tag::TagType::VorbisComments);
        tag.set_title("玻璃雨".into());
        tag.set_artist("北岛电台".into());
        tag.set_album("回声".into());
        let pic = lofty::picture::Picture::unchecked(
            lofty::picture::PictureType::CoverFront,
            lofty::picture::MimeType::Png,
            None,
            include_bytes!("../../../docs/assets/hifi/cover-3.png").to_vec(),
        );
        tag.push_picture(pic);
        // 写到一个真实 FLAC：用 symphonia 不支持写，故改用 lofty 对已有文件写标签
        let wav = dir.join("base.wav");
        forma_audio::decode::tests_support::write_wav(&wav, 44100, 0.1);
        let mut tagged = lofty::read_from_path(&wav).unwrap();
        let _ = tag;
        tagged.set_tag(lofty::tag::Tag::new(lofty::tag::TagType::Id3v2));
        if let Some(t) = tagged.tag_mut(lofty::tag::TagType::Id3v2) {
            t.set_title("玻璃雨".into()); t.set_artist("北岛电台".into()); t.set_album("回声".into());
        }
        tagged.save_to_path(&wav, lofty::config::WriteOptions::default()).unwrap();
        let t = read_track(&wav).unwrap();
        assert_eq!(t.title, "玻璃雨");
        assert_eq!(t.album, "回声");
        let _ = p;
    }
}
```
（封面测试改为：对 `docs/assets/hifi/cover-3.png` 直接调用 `cover::resize_png(bytes, 256)` 断言输出 ≤256 且 RGBA 长度 = w*h*4；内嵌封面路径在 Task 8 用真实测试库人工验证。）

- [ ] **Step 2: 运行确认失败 → 实现 → 通过**

`scan.rs` 核心：
```rust
pub fn read_track(path: &Path) -> Result<Track, String> {
    let pr = forma_audio::probe(path).map_err(|e| format!("{e:?}"))?;
    let mut title = String::new(); let mut artist = String::new(); let mut album = String::new(); let mut no = 0;
    if let Ok(tagged) = lofty::read_from_path(path) {
        if let Some(t) = tagged.primary_tag() {
            title = t.title().map(|s| s.to_string()).unwrap_or_default();
            artist = t.artist().map(|s| s.to_string()).unwrap_or_default();
            album = t.album().map(|s| s.to_string()).unwrap_or_default();
            no = t.track().unwrap_or(0);
        }
    }
    if title.is_empty() {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("未知曲目");
        let parts: Vec<&str> = stem.splitn(3, " - ").collect();
        match parts.len() { 3 => { no = parts[0].parse().unwrap_or(0); artist = parts[1].into(); title = parts[2].into(); },
                            2 => { artist = parts[0].into(); title = parts[1].into(); },
                            _ => title = stem.into() }
    }
    let lossless = !matches!(pr.spec.codec.to_ascii_lowercase().as_str(), "mp3" | "aac" | "vorbis" | "opus");
    Ok(Track { path: path.into(), title, artist, album, track_no: no, duration: pr.duration, spec: pr.spec, lossless, cover: None })
}
pub fn scan(dir: &Path) -> Vec<Track> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() { stack.push(p); continue; }
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            if matches!(ext.as_str(), "flac" | "wav" | "mp3" | "m4a" | "aac" | "ogg" | "opus" | "alac") {
                if let Ok(mut t) = read_track(&p) { t.cover = cover_rgba(&p, 512); out.push(t); }
            }
        }
    }
    out.sort_by(|a, b| (&a.album, a.track_no).cmp(&(&b.album, b.track_no)));
    out
}
```
`cover.rs`：lofty `primary_tag().pictures()` 取第一张 `PictureType::CoverFront`（否则第一张），`image::load_from_memory` → `thumbnail(max, max)` → `to_rgba8` → `Cover`。另提供 `pub fn resize_png(bytes: &[u8], max: u32) -> Option<Cover>` 供测试与外部封面。

Run: `cargo test -p forma-library` → Expected: 3 passed。

- [ ] **Step 3: 歌词来源提取（只取文本，不解析 —— 解析在 app 层用 folia-lyrics）**

`lyrics.rs`（Apache crate，不含 AGPL 代码）：
```rust
pub struct LyricSource { pub extension: String, pub content: String, pub translation: String }
/// 同目录同名 .lrc/.vtt/.ttml/.yrc/.qrc/.krc 优先；否则 lofty 内嵌歌词（按 lrc 处理）。
pub fn lyrics_source(audio: &Path) -> Option<LyricSource>;
```
实现：遍历扩展名列表找同 stem 侧车文件读字符串；翻译轨找 `<stem>.<lang>.lrc` 或 `<stem>_translation.lrc`（存在才填）；无侧车时 `lofty::read_from_path` 取 `ItemKey::Lyrics` 文本。BOM/CR 清理交给 folia-lyrics。

测试：
```rust
#[test]
fn sidecar_wins_and_missing_is_none() {
    let dir = std::env::temp_dir().join("forma_lyrics_src");
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("song.wav");
    forma_audio::decode::tests_support::write_wav(&wav, 44100, 0.1);
    assert!(lyrics_source(&wav).is_none());
    std::fs::write(dir.join("song.lrc"), "[00:01.00]甲\n").unwrap();
    let s = lyrics_source(&wav).unwrap();
    assert_eq!(s.extension, "lrc");
    assert!(s.content.contains("[00:01.00]"));
}
```
Run: `cargo test -p forma-library` → Expected: 4 passed。

- [ ] **Step 4: Commit**

```bash
git add crates/forma-library Cargo.toml
git commit -m "feat(library): scan, tags, covers and lyric source extraction"
```

---

### Task 5: 应用外壳 + 首页 + 音乐库 + 常驻播放条

**Files:**
- Create: `apps/forma-hifi/Cargo.toml`, `src/main.rs`, `src/state.rs`, `src/shell.rs`, `src/home.rs`, `src/library_page.rs`, `src/visual.rs`（移入 Task 1 前的草稿并删去 placeholder 行）
- Modify: 根 `Cargo.toml` members
- Test: `apps/forma-hifi/src/state.rs` 内 `#[gpui::test]`

**Interfaces:**
- Consumes: `Engine`/`Command`/`Snapshot`（Task 3）、`forma_library::{scan, Track}`（Task 4）、forma-ui 组件。
- Produces: `AppState { engine: Engine, tracks: Vec<Track>, page: Page, selected: Option<usize>, theme_light: bool, material: AetherPreset, motion: MotionPreset, reduced: bool, focus: FocusBank, scroll: ScrollModel, search: String, filter: Filter }`；`enum Page { Home, Space, Library, Stage }`；`enum Filter { All, Lossless, HiRes, Lossy }`；`AppState::new(cx) -> Self`；`AppState::play_index(&mut self, i, cx)`；`AppState::tick(&mut self, window, cx)`（推进快照缓存 + 请求下一帧）。

- [ ] **Step 1: 写失败测试**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    #[gpui::test]
    fn play_index_updates_engine_and_selection(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx));
        app.update(cx, |s, cx| { s.tracks = forma_library::scan(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/hifi-testlib").as_path()); s.play_index(1, cx); });
        let snap = app.update(cx, |s, _| s.engine.snapshot());
        assert!(snap.playing);
        assert!(snap.track.ends_with("02 - 林岸 - 慢速城.flac"));
        assert_eq!(app.update(cx, |s, _| s.selected), Some(1));
    }
    #[gpui::test]
    fn filter_partitions_library(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx));
        app.update(cx, |s, _| { s.tracks = forma_library::scan(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/hifi-testlib").as_path()); });
        let hi = app.update(cx, |s, _| s.filtered().iter().filter(|t| t.spec.bit_depth >= 24).count());
        assert_eq!(hi, 3);
    }
}
```
（测试依赖 Task 8 生成的测试库；若目录缺失则 `scan` 返回空、测试改为断言空态文案路径——实现时以 `target/hifi-testlib` 存在为前提，Task 8 会先生成。）

- [ ] **Step 2: 运行确认失败 → 实现 state.rs / shell.rs / home.rs / library_page.rs / main.rs → 通过**

`main.rs` 骨架（窗口 1280×820，最小 1024×680）：
```rust
fn main() {
    gpui_platform::application().run(|cx| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(820.0)), cx);
        cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(1024.0), px(680.0))),
            titlebar: Some(TitlebarOptions { title: Some("Forma HiFi".into()), ..Default::default() }),
            ..Default::default()
        }, |_, cx| cx.new(AppState::new)).unwrap();
    });
}
```
`Render for AppState::render`：先 `self.tick(window, cx)`（读 snapshot 缓存、推进 OverlayState/弹簧、`request_animation_frame`），再按 `page` 组合 `shell::top(...)` + 页面 + `shell::mini(...)`（Stage 页隐藏 mini）+ `shell::status(...)`。
`shell.rs` 顶栏导航用 `ElasticBar::new(id, vec![ElasticBarItem::new("首页",64.0,120.0,1.0), ElasticBarItem::new("音乐库",76.0,132.0,1.0), ElasticBarItem::new("正在播放",88.0,148.0,1.0)], Some(active), 320.0, &focus)`，`.on_select(...)` 切页；回调约定与 Tabs 一致（`.into_element(palette, metrics, cx)`）。**空间不单独成页**。
`home.rs`：hero card（封面 168 + 标题 30 + 进度 + `Button::primary("继续播放")`）+ 概览 card（key/value 行）+ **内嵌专辑空间画布**（`spatial_page::build` 返回的 `Entity<SpatialStage>`，flex 填充剩余高度）。
`spatial_page.rs`：专辑对象世界坐标（±250, ±160）；`SpatialStage::new(...).semantic_zoom([0.7,1.2,2.0],0.06).follow_selection(1.6).selection_scale(1.08).transparent_background(true).detail(factory).on_select(...).on_activate(...)`；`on_select` 只聚焦，`on_activate` 展开材质详情（曲目行 + 播放专辑/加入队列）；HUD 读数 z/层级/可见数。
`library_page.rs`：过滤 chips 用 `RadioGroup`（全部/无损/24bit/有损）+ `ListControl::<Self>` 虚拟化行（row 52/gap 4，`ScrollModel` 由 state 持有），行尾 badge 显示位深或"有损"。
`visual.rs`：保留草稿 `Spectrum`/`PeakHold`，删除任何 placeholder 注释行。

空间滞回测试（本任务内）：
```rust
#[gpui::test]
fn home_spatial_hysteresis(cx: &mut TestAppContext) {
    let stage = cx.new(|cx| spatial_page::build_for_test(cx, ControlPalette::DARK));
    assert_eq!(stage.update(cx, |s, _| s.level()), SemanticLevel::Collection);
    stage.update(cx, |s, cx| s.set_zoom(1.5, cx));
    assert_eq!(stage.update(cx, |s, _| s.level()), SemanticLevel::Detail);
    stage.update(cx, |s, cx| s.set_zoom(1.16, cx));
    assert_eq!(stage.update(cx, |s, _| s.level()), SemanticLevel::Detail);
    stage.update(cx, |s, cx| s.set_zoom(1.1, cx));
    assert_eq!(stage.update(cx, |s, _| s.level()), SemanticLevel::Object);
}
```

Run: `cargo test -p forma-hifi` → Expected: 3 passed；`cargo check -p forma-hifi`。

- [ ] **Step 3: Commit**

```bash
git add apps/forma-hifi Cargo.toml
git commit -m "feat(hifi): app shell, home, virtualized library and persistent transport"
```

---

### Task 6: 正在播放页 + 真实频谱 + 材质队列 + 输出 Dialog

**Files:**
- Create: `apps/forma-hifi/src/stage_page.rs`, `apps/forma-hifi/src/settings.rs`
- Modify: `apps/forma-hifi/src/state.rs`（增加 `overlay: Entity<OverlayState>`、`queue_material: Entity<MaterialSurface>`、`bands: [f32;48]`、`peaks: PeakHold`）、`main.rs`
- Test: `stage_page.rs` 内 `#[gpui::test]`（规格文案与 bit-perfect 标注）

**Interfaces:**
- Consumes: `Engine::tap_mono`、`forma_audio::bands::compute`、`MaterialSurface::new(scene,w,h,spec,exponent,rect)`、`MaterialState::new(entity, InteractionSpecs::from_base(spec))`、`OverlayState::{open,close,tick,progress,is_visible}`、`Dialog::new(id,title,&focus).body(...).transition(progress)`。
- Produces: `stage_page::render(state, palette, metrics, window, cx) -> AnyElement`；`settings::render(...)`；`state.rs` 中 `fn refresh_spectrum(&mut self)`（抽头 → compute → peaks.step）。

- [ ] **Step 1: 写失败测试**

```rust
#[gpui::test]
fn chain_label_reflects_output_mode(cx: &mut TestAppContext) {
    let app = cx.new(|cx| AppState::new(cx));
    let shared = app.update(cx, |s, _| chain_text(&s.engine.snapshot()));
    assert!(shared.contains("共享") && shared.contains("非 bit-perfect"));
}
#[test]
fn spectrum_bands_from_tap() {
    let mut tap = vec![0.0f32; 4096];
    for (i, v) in tap.iter_mut().enumerate() { *v = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin(); }
    let mut out = [0.0f32; 48];
    forma_audio::bands::compute(&tap, 48000, &mut out);
    assert!(out.iter().any(|&v| v > 0.5));
}
```
`chain_text(snapshot) -> String`：Exclusive → `"bit-perfect · {codec} 解码 → 环形缓冲 {buffered:.2} s → WASAPI 独占 {rate} kHz / {depth} bit"`；Shared → `"WASAPI 共享（系统混音，非 bit-perfect）· {rate} kHz"`。

- [ ] **Step 2: 运行确认失败 → 实现 → 通过**

stage 页布局照示意图：封面 280 / 标题 44 / 艺术家 20 / 规格五格（格式/采样率/位深/声道/码率，码率 = 文件大小×8/时长 或 FLAC 估算 `rate*depth*ch`）/ 信号链一行 / `Spectrum`（flex 填充）/ seek `Slider`（step 1，值 = position）/ 传输按钮 / 音量 `Slider`。
队列抽屉：`MaterialSurface` 采样**应用自绘场景**（用当前封面 RGBA 作 scene，符合"采样自有场景"边界），`MaterialState` 随 hover/focus `animate`；外层统一 `rounded(12).overflow_hidden()` 裁切。
输出 Dialog：`OverlayState` 驱动入场/退场与焦点归还；内容 = 输出模式 `RadioGroup`(独占/共享) + 设备 `Select` + 回退说明文案；材质用 `MaterialSpec::backdrop(AetherQuality::Standard)`。
`refresh_spectrum` 在 `tick` 内每帧调用（playing 时），`PeakHold::step(&bands, dt)`。

Run: `cargo test -p forma-hifi` → Expected: 4 passed。

- [ ] **Step 3: Commit**

```bash
git add apps/forma-hifi
git commit -m "feat(hifi): now-playing stage, live spectrum, material queue and output dialog"
```

---

### Task 7: 歌词舞台（类 folia）+ 材质/动效/减少动效开关

**Files:**
- Create: `apps/forma-hifi/src/lyrics_page.rs`
- Modify: `apps/forma-hifi/src/state.rs`（`lyrics: Option<Lyrics>`、`lyrics_view: bool`、行聚焦弹簧数组、滚动偏移弹簧）、`main.rs`、`shell.rs`（材质/动效 `Select` + 减少动效 `Toggle`）
- Test: `lyrics_page.rs` 内 `#[gpui::test]` + `#[test]`

**Interfaces:**
- Consumes: `forma_library::{lyrics_source, LyricSource}`（Task 4）；git 依赖 `folia-lyrics`/`folia-core`（rev 钉死）：`folia_lyrics::parse_file`、`folia_core::{Lyrics, Line, Word}`；`Engine::snapshot().position`；`MotionValue`；`Window::with_clip_bounds`（裁切双绘）；`window.text_system()` shaping 取行宽。
- Produces: `lyrics_page::LoadedLyrics { word_timed: bool, lines: Vec<LoadedLine> }`，`LoadedLine { start: f64, end: f64, text: String, words: Vec<(f64, f64, String)> }`；`load(&LyricSource) -> LoadedLyrics`；`LoadedLyrics::active(t) -> Option<usize>`；`LoadedLyrics::progress(line, t) -> f32`；`LyricStage::new(LoadedLyrics)`、`update(t, dt, reduced)`、`focus_value(i)`、`render(...)`。

- [ ] **Step 1: 写失败测试**

```rust
#[test]
fn load_lrc_and_word_progress() {
    let src = forma_library::LyricSource {
        extension: "lrc".into(),
        content: "[00:00.00]慢速城\n[00:10.00]下一句\n".into(),
        translation: String::new(),
    };
    let l = lyrics_page::load(&src);
    assert_eq!(l.lines.len(), 2);
    assert_eq!(l.active(5.0), Some(0));
    assert_eq!(l.active(10.0), Some(1));
    assert!((l.progress(0, 5.0) - 0.5).abs() < 0.05, "p={}", l.progress(0, 5.0));
    assert_eq!(l.progress(0, 100.0), 1.0);
}
#[test]
fn enhanced_lrc_word_tags_survive() {
    let src = forma_library::LyricSource {
        extension: "lrc".into(),
        content: "[00:00.00]<00:00.00>慢<00:02.00>速<00:04.00>城\n[00:10.00]下一句\n".into(),
        translation: String::new(),
    };
    let l = lyrics_page::load(&src);
    assert_eq!(l.lines[0].words.len(), 3);
    assert!((l.lines[0].words[1].0 - 2.0).abs() < 1e-6);
}
#[gpui::test]
fn reduced_motion_snaps_focus(cx: &mut TestAppContext) {
    let l = lyrics_page::load(&forma_library::LyricSource { extension: "lrc".into(), content: "[00:00.00]甲\n[00:10.00]乙\n".into(), translation: String::new() });
    let mut stage = lyrics_page::LyricStage::new(l);
    stage.update(10.0, 1.0 / 60.0, true);
    assert_eq!(stage.focus_value(1), 1.0, "reduced motion must snap");
    assert_eq!(stage.focus_value(0), 0.0);
}
#[gpui::test]
fn spring_focus_converges(cx: &mut TestAppContext) {
    let l = lyrics_page::load(&forma_library::LyricSource { extension: "lrc".into(), content: "[00:00.00]甲\n[00:10.00]乙\n".into(), translation: String::new() });
    let mut stage = lyrics_page::LyricStage::new(l);
    for _ in 0..240 { stage.update(10.0, 1.0 / 60.0, false); }
    assert!(stage.focus_value(1) > 0.99);
    assert!(stage.focus_value(0) < 0.01);
}
```

- [ ] **Step 2: 运行确认失败**

Run: `cargo test -p forma-hifi lyrics` → Expected: FAIL。

- [ ] **Step 3: 实现 lyrics_page.rs（复用 folia-lyrics 解析 + 本库弹簧渲染）**

先读上游真实签名（只读，不抄渲染栈）：
`https://github.com/Techuouo520/Folia-rust/blob/main/crates/folia-core/src/lyrics.rs`、
`.../folia-lyrics/src/graphemes.rs`、`.../folia-lyrics/src/hints.rs`。
`apps/forma-hifi/Cargo.toml` 增加：
```toml
license = "AGPL-3.0-only"
[dependencies]
# vendored：zip 经 gh-proxy 镜像下载（rev cdb110dc）解压至 vendor/folia-rust/；
# 根 workspace 已 exclude 该目录；vendored 根 rust-version 1.99→1.95（仅 MSRV）。
folia-lyrics = { path = "../../vendor/folia-rust/crates/folia-lyrics" }
folia-core = { path = "../../vendor/folia-rust/crates/folia-core" }
```
适配层（上游类型已核验：`folia_core::{Lyrics{lines,word_timed}, Line{words,start,end,text,…}, Word{text,start,end}}`，时间单位秒；解析器已填好 words，`word_timed=false` 时为估计值）：
```rust
pub fn load(src: &forma_library::LyricSource) -> LoadedLyrics {
    let p = folia_lyrics::parse_file(&src.extension, &src.content, &src.translation);
    LoadedLyrics {
        word_timed: p.word_timed,
        lines: p
            .lines
            .into_iter()
            .map(|l| LoadedLine {
                start: l.start,
                end: l.end,
                text: l.text,
                words: l.words.into_iter().map(|w| (w.start, w.end, w.text)).collect(),
            })
            .collect(),
    }
}
impl LoadedLyrics {
    pub fn active(&self, t: f64) -> Option<usize> {
        self.lines.iter().rposition(|l| l.start <= t)
    }
    pub fn progress(&self, line: usize, t: f64) -> f32 {
        let l = &self.lines[line];
        ((t - l.start) / (l.end - l.start).max(0.001)).clamp(0.0, 1.0) as f32
    }
}
```
（渲染层只消费 `LoadedLyrics`，不暴露上游类型；间奏行 `text == "......"` 渲染为低透明度占位行，不做逐字点亮。）

弹簧层（可 headless 测试）：
```rust
pub struct LyricStage {
    lyrics: LoadedLyrics,
    focus: Vec<MotionValue>,   // 每行 0..1，preset = Focus
    offset: MotionValue,       // 滚动偏移，preset = Natural
    active: usize,
    rel: Vec<f32>,
    heights: Vec<f32>,
}
impl LyricStage {
    pub fn new(lyrics: LoadedLyrics) -> Self { /* focus/offset 初值 0，rel/heights 全 0 */ }
    pub fn focus_value(&self, i: usize) -> f32 { self.focus[i].value() }
    pub fn update(&mut self, t: f64, dt: f32, reduced: bool) {
        self.active = self.lyrics.active(t).unwrap_or(0);
        for (i, f) in self.focus.iter_mut().enumerate() {
            f.set_reduced(reduced);
            f.set_target(if i == self.active { 1.0 } else { 0.0 });
            f.step(dt);
        }
        let heights: Vec<f32> = self.focus.iter().map(|f| (15.0 + 15.0 * f.value()) * 1.4 + 14.0).collect();
        let mut rel = vec![0.0f32; heights.len()];
        for i in (0..self.active).rev() { rel[i] = rel[i + 1] - heights[i]; }
        for i in self.active + 1..heights.len() { rel[i] = rel[i - 1] + heights[i - 1]; }
        self.offset.set_reduced(reduced);
        self.offset.set_target(-rel[self.active]); // 渲染时再加 viewport*0.42 - h_active/2
        self.offset.step(dt);
        self.rel = rel; self.heights = heights;
    }
}
```
（`MotionValue` 的 `set_target/step/value/set_reduced` 以 `forma-motion` 实际 API 为准；若名为 `target()/step(dt)->bool` 则按编译器调整，语义不变。）

渲染层：每行一个自定义 Element `LyricLine`：
1. `window.text_system()` shape 出整行，取 `line.width` 与字形布局；
2. 先以 `text_muted`（focus<0.5）或 `text` 绘整行；
3. 再 `window.with_clip_bounds(Bounds::new(origin, size(px(line.width * progress), px(h))), |w| …)` 内以 `text`/`accent` 重绘同一行 → 逐字/逐段裁切点亮；`progress = lyrics.word_progress(active, t)`，非当前行 progress=0/1；
4. 字号 = `15 + 15*focus`，透明度 = `0.38 + 0.62*focus`，y = `rel[i] + offset + viewport_h*0.42 - h_active/2`。
封面/歌词切换：`state.lyrics_view` 为 true 时隐藏封面行、频谱压到 48 px；切换本身用 `Focus` 弹簧过渡透明度，不做循环装饰。
无歌词空状态：文案"该曲目没有内嵌或同目录 .lrc 歌词" + 下一步"把 .lrc 放到音频同目录同名"。

- [ ] **Step 4: 材质/动效/减少动效开关（shell.rs）**

材质 `Select`（澄澈/星云/虚空/流明/轨道）→ 对所有 `MaterialSurface` `animate_spec(MaterialSpec::preset(p, AetherQuality::Standard), cx)`；动效 `Select`（Precision/Natural/Orbital/Focus/Release）→ 写 `state.motion` 并传给 `LyricStage`/`MotionValue`；减少动效 `Toggle` → `MotionValue::set_reduced(true)` + `OverlayState::set_reduced_motion(true)` + `LyricStage.update(..., reduced=true)`。

- [ ] **Step 5: 运行通过**

Run: `cargo test -p forma-hifi` → Expected: 8 passed；`cargo test --workspace` 全绿。

- [ ] **Step 6: Commit**

```bash
git add apps/forma-hifi
git commit -m "feat(hifi): folia-style lyric stage with spring focus and clipped word fill"
```

---

### Task 8: 端到端验证 + 文档

**Files:**
- Modify: `README.md`（增加 forma-hifi 运行方式与事实边界）、`docs/build-run.md`（测试库生成命令）
- Create: `scripts/gen-hifi-testlib.py`（把 `target/hifi-testlib/gen.py` 移入仓库脚本目录，去掉对 target 的路径依赖，输出目录参数化）
- Test: 手动运行 + 截图 + 听感检查清单

**Interfaces:**
- Consumes: 全部前序任务。
- Produces: 可运行 `cargo run -p forma-hifi -- --library <dir>`；验收清单。

- [ ] **Step 1: 生成测试库**

Run: `python -X utf8 scripts/gen-hifi-testlib.py target/hifi-testlib`
Expected: 6 个文件（16/44.1 FLAC、24/96 FLAC、24/192 WAV、320k MP3、24/48 FLAC、256k AAC）+ 4 张封面。

- [ ] **Step 2: 全量测试与构建**

Run: `cargo test --workspace` → Expected: 既有 165+ 新增全部 passed / 0 failed。
Run: `cargo build -p forma-hifi` → Expected: 成功（fxc.exe 已在 PATH 可达的 Windows SDK）。

- [ ] **Step 3: 真实运行验收（逐项打勾）**

Run: `cargo run -p forma-hifi -- --library target/hifi-testlib`
- [ ] 窗口出现、中文正常、首页 hero 显示"慢速城"。
- [ ] 点击播放能听到声音；进度随时间推进；暂停后进度冻结。
- [ ] 切到 24/192 WAV：规格五格显示 192 kHz / 24 bit；输出徽章如实显示独占或共享。
- [ ] 独占被占用时回退共享且文案标注"非 bit-perfect"。
- [ ] 拖 seek 后位置跳变正确；上一首/下一首无缝（无爆音、无长静音）。
- [ ] 空间页滚轮缩放层级切换有滞回；单击聚焦、再击进入材质详情、Esc 还原。
- [ ] 材质切换五预设可见差异；减少动效开启后过渡直接落目标。
- [ ] 键盘：Tab 焦点环可见、列表方向键+Enter 播放、Slider 方向键步进、Dialog Esc 关闭且焦点归还。
- [ ] 截图存 `docs/assets/hifi/run-home.png` / `run-stage.png` / `run-space.png`。

- [ ] **Step 4: 许可证与署名（开源前置）**

- `apps/forma-hifi/Cargo.toml` 的 `license = "AGPL-3.0-only"`；crate 根放 `LICENSE`（AGPL-3.0 全文）。
- `apps/forma-hifi/NOTICE.md`：Folia-rust（Techuouo520，AGPL-3.0，rev cdb110dc）署名与复用范围（folia-lyrics/folia-core 解析与时间轴）；symphonia MPL-2.0、wasapi/lofty/realfft MIT、GPUI Apache-2.0 声明；ICU4X 数据许可（icu_segmenter 带入）。
- 根 `README.md` 增加许可证矩阵：crates Apache-2.0 / app AGPL-3.0-only，并说明原因（链接 AGPL 上游）。
- 事实边界：独占模式依赖设备支持；板载 Realtek 可能拒绝独占→自动共享；AAC/MP4 不支持 gapless（symphonia 限制）；频谱为 CPU FFT；材质采样自有场景而非任意窗口；歌词逐字精度取决于源是否 `word_timed`。

- [ ] **Step 5: Commit**

```bash
git add README.md docs scripts apps/forma-hifi
git commit -m "docs(hifi): run instructions, AGPL app license, attribution and platform limits"
```

### Task 9: ncm 本地解密入库（个人自用）

**Files:**
- Create: `crates/forma-library/src/ncm.rs`（已实现）
- Modify: `crates/forma-library/src/scan.rs`（已接入：`.ncm` → `<library>/.forma-cache/<stem>.<format>`，扫描跳过缓存目录）、`Cargo.toml`（`ncmdump = "=0.8.0"`，MIT）
- Test: `ncm.rs` 内 magic/坏文件测试（已通过）；真实 ncm 由用户文件人工验收

**Interfaces:**
- Produces: `is_ncm(path) -> bool`（魔数 `CTENFDAM`）；`decode_to(path, out_dir) -> Result<PathBuf, String>`（缓存命中直接返回；解密后经 lofty 回写标题/艺术家/专辑/封面）；`NcmMeta`。

**事实与边界:**
- ncm 封装是客户端下载后本地做的，密钥盒在文件头 → **纯离线解密，不需要抓包/账号**。
- 依赖 `ncmdump` 0.8.0（crates.io，MIT，纯 Rust，依赖 aes/cipher/base64/serde）。备选 `ncm2mp3-core` 0.3.2（Apache-2.0）。
- 法律：网易曾对 nondanee/ncmdump、unlock-music 发起 DMCA 下架；本功能仅限**本人账号下载文件的自用转换**，不提供分享/上传/再分发；开源发布存在被 DMCA 的现实风险，README 已如实标注。
- [ ] 人工验收：用用户真实 ncm 目录运行 `--library`，确认解密产物可播放、封面/标签正确、二次扫描走缓存。

### Task 10: 网易云扫码登录 + 在线取链（二期）

**Files:**
- Modify: `apps/forma-hifi/Cargo.toml`（追加 `folia-omni = { path = "../../vendor/folia-rust/crates/folia-omni", default-features = false, features = ["netease"] }`，避免 spotify/librespot 等默认依赖）
- Create: `apps/forma-hifi/src/netease.rs`（登录状态机 + cookie 持久化 + QR 渲染）
- Modify: `settings.rs`（登录入口/二维码浮层）、`state.rs`（账号状态）

**Interfaces（待 clone 落地后读源码核验）:**
- Consumes: folia-omni `providers/netease/eapi.rs`（eapi：AES-128-ECB，密钥 `e82ckenh8dichen8`，MD5 签名，POST interface.music.163.com/eapi/…）与 `account.rs`（`/api/login/qrcode/unikey` type=3 → 轮询 `/api/login/qrcode/client/login`：800 过期 / 801 等待 / 802 已扫 / 803 确认取 MUSIC_U）。
- Produces: `netease::LoginState { Waiting, Scanned, Confirmed(cookie), Expired }`；cookie 存 `%APPDATA%/forma-hifi/cookie`（不入库、不入 git）。

**Steps:**
- [ ] 读本地 checkout 的 `crates/folia-omni/src/providers/netease/{eapi,account}.rs` 核验函数签名与 feature 名。
- [ ] 写失败测试：状态机转移（801→802→803、800 重置）纯逻辑可 headless 测。
- [ ] 实现 QR 浮层（qrcode → RenderImage）+ 轮询线程 + 确认后拉用户歌单/下载链接补库。
- [ ] 运行验收：真机扫码登录成功、取链可播放；失败文案如实。
- [ ] Commit（若已 git init）。

**边界:** 仅扫码登录（folia 已实现）；手机号+密码未核验不做；在线音源受账号权益限制，VIP 曲目取链失败时如实提示，不绕过权益校验。

---

## Self-Review

- **Spec 覆盖**：首页(含空间画布)/库/播放页(封面+歌词)/底部条/输出 Dialog/材质五预设/动效五预设/减少动效/频谱/规格读数/信号链/无缝/独占/seek/键盘焦点/歌词行聚焦与逐字点亮 —— 落在 Task 5/5/6+7/5/6/6/7/7/6/6/6/3/3/2/5/7。无遗漏。
- **占位符扫描**：Task 1 bands 的两行 placeholder 说明已要求删除；Task 7 适配层已按上游真实字段写全（`Word{text,start,end}` / `Line{words,start,end,text}` / `Lyrics{lines,word_timed}`），无 `...` 残留。
- **类型一致性**：`AudioSpec`/`Snapshot`/`Command`/`SharedRing`/`Sink`/`Track`/`Cover`/`LyricSource`/`LoadedLyrics`/`LoadedLine`/`AppState`/`Page`/`Filter` 在 Interfaces 块统一定义；`chain_text` 在 Task 6 定义并测试；`tests_support::write_wav` 在 Task 2 提升、Task 3/4 复用；歌词解析只在 app 层（AGPL 边界），`forma-library` 仅提取文本。
- **已知风险**：wasapi `get_buffer/release_buffer/wait_for_event` 与 symphonia `AudioBufferRef` 变体名以编译器为准修正（不改架构）；Folia-rust 的 `rust-toolchain.toml`/workspace lints 可能与本仓库 stable 1.95 冲突，若 git 依赖编译失败则钉其兼容 rev 或 vendored 子集（仍 AGPL、仍只在 app crate）；`icu_segmenter` 体积代价实测后决定是否回退；独占在用户 DAC 上的表现需 Task 8 实测。