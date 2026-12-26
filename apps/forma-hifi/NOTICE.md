# forma — 第三方声明

本应用（`apps/forma-hifi`）以 **AGPL-3.0-only** 发布，因其链接以下 AGPL 上游：

- **Folia-rust** — https://github.com/Techuouo520/Folia-rust
  rev `cdb110dcd54db5cc41c1052f866d1ddac1a044d3`（2026-11-30 main）。
  复用范围：`folia-lyrics`（歌词格式探测与解析：LRC / 增强 LRC / SRT / VTT / TTML / YRC / QRC / KRC）
  、`folia-core`（行/逐字时间轴类型）、`folia-omni`（在线音源接口）和 `folia-store`（存储组件）。
  Forma HiFi 1.0 对该解析器作了本地修改，支持 SRT、同句多时间标签、文件偏移、跨格式对齐和独立和声。
  渲染、动效与界面由 Forma UI 实现。
  未复用其 wgpu 渲染栈（folia-render / folia-ui / cryoglyph）。
  **发行源码**：源码包内含随该版本构建的组件和许可证。上游工作区的 Rust 版本被设为 1.95，便于使用当前工具链构建。

其余依赖许可：

- 播放器使用 [LXGW Marker Gothic 霞鹜漫黑](https://github.com/lxgw/LxgwMarkerGothic)、[Gowun Dodum](https://github.com/google/fonts/tree/main/ofl/gowundodum)、[Caveat Brush](https://github.com/google/fonts/tree/main/ofl/caveatbrush)、[Marck Script](https://github.com/google/fonts/tree/main/ofl/marckscript) 和 [ZCOOL QingKe HuangYou](https://github.com/google/fonts/tree/main/ofl/zcoolqingkehuangyou)。原始字体与各自的 SIL Open Font License 1.1 见 `resources/fonts/`。雾笺和留痕补字另使用 Nanum Brush Script 和 LXGW WenKai Lite 的原始字形。Windows 版本内嵌七份许可原文（RCDATA 104、106、108–112）。
- **AnimCJK**（雾笺和留痕手写笔画）— Arphic Public License。程序内置 Folia-rust 提供的原始笔画包，来源和许可证见 `vendor/folia-rust/assets/nebbia/` 的 `NOTICE.txt`、`COPYING.txt` 与 `ARPHICPL.TXT`。Windows 版本同时包含这三份原文（RCDATA 101–103）。
- **symphonia** 0.6.1 — MPL-2.0（仅调用 API，未修改其源文件）
- **symphonia-adapter-libopus** 0.3.0（许可证见 licenses/symphonia-adapter-libopus-MIT.txt），通过 **opusic-sys** 0.7.9 使用 **libopus**（许可证见 licenses/libopus-COPYING.txt）。
- **ncmdump** 0.8.0 — MIT（ncm 本地解密，经 forma-library 引入；仅限本人下载文件自用转换）
- **wasapi** 0.28.0 — MIT
- **lofty** 0.25.5 — MIT / Apache-2.0
- **realfft** 3.5.1 — MIT
- **[rust-pinyin](https://github.com/mozillazg/rust-pinyin)** 0.10.0 — MIT（本地拼音检索，数据来自 pinyin-data）
- **chrono** 0.4.45 — MIT / Apache-2.0（按本地日期整理听歌历史）
- **image** 0.25 — MIT / Apache-2.0
- **rustybuzz** 0.20.1 — MIT（见 licenses/rustybuzz-MIT.txt）
- **tiny-skia** 与 **tiny-skia-path** 0.11.4 — BSD-3-Clause（见 licenses/tiny-skia-BSD.txt）
- **unicode-segmentation** 1.13.3 — MIT（见 licenses/unicode-segmentation-MIT.txt）
- **ttf-parser** 0.25.1 — MIT（见 licenses/ttf-parser-LICENSE-MIT.txt）
- **GPUI (gpui-pre)** 0.3.14 — Apache-2.0（zed 快照 f126950）
- **icu_segmenter**（经 folia-lyrics 引入）— Unicode-DFS-2016 / MIT（ICU4X 数据）

仓库其余 crate（`forma-*`、`forma-audio`、`forma-library`）保持 Apache-2.0。
试听包中的原创器乐由 `scripts/monet-score.py`、`scripts/reel-score.py` 和 `scripts/mad-studies.py` 合成。封面由 Forma 专辑取色场景和试听脚本绘制。
「构筑手稿」中的建筑结构线、排线和歌词笔迹均由播放器实时绘制。

## musicnn MSD_vgg

音乐地图使用 [Jordi Pons 与 Universitat Pompeu Fabra 音乐技术组的分类器](https://github.com/jordipons/musicnn/tree/516acb2a0ff5ef73f64547898e018e793152c506/musicnn/MSD_vgg)。Forma 将作者发布的 MSD_vgg 推理权重转换为 ONNX，转换过程见源码包的 `apps/forma-hifi/resources/models/convert_msd_vgg.py`。原始许可如下。

Copyright (c) Music Technology Group, Universitat Pompeu Fabra 2019. Code developed by Jordi Pons (www.jordipons.me).

Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that the above copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
