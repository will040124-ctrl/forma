# Forma HiFi — 桌面歌词真·鼠标穿透、下载封面内嵌与胶片暗房/杂志编辑风原创视觉设计

Date: 2026-12-06

## 1. 桌面歌词真·鼠标穿透 (`window_chrome.rs`, `desktop_lyrics.rs`, `immersive.rs`, `hub.rs`)
- **Win32 根因修复**：GPUI 在 Windows 下的透明弹出窗口使用 `WS_EX_NOREDIRECTIONBITMAP`（DirectComposition），未附加 `WS_EX_LAYERED` 时单独设置 `WS_EX_TRANSPARENT` 不会将鼠标点击透传给下层窗口。
- **实现**：
  - `window_chrome::lyrics_frame` 在 `click_through == true` 时同时设置 `WS_EX_LAYERED | WS_EX_TRANSPARENT`（不调用 `UpdateLayeredWindow`，保持 DirectComposition 渲染不变）；`click_through == false` 时清除 `WS_EX_TRANSPARENT`（同时移除 `WS_EX_LAYERED` 或仅移除 `WS_EX_TRANSPARENT` 以免影响非锁定态交互——实测移除 `WS_EX_TRANSPARENT` 即可恢复正常命中，移除两者最干净）。
  - 保留锁定态悬停顶部居中 `152×38` 区域呼出「解锁」胶囊（短暂取消穿透供点击）。
  - 主窗口控制中心与 Hub 设置增加「桌面歌词锁定穿透」开关（开启桌面歌词时显示或可随时联动切换），与桌面歌词弹窗「锁定」双向同步并发出 Toast 反馈。

## 2. 单曲与整专下载高清封面内嵌 (`crates/forma-library`, `apps/forma-hifi/src/netease.rs`)
- **`forma-library::tag`**（基于工作区已有 `lofty = 0.25.5`）：
  - 提供 `embed_track_metadata(path, title, artist, album, cover_bytes)`：读取音频容器，写入 `Title` / `Artist` / `Album`，并将 `cover_bytes`（识别 MIME 为 `Jpeg` / `Png`）作为 `PictureType::CoverFront` 写入主标签；写入失败返回 `Err` 而不破坏原文件。
- **`forma-library::cover::cover_rgba` 兜底扩展**：
  - 优先读取音频内嵌封面 → 回退同名 sidecar（`<stem>.jpg` / `.jpeg` / `.png` / `.webp`）→ 回退所在目录 `cover.png` / `cover.jpg` / `folder.jpg`。
- **`apps/forma-hifi/src/netease.rs`**：
  - `download_track`：拉取 `song.cover_url`（`1024px`），先对临时音频文件调用 `forma_library::embed_track_metadata` 内嵌封面与基础标签；若该格式不支持标签内嵌则保存 `<stem>.jpg` 兜底，再原子重命名入库并写入 `.lrc`。
  - `download_album`：下载 `cover.png` 后，把封面字节与每首曲目的 `title`/`artist`/`album` 同步内嵌进专辑内各音轨。

## 3. 原创 D3D11 动态背景 × 2 (`crates/forma-gpu`, `apps/forma-hifi/src/lyric_backdrop.rs`)
`StageBackdropMode` 由 7 项扩展为 9 项，均运行于原生 D3D11 `cs_5_0` `960×540` 复用 `D3D11Target` 单目标纹理池，带 IGN TPDF 抗色带抖动，自动接入桌面透明叠层与弹簧交叉溶解：
- **`CinemaBokeh`（胶片暗房）**：`cinema_bokeh.hlsl` + `CinemaBokehUniforms`
  - 变形宽银幕 `1.85:1` 纵向椭圆散景光斑（多景深圆盘 + 亮环边缘 + 柔和光晕），颜色映射专辑 6 色；
  - 暖色边缘胶片漏光（Light Leak）、瞬态触发横向变形镜头眩光（Anamorphic Streak）、柔和暗角与 35mm 银盐细颗粒。
- **`LiquidChrome`（液态铬光）**：`liquid_chrome.hlsl` + `LiquidChromeUniforms`
  - 3 层域扭曲流体高度场中心差分法线，映射专辑 6 色环境反射球 + 高光镜面反射 + 薄膜虹彩菲涅耳（Iridescent Fresnel）；
  - 亮色偏拉丝铂银珠光、暗色偏黑曜液态铬，低频/中频调制液面波速与曲率，人声能量调制高光锐度。

## 4. 原创歌词动效 × 2 (`apps/forma-hifi/src/lyrics_page.rs`)
`LyricStyle` 由 7 项扩展为 9 项，完全支持逐字扫光、译文/罗马音、副歌增强、和声胶囊与减少动效：
- **`Editorial`（杂志大字报）**：
  - 左对齐高张力唱片杂志网格：顶部极细等宽行号与时间戳印记（如 `04 / 32 · 01:18`）+ 随演唱进度展开的专辑强调色极细标尺；
  - 正文按语义分行、自动放大高亮核心重音词、副歌行加粗提亮；下方紧凑杂志脚注呈现译文与罗马音；新句以干脆纵轴位移滑入。
- **`NeonEcho`（柔光重影）**：
  - 胶片暗房双曝光美学：主词居中锐利逐字扫光，背后叠绘两层随 `audio_energy`（低频+人声）呼吸微偏移的半透明专辑色重影层与高光柔晕；退场句轻盈淡散；减少动效下收敛为静谧微光。
