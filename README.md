# Forma HiFi

Forma HiFi 是 Windows 音乐播放器，支持本地曲库、WASAPI 共享和独占优先、可选输出设备，以及多种逐字歌词舞台。

## Windows Beta

从 [GitHub Releases](https://github.com/will040124-ctrl/Forma-HiFi/releases) 下载 Windows x64 压缩包，解压后启动 `forma-hifi.exe`。首次使用时，在「设置 → 曲库」选择音乐文件夹。

## 从源码构建

使用 Rust 1.95 或更新版本，以及带 C++ 工具的 Microsoft Visual Studio Build Tools 和 Windows SDK。

```powershell
cargo build --locked --release -p forma-hifi
```

构建产物位于 `target/release/forma-hifi.exe`。

## 许可证

Forma HiFi 应用及所链接的 Folia 组件采用 AGPL-3.0-only。Forma 自有的框架与音频、曲库 crate 采用 Apache-2.0。第三方许可和来源见 [NOTICE](apps/forma-hifi/NOTICE.md) 及各 vendored 依赖内的许可证。
