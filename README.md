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

forma 把收藏、正在播放、推荐和播放队列放在同一个空间全景中。用滚轮展开一张卡片，收回时以物理弹簧归位。当前源码版为播放页和沉浸舞台提供 **10 套歌词主题**，并内置 64-bit DSP 调音台、DSD DoP、WASAPI 独占直通与桌面穿透歌词。

## 开始使用

1. 下载并解压 Windows x64 ZIP，运行 `forma-hifi.exe`。
2. 打开「设置 → 曲库」，选择存放本地音乐的文件夹。
3. 把鼠标移到收藏或播放卡片上，向上滚动展开；在展开页空白处向下滚动收回。

| 操作 | 入口 |
| --- | --- |
| 搜索曲目 | `Ctrl+K`，或收藏展开后的「搜索曲库」 |
| 直达歌词页（当前源码版） | 点击播放卡上的「歌词」或歌词预览，也可以点底栏歌名或歌手 |
| 切换封面与歌词（当前源码版） | 按 `L` 或点播放页右上角的「歌词」或「封面」。按 `Esc` 或点左上角返回键回到原页 |
| 切换歌词主题（当前源码版） | 在歌词页点右上角的主题名，窄窗中点「样式」。也可以用 `Ctrl+K` 搜索主题名 |
| 调整歌词字体（当前源码版） | 在主题下方选择「随主题」「黑体」「宋体」「楷体」或「行楷」，八套动态排版主题分别记忆 |
| 进入 / 退出沉浸模式 | `F`（`Shift+F` 全屏），或底栏悬浮 Dock 按钮 |
| 打开控制中心（场景 / 歌词 / 音质 / DSP） | `G`，或底栏「控制中心」 |
| 桌面歌词鼠标穿透锁定 / 解锁 | `Ctrl+Shift+L`、控制中心开关、或悬停歌词顶中「解除穿透」 |
| 更换舞台背景与外观材质 | 控制中心或「设置 → 外观」 |
| 切换音频设备、独占模式与 10 段 EQ | 控制中心「音质」或「设置 → 音频输出 / 音效 DSP」 |

### 歌词主题（当前源码版）

![罗马、莫奈与专辑取色的实机对照，上排为同一句中文歌词，下排为间奏](docs/assets/forma/lyric-gallery.jpg)

罗马、莫奈和专辑取色根据曲目、歌词时间戳和副歌标记安排镜头。间奏与无歌词曲目也有独立的背景演出。选择「随主题」即可使用内置的中文字体，无需在系统中安装。字体来源与许可见 [第三方声明](apps/forma-hifi/NOTICE.md)。

| 主题 | 画面与动效 |
| --- | --- |
| 罗马 | 站酷小薇体配合石刻明暗，镜头在拱廊与穹顶之间切换，阳光穿过天窗。 |
| 莫奈 | 马善政毛笔字在花田和花瓣间横排或竖排。云影、光线和飞鸟随播放移动，画笔铺色完成转场。 |
| 专辑取色 | 站酷庆科黄油体搭配从封面提取的六种颜色。唱片旋转，色谱随音乐起伏。 |
| 切镜 | 和纸折光与一轮朱日。正文用等线，重音落在朱红色宋体上。连续短句依次占据不同的空白，部分中日文短句由右向左竖排。 |
| 星图 | 深蓝星尘中，细金线沿词组延伸。仿宋字浮现时，星芒落在当前音节上。 |
| 反相 | 暗房的红光随句子移动，只在重音词上显出一条负片，黑体字随之反白或反黑。 |
| 水镜 | 行楷落入淡墨，倒影落在已唱的字下方。每圈涟漪留在原处，随水面慢慢消退。 |
| 琴弦 | 圆体与一束青白色光弦。唱到的字轻轻弹起，振动沿弦衰减。 |
| 雾笺手写 | 在雾窗上逐笔书写。笔画数据已内置。整句包含未收录的字时，改用系统字体显示该句。 |
| 经典滚动 | 跟随当前行，可用滚轮浏览上下文。 |

前八套主题默认开启「逐字」。中文与日文按字出现，拉丁字母按词出现。播放进度决定字的位置、入场和光影，回拖后可重看。关闭「逐字」可提前读整句，打开「减少动效」可停用背景和入场动画。点已出现的词组能跳转到对应时间。没有逐字时间戳时，会根据句长和标点估算节奏。

新配置默认使用切镜。旧版手写和滚动选择保持不变，其他旧场景会映射到相近的新主题。其他主题、手动选择的字体和内置字库未覆盖的字符会使用系统字体。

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

使用 Windows x64、Rust **1.95 或更新版本**，以及带 MSVC C++ 工具和 Windows SDK 的 Visual Studio Build Tools。

```powershell
git clone https://github.com/will040124-ctrl/forma.git
cd forma
cargo build --locked --release -p forma-hifi
.\target\release\forma-hifi.exe
```

程序入口在 [`apps/forma-hifi`](apps/forma-hifi)，音频输出、GPU 着色器与曲库分别位于 [`crates/forma-audio`](crates/forma-audio)、[`crates/forma-gpu`](crates/forma-gpu) 和 [`crates/forma-library`](crates/forma-library)。

## 许可证

forma 应用及所链接的 Folia 组件采用 [AGPL-3.0-only](LICENSE)。Forma 自有框架、音频与曲库 crate 采用 [Apache-2.0](LICENSE-APACHE)。第三方组件及来源见 [NOTICE](apps/forma-hifi/NOTICE.md)。
