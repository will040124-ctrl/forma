<p align="center">
  <img src="docs/assets/forma/icon.png" width="76" height="76" alt="forma 应用图标">
</p>

<h1 align="center">forma</h1>

<p align="center"><strong>基于 Rust × GPUI 的 Windows 原生 Hi-Fi 音乐播放器</strong></p>

<p align="center">
  <a href="https://github.com/will040124-ctrl/forma/releases/download/v0.2.0/forma-hifi-v0.2.0-windows-x64.zip"><strong>下载 Windows x64 v0.2.0</strong></a>
  · <a href="https://github.com/will040124-ctrl/forma/releases">版本记录</a>
  · <a href="#从源码构建">从源码构建</a>
</p>

![forma 全景，展示本地专辑、正在播放、推荐与队列](docs/assets/forma/overview.jpg)

forma 把收藏、正在播放、推荐和播放队列放在同一个空间全景中。用滚轮展开一张卡片，收回时以物理弹簧归位。播放页和沉浸舞台提供 **7 套配对背景与歌词场景**，并内置 64-bit DSP 调音台、DSD DoP、WASAPI 独占直通与桌面穿透歌词。

## 开始使用

1. 下载并解压 Windows x64 ZIP，运行 `forma-hifi.exe`。
2. 打开「设置 → 曲库」，选择存放本地音乐的文件夹。
3. 把鼠标移到收藏或播放卡片上，向上滚动展开；在展开页空白处向下滚动收回。

| 操作 | 入口 |
| --- | --- |
| 搜索曲目 | `Ctrl+K`，或收藏展开后的「搜索曲库」 |
| 进入 / 退出沉浸模式 | `F`（`Shift+F` 全屏），或底栏悬浮 Dock 按钮 |
| 打开控制中心（场景 / 歌词 / 音质 / DSP） | `G`，或底栏「控制中心」 |
| 桌面歌词鼠标穿透锁定 / 解锁 | `Ctrl+Shift+L`、控制中心开关、或悬停歌词顶中「解除穿透」 |
| 更换舞台背景与外观材质 | 控制中心或「设置 → 外观」 |
| 切换音频设备、独占模式与 10 段 EQ | 控制中心「音质」或「设置 → 音频输出 / 音效 DSP」 |

## 核心特性（v0.2.0）

- **舞台背景与逐字歌词**支持经典滚动、雾笺雨窗、3D 环幕星轨、3D 空间纵深、黑胶典藏杂志、柔光重影与心象诗笺。动态背景在 Windows 上使用 D3D11 渲染，可与「透出桌面」叠加。
- **歌词格式与桌面显示**支持增强 LRC、YRC、TTML 的逐字时间戳、双语译文与罗马音，以及可穿透鼠标的独立桌面歌词。
- **发烧级音频链路与 64-bit DSP：**
  - **WASAPI 独占（Bit-Perfect）：** 20ms 对齐事件驱动、零热路径堆分配、无锁环形缓冲计数、静音预填与余弦防爆音淡入淡出。
  - **64-bit DSP 工作室调音台：** 10 段参数均衡器（PEQ）+ 实时 Biquad 频响曲线 + AutoEQ/EqualizerAPO `.txt` 导入 + 自动前置防削波 + BS2B 耳机交叉馈送 + ReplayGain 响度均衡。
  - **DSD（`.dsf`/`.dff`）：** 硬件支持时自动 **DoP v1.1** 24-bit 独占直通并绕过软件 DSP，其余设备无缝 64-tap FIR 降采样播放。
  - **专业音频仪表：** 对数频谱、±45° Goniometer 相位示波器、双极相位相关度与实时 LUFS/DR 读数。
- **本地曲库 & 在线音乐：** 支持本地专辑 / 歌手 / 文件夹 / 智能歌单四视图与原生 **CUE 分轨**（UTF-8 / GBK）；连接网易云音乐后支持在线播放、单曲/整专一键下载，并自动拉取 `1024px` 高清封面与元数据内嵌写入音频文件。
- **原生 D3D11 低内存管线：** Windows 离屏计算全面使用原生 Direct3D 11 (`cs_5_0`) Compute Shader，与 GPUI 共享同一套 `d3d11.dll` 图形栈，无冗余 Vulkan/wgpu 常驻开销。

![forma 歌词页，当前歌词随播放逐字高亮，背景颜色来自封面](docs/assets/forma/lyrics.jpg)

## 从源码构建

使用 Windows x64、Rust **1.92 或更新版本**，以及带 MSVC C++ 工具和 Windows SDK 的 Visual Studio Build Tools。

```powershell
git clone https://github.com/will040124-ctrl/forma.git
cd forma
cargo build --locked --release -p forma-hifi
.\target\release\forma-hifi.exe
```

程序入口在 [`apps/forma-hifi`](apps/forma-hifi)，音频输出、GPU 着色器与曲库分别位于 [`crates/forma-audio`](crates/forma-audio)、[`crates/forma-gpu`](crates/forma-gpu) 和 [`crates/forma-library`](crates/forma-library)。

## 许可证

forma 应用及所链接的 Folia 组件采用 [AGPL-3.0-only](LICENSE)。Forma 自有框架、音频与曲库 crate 采用 [Apache-2.0](LICENSE-APACHE)。第三方组件及来源见 [NOTICE](apps/forma-hifi/NOTICE.md)。
