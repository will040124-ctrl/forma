# forma — 第三方声明

本应用（`apps/forma-hifi`）以 **AGPL-3.0-only** 发布，因其链接以下 AGPL 上游：

- **Folia-rust** — https://github.com/Techuouo520/Folia-rust
  rev `cdb110dcd54db5cc41c1052f866d1ddac1a044d3`（2026-11-30 main）。
  复用范围：`folia-lyrics`（歌词格式探测与解析：LRC / 增强 LRC / VTT / TTML / YRC / QRC / KRC）
  、`folia-core`（行/逐字时间轴类型）、`folia-omni`（在线音源接口）和 `folia-store`（存储组件）。
  渲染、动效与界面由 Forma UI 实现。
  未复用其 wgpu 渲染栈（folia-render / folia-ui / cryoglyph）。
  **发行源码**：源码包内含随该版本构建的组件和许可证。上游工作区的 Rust 版本被设为 1.95，便于使用当前工具链构建。

其余依赖许可：

- 播放器使用 [LXGW Marker Gothic 霞鹜漫黑](https://github.com/lxgw/LxgwMarkerGothic)、[Gowun Dodum](https://github.com/google/fonts/tree/main/ofl/gowundodum)、[Caveat Brush](https://github.com/google/fonts/tree/main/ofl/caveatbrush)、[Marck Script](https://github.com/google/fonts/tree/main/ofl/marckscript) 和 [ZCOOL QingKe HuangYou](https://github.com/google/fonts/tree/main/ofl/zcoolqingkehuangyou)。原始字体与各自的 SIL Open Font License 1.1 见 `resources/fonts/`。Windows 版本内嵌五份许可原文（RCDATA 104、106、108–110）。
- **AnimCJK**（雾笺手写笔画）— Arphic Public License。程序内置 Folia-rust 提供的原始笔画包，来源和许可证见 `vendor/folia-rust/assets/nebbia/` 的 `NOTICE.txt`、`COPYING.txt` 与 `ARPHICPL.TXT`。Windows 版本同时包含这三份原文（RCDATA 101–103）。
- **symphonia** 0.6.1 — MPL-2.0（仅调用 API，未修改其源文件）
- **ncmdump** 0.8.0 — MIT（ncm 本地解密，经 forma-library 引入；仅限本人下载文件自用转换）
- **wasapi** 0.28.0 — MIT
- **lofty** 0.25.5 — MIT / Apache-2.0
- **realfft** 3.5.1 — MIT
- **[rust-pinyin](https://github.com/mozillazg/rust-pinyin)** 0.10.0 — MIT（本地拼音检索，数据来自 pinyin-data）
- **chrono** 0.4.45 — MIT / Apache-2.0（按本地日期整理听歌历史）
- **image** 0.25 — MIT / Apache-2.0
- **ttf-parser** 0.25.1 — MIT（见 licenses/ttf-parser-LICENSE-MIT.txt）
- **GPUI (gpui-pre)** 0.3.14 — Apache-2.0（zed 快照 f126950）
- **icu_segmenter**（经 folia-lyrics 引入）— Unicode-DFS-2016 / MIT（ICU4X 数据）

仓库其余 crate（`forma-*`、`forma-audio`、`forma-library`）保持 Apache-2.0。
试听包中的原创器乐由 `scripts/monet-score.py`、`scripts/reel-score.py` 和 `scripts/mad-studies.py` 合成。封面由 Forma 专辑取色场景和试听脚本绘制。
「构筑手稿」中的建筑结构线、排线和歌词笔迹均由播放器实时绘制。
