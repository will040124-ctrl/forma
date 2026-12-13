# 莫奈 · 伞下的夏天

![用 Forma 原生渲染器导出的六帧](assets/forma/monet-native.jpg)

这段 30 秒的原创器乐用钢琴和弦乐给四句短诗打拍子。音频中没有人声。播放器读取同目录的逐字 TTML，按播放进度绘制场景，拖动进度条就能回看任何一帧。

| 时间 | 画面 | 文字 |
| --- | --- | --- |
| 0–5 秒 | 从远景花田推向风里的草丛，红伞还只有一点大。 | 「那天」竖排在云间。 |
| 5–10 秒 | 草梗划过近景，虞美人侧向镜头。 | 「风把」「一整个」沿风向分行，逐字落下。 |
| 10–15 秒 | 镜头贴近虞美人，花心在 12.5 秒处接到红伞的伞尖，转动方向保持一致。 | 间奏留白。 |
| 15–23 秒 | 镜头拉开，人物沿小路走入树影，裙摆、伞面和草木分别运动。 | 「夏天」「吹成了」落在左侧阴影里。 |
| 23–30 秒 | 人物消失，小路和光线留在原处。 | 「你」落在原先人物所在的位置，随后留白。 |

## 在 Windows 试听

从仓库根目录用 PowerShell 执行。音频生成脚本需要 Python、NumPy 和 SciPy，压缩为 FLAC 需要 FFmpeg。已有对应音频时可直接用最后一条命令打开。

```powershell
cargo build -p forma-hifi --release --locked
python scripts/monet-score.py target/monet/Summer.wav
ffmpeg -v error -y -i target/monet/Summer.wav -c:a flac -metadata 'title=伞下的夏天' -metadata 'artist=Forma' -metadata 'album=莫奈' target/monet/Summer.flac
Copy-Item -LiteralPath apps/forma-hifi/resources/monet/summer.ttml -Destination target/monet/Summer.ttml
.\target\release\forma-hifi.exe --preview-lyrics .\target\monet\Summer.flac
```

试听使用临时曲库、共享音频输出和 35% 的应用音量，直接进入沉浸页。在舞台上按空格暂停或继续，按 `F` 退出沉浸，按 `Shift+F` 切换全屏。普通启动时，在歌词页选择「莫奈」即可让自己的歌曲使用这套演出。

## 换一首歌时

[分镜代码](../apps/forma-hifi/src/lyrics_page/studio/monet.rs)按照歌词密度、间奏和副歌安排镜头。长曲在红伞、树荫和花间换焦等段落间切换。曲目标识也会影响取景、草木、光线和排字位置，本地文件移动后部分细节可能变化。各曲共用同一组美术素材。

[画面合成](../apps/forma-hifi/src/lyrics_page/studio/monet/native/landscape.rs)和[模型](../apps/forma-hifi/src/lyrics_page/studio/monet/native/models.rs)在每帧按时间求值。Windows 上的 [D3D11 绘制](../crates/forma-gpu/src/d3d11/oil_stage.rs)直接使用 GPUI 的渲染目标。启用「减少动效」后保留静止风景和当前歌词。

## 记录播放器实际运行时的帧间隔

如果需要检查本机播放情况，启动时带上 `--timing` 和一个尚不存在的文件名。试听会正常发声。

```powershell
$log = Join-Path $PWD ("target/monet/run-" + [guid]::NewGuid() + ".jsonl")
.\target\release\forma-hifi.exe --preview-lyrics .\target\monet\Summer.flac --timing $log
```

每个 `monet_frame` 的 `elapsed_ms` 是相邻两次沉浸页渲染回调之间的毫秒数。以 `local_first_output` 的 `since_start_ms` 为界，分开统计启动和播放阶段。这个指标不包括显示器呈现和音频设备延迟。

## 复查画面和同步

Windows 桌面下在单独的 PowerShell 会话中运行。以下命令使用隐藏窗口和虚拟音频输出，不会把试听声音送到扬声器。画面时钟与音频计数器的差异不包括声卡、蓝牙或显示器延迟。

```powershell
$env:FORMA_MONET_SAMPLE = (Resolve-Path target/monet/Summer.flac).Path
$env:FORMA_UI_FRAMES = Join-Path $PWD 'target/monet/live'
cargo test -p forma-hifi --bin forma-hifi --release --locked play_monet_sample -- --ignored --nocapture --test-threads=1
Remove-Item Env:FORMA_MONET_SAMPLE
```

上一步会输出 `preview seed`。把这个数字作为字符串赋给 `$env:FORMA_PV_SONG` 即可在下面的离线渲染中匹配该曲目的取景。未指定时使用默认种子。第一次运行导出静帧，检查回拖后的文字位置和像素。第二次运行导出 1080p60 无声视频并输出分项耗时。最后一条命令加入配乐。

```powershell
$env:FORMA_PV_FRAMES = Join-Path $PWD 'target/monet/frames'
$env:FORMA_PV_MONET = '1'
$env:FORMA_PV_HD = '1'
cargo test -p forma-hifi --bin forma-hifi --release --locked render_lyric_frames -- --ignored --nocapture --test-threads=1
$env:FORMA_PV_PROFILE = '1'
$env:FORMA_PV_MOVIE = '1'
$env:FORMA_PV_FPS = '60'
cargo test -p forma-hifi --bin forma-hifi --release --locked render_lyric_frames -- --ignored --nocapture --test-threads=1
ffmpeg -v error -y -i target/monet/frames/monet.mp4 -i target/monet/Summer.flac -map 0:v:0 -map 1:a:0 -c:v copy -c:a aac -b:a 256k -movflags +faststart target/monet/Summer.mp4
```

`GPU scene pass` 仅测量画面合成的 GPU 时间。`CPU layout` 包含 GPUI 排版和绘制准备。`frame including readback` 还包括离线导出时从显存读回像素的等待时间。播放器正常播放时无需逐帧读回。导出帧率由采样设置决定，实际播放帧率取决于硬件和显示器。
