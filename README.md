<p align="center">
  <img src="docs/assets/forma/icon.png" width="76" height="76" alt="forma 应用图标">
</p>

<h1 align="center">forma</h1>

<p align="center"><strong>基于 Rust × GPUI 的 Windows 原生音乐播放器</strong></p>

<p align="center">
  <a href="https://github.com/will040124-ctrl/forma/releases/download/v0.1.0-beta.2/forma-v0.1.0-beta.2-win-x64.zip"><strong>下载 Windows x64 Beta</strong></a>
  · <a href="https://github.com/will040124-ctrl/forma/releases">版本记录</a>
  · <a href="#从源码构建">从源码构建</a>
</p>

![forma 全景，展示本地专辑、正在播放、推荐与队列](docs/assets/forma/overview.jpg)

forma 把收藏、正在播放、推荐和播放队列放在同一个全景中。用滚轮展开一张卡片，收回时回到原位。进入播放页后，可以在封面和逐字歌词间切换，背景渐变会随封面取色并持续流动。

## 开始使用

1. 下载并解压 Windows x64 ZIP，运行 `forma.exe`。
2. 打开「设置 → 曲库」，选择存放本地音乐的文件夹。
3. 把鼠标移到收藏或播放卡片上，向上滚动展开。在展开页的空白处向下滚动即可收回。

| 操作 | 入口 |
| --- | --- |
| 搜索曲目 | `Ctrl+K`，或收藏展开后的「搜索曲库」 |
| 切换封面和歌词 | 播放页底部的「封面 / 歌词」 |
| 更换歌词样式 | 播放页「调节」 |
| 更换背景和卡片材质 | 「设置 → 外观」 |
| 选择音频设备、查看输出链路 | 「设置 → 音频输出」 |

## 播放与个性化

- **本地曲库与在线音乐。** 浏览本地专辑、搜索曲目和查看播放队列。连接网易云音乐后，可以使用账号权限范围内的在线播放与推荐。
- **逐字歌词。** 提供经典滚动、流光、组曲和倾诉。支持同名歌词文件；逐字时间戳可由增强 LRC、YRC 或 TTML 提供。
- **全景背景。** 支持静态图片、GIF、APNG 和本地 MP4。视频按窗口的物理像素取样并等比裁切。「透出桌面」可直接显示窗口后方的动态壁纸。使用壁纸时，播放页的渐变背景也会轻微透光。
- **WASAPI 输出。** 支持切换设备、共享和独占优先模式，可以查看实际输出链路及独占回退状态。

![forma 歌词页，当前歌词随播放逐字高亮，背景颜色来自封面](docs/assets/forma/lyrics.jpg)

## 原生实现与本机实测

播放核心与界面使用 **Rust** 编写。**GPUI** 负责原生窗口、GPU 界面渲染和空间动效。音频通过 Symphonia 解码并输出到 WASAPI，本地 MP4 背景由 Windows Media Foundation 逐帧解码。

| 指标 | 本机结果 | 采样条件 |
| --- | --- | --- |
| 启动到主窗口出现 | **0.37 秒** | Windows，`v0.1.0-beta.1`，9 次启动的中位数 |
| 主界面待机内存 | **32.19 MiB** | Windows，`v0.1.0-beta.1`，演示曲库、无播放，进程树私有工作集 20 次采样的中位数 |

## 从源码构建

使用 Windows x64、Rust **1.95 或更新版本**，以及带 MSVC C++ 工具和 Windows SDK 的 Visual Studio Build Tools。

```powershell
git clone https://github.com/will040124-ctrl/forma.git
cd forma
cargo build --locked --release -p forma-hifi
.\target\release\forma-hifi.exe
```

程序入口在 [`apps/forma-hifi`](apps/forma-hifi)，音频输出与曲库分别位于 [`crates/forma-audio`](crates/forma-audio) 和 [`crates/forma-library`](crates/forma-library)。

## 许可证

forma 应用及所链接的 Folia 组件采用 [AGPL-3.0-only](LICENSE)。Forma 自有框架、音频与曲库 crate 采用 [Apache-2.0](LICENSE-APACHE)。第三方组件及来源见 [NOTICE](apps/forma-hifi/NOTICE.md)。
