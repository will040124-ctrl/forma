# Forma UI 2.0 分阶段 Codex 执行任务书

> 使用方式：本任务书对应规格书 [2026-12-05-forma-ui-2.0-glass-and-immersive-spec.md](file:///d:/Forma_UI/docs/superpowers/specs/2026-12-05-forma-ui-2.0-glass-and-immersive-spec.md)。
> 按 **Milestone 1 → Milestone 2 → Milestone 3 → Milestone 4** 顺序，每次复制对应里程碑的提示词发给 Codex 即可。每个里程碑完成后跑通对应校验，再进入下一阶段。

---

## 全局前置约束（每次派发任务建议保留或让 Codex 阅读）

1. **`wgpu` 版本为 `30`（`crates/forma-gpu`）**：
   - 使用 `wgpu::InstanceDescriptor::new_without_display_handle()`、`PipelineLayoutDescriptor { immediate_size: 0, .. }`、`wgpu::PollType::wait_indefinitely()`。
   - **禁止新开第二个 `wgpu::Device`**：所有新增 Compute Shader 必须复用 `crates/forma-gpu/src/lib.rs` 里已有的 `GpuContext::shared()`。
   - 保持同步缓存目标（`Mutex<Option<...>>`）以复用 storage texture 与 readback staging buffer，避免每帧分配显存。
2. **GPUI `RenderImage` 像素格式**：
   - GPUI 在 Windows 端消费 **BGRA8**；将 Compute 输出 RGBA8 转为 `gpui::RenderImage` 时必须交换 R/B 通道（参考 `apps/forma-hifi/src/visual.rs::rgba_to_render_image`）。
   - 每次替换或销毁缓存的 `Arc<RenderImage>` 时，**必须调用 `let _ = window.drop_image(old)`**，严禁显存泄漏。
3. **Windows 下的 Cargo 测试与构建命令禁忌**：
   - **不要把 `-p forma-components` 和 `-p forma-audio` / `-p forma-hifi` 合并在同一条 `cargo test` 命令里**，需分 crate 独立执行。
   - 在 Windows 上构建/测试重型 crate（如 `forma-components`、`forma-hifi`）时加上 `-j 2`，避免并行 rustc 导致内存映射报错（`os error 1455`）。
4. **必须保持已有公开 API 兼容**：
   - 现有 `ControlPalette`、`ControlMetrics`、`Button`、`Slider`、`Toggle`、`Tabs` 构造签名尽量提供合理默认值，不破坏已有集成测试。

---

## Milestone 1：Theme Token 与 Dual-Kawase 实时玻璃引擎底座

### 派发给 Codex 的提示词

```text
请先阅读 `docs/superpowers/specs/2026-12-05-forma-ui-2.0-glass-and-immersive-spec.md` 第 1~3 章（特别是 Token 规范、Dual-Kawase 金字塔与 GlassPlate），然后严格按以下任务完成 Milestone 1，不要提前改 `apps/forma-hifi` 的页面代码：

1. 升级 `crates/forma-theme`:
   - 在 `src/tokens.rs` 新增 `RadiusScale`（CHIP=8, CONTROL=10, TILE=14, SHEET=24, DOCK=22）。
   - 在 `src/component.rs` 新增 `GlassTokens` 与 `ElevationTokens`，为 `ControlPalette::DARK` 与 `ControlPalette::LIGHT` 提供对应的 `.glass()` / `.elevation()` 默认实现（雾白晨光 & 暗夜曜石），并补全单元测试验证对比度与字段约束。
2. 升级 `crates/forma-material`:
   - 在 `src/material.rs` 新增 `GlassTier::{UltraThin, Dock, Sheet, Popover, Card}` 枚举及参数映射方法，保留现有 `AetherPreset` / `MaterialSpec` 兼容。
3. 升级 `crates/forma-gpu`:
   - 新增 `src/dual_kawase.wgsl` 与 `src/kawase.rs`（或扩展 `backdrop.rs`），基于共享 `GpuContext::shared()` 实现 3~4 级 Dual-Kawase Downsample（5-tap）+ Upsample（8-tap）Compute 管线。
   - 扩展 `GpuBackdrop`，支持输入一帧 RGBA8 缓冲（或保留内部最后一次 `render_latent` 输出纹理 + 帧 `stamp` 缓存）并输出 1/4 分辨率的高斯级模糊 RGBA8，用于玻璃折射采样。
   - 在 `crates/forma-gpu` 编写单元测试，验证 Dual-Kawase 模糊后高频棋盘格方差显著平滑且 stamp 缓存命中时输出一致。
4. 升级 `crates/forma-gpui`:
   - 新增 `src/glass_plate.rs` 并导出到 `crates/forma-gpui/src/lib.rs`：提供 `GlassBackdropFrame { image: Arc<RenderImage>, stamp: u64 }` 与 `paint_glass_plate(window, bounds, radius, tier, palette, backdrop: Option<&GlassBackdropFrame>)` 工具，能按组件窗口 `bounds` 归一化 `uv_rect` 实时绘制模糊背景切片 + 柔雾底色 + 1px `plate_rim` 内高光描边，无 `backdrop` 时平滑回退为渐变磨砂。
5. 运行验证：
   - `cargo test -p forma-theme`
   - `cargo test -p forma-material`
   - `cargo test -p forma-gpu`
   - `cargo test -p forma-gpui -j 2`
   全部通过后汇报修改文件与测试结果。
```

### 验收标准
- `forma-theme` / `forma-material` / `forma-gpu` / `forma-gpui` 单元测试全部通过；
- `forma-gpu` 单测验证 Dual-Kawase 在真机 GPU（若存在）上编译并显著平滑棋盘高频纹理，无 adapter 时优雅跳过。

---

## Milestone 2：`forma-components` 2.0 组件库全面升级与新控件

### 派发给 Codex 的提示词

```text
基于 Milestone 1 已完成的 `forma-theme`、`forma-material`、`forma-gpui`，请先阅读 `docs/superpowers/specs/2026-12-05-forma-ui-2.0-glass-and-immersive-spec.md` 第 4 章，系统升级 `crates/forma-components`（并通过 `crates/forma-ui` 导出所有新公共类型）：

1. 升级已有基础组件（保持现有测试兼容，并为其补新行为单测）：
   - `floating_surface.rs`（新增 `GlassSheet`）：接入 `GlassTier` + 可选 `GlassBackdropFrame` + `1px` 高光描边 + 可打断弹簧缩放进出场。
   - `button.rs`：新增 `ButtonVariant::{Tinted, Elevated, Recessed}`、`.pill()`、`.trailing_icon()`，按压态加入微缩反馈。
   - `slider.rs`：重构为触觉风格（轨道 4px 常态、Hover/Drag 平滑变粗至 7px；纯白带微阴影圆钮；支持 `.leading_icon()` 与 `.trailing_value()`）。
   - `toggle.rs`：升级为内凹槽 + 纯白微阴影圆钮 + 切换强调色过渡 + 弹簧按压微拉伸。
   - `tabs.rs`：新增 `TabsVariant::Segmented`（外层 `well_bg` 胶囊槽，内部由弹簧位置+宽度双追踪的 `cap_bg` 纯白浮片承载当前项，支持前导圆点色/图标）。
   - `tooltip.rs`：新增 `Tooltip::keycap(key, title, subtitle)` 快捷提示胶囊样式。
2. 新增 5 个高复用复合组件，并在 `crates/forma-components/src/lib.rs` 导出：
   - `feature_tile.rs` (`FeatureTile`)：三宫格控制中心磁贴（图标 + 文案 + 右上跳转角标，激活态切换纯白浮片）。
   - `stepper_row.rs` (`StepperPreviewRow`)：左 `<` / 右 `>` 切换热区 + 38×28 预览框 + 两行标题/下拉触发 + 右侧快捷模式胶囊 + 可扩展 `sub_chips` 行。
   - `chip_group.rs` (`ChipGroup`)：高度 26px、圆角 8px 的紧凑参数微调胶囊组。
   - `floating_dock.rs` (`FloatingDock`)：自适应悬浮玻璃播控栏，支持左曲目/中播控+细线进度条/右工具区，以及 `idle_collapsed` 极简底部呼吸进度线模式。
   - `section_card.rs` (`SectionCard`)：统一内边距、分割线与标题排版的分组容器。
3. 校验与测试：
   - 运行 `cargo test -p forma-components -j 2` 确保全部既有测试与新增无障碍/交互测试 100% 通过。
   - （可选）若 `crates/forma-components/examples/` 或 Studio 示例存在，更新展示页并确保编译通过（`cargo check -p forma-components --examples`）。
```

### 验收标准
- `cargo test -p forma-components -j 2` 全部绿色通过；
- 所有新增控件具备 `Role` / `aria_*` 无障碍属性且通过键盘焦点测试。

---

## Milestone 3：`nebbia_glass.wgsl` 雾笺雨窗、全视口沉浸模式与控制中心

### 派发给 Codex 的提示词

```text
请结合 `docs/superpowers/specs/2026-12-05-forma-ui-2.0-glass-and-immersive-spec.md` 第 3.2 节与第 5.1 节，将 Milestone 1+2 落地到 `crates/forma-gpu` 与 `apps/forma-hifi`：

1. 在 `crates/forma-gpu` 实现雾笺（Nebbia）级雨窗玻璃着色器：
   - 新增 `src/nebbia_glass.wgsl`（Compute Shader）与 `GpuBackdrop::render_nebbia(...)`。
   - 支持两种窗外背景：CoverBokeh（封面流动散景）与 RainyNight（程序化雨夜青蓝底色+漂移暖黄/青蓝焦外光斑）。
   - 支持 6 个周期呼吸的雾气斑块 + 全屏细雾噪点 + GPU/CPU 协同的 ~64 颗静态凝露 + ~20 颗动态重力滑落雨滴（带路径擦清雾气与 6~10s「慢慢起雾」恢复，低音能量触发轻震颤，水滴按球面法线对下层景做折射采样与镜面高光）。
   - 补齐 `forma-gpu` 单元测试验证 `render_nebbia` 输出非空有效 RGBA8。
2. 在 `apps/forma-hifi` 实现**全视口沉浸模式**与**背景动态增强**：
   - 在 `lyric_backdrop.rs` 新增 `StageBackdropMode::NebbiaCover`（"雾笺·封面"）与 `StageBackdropMode::NebbiaNight`（"雾笺·雨夜"）。
   - 同时产出共享的 `BackdropFeed` 模糊帧（Dual-Kawase 1/4 纹理），供所有悬浮玻璃面板实时折射；每次替换缓存纹理时严格调用 `window.drop_image(old)`。
   - 增强 `Latent` 在沉浸态的动态张力：降低面纱遮罩（0.12~0.16），放大域扭曲与音频瞬态脉动，并为切歌增加 900ms OKLCH 配色平滑过渡（参考 `StageFlow` / `displayed_art_light`）。
   - 增加沉浸模式开关（快捷键 `F` 与播控栏按钮）：隐藏 Hub 卡片框与常规 chrome，L0 背景 100% 铺满视口。
3. 落地全新悬浮玻璃播控栏 (`FloatingDock`) 与 Folia 风格右侧控制中心 (`ControlCenterSheet`)：
   - 使用 Milestone 2 的 `FloatingDock` 替换原有简陋播控条；沉浸态下鼠标离开底部 3.5 秒自动平滑退隐为底部 2.5px 进度细线。
   - 实现右侧 `360px` 宽 `GlassSheet` 控制中心（按 `G` 或按钮滑出）：包含歌曲头、音量 `TactileSlider`、三列 `FeatureTile`、三行 `StepperPreviewRow`（场景/歌词样式/背景类型及对应 `ChipGroup` 调节）、`播放页透明背景` `PillSwitch`、主题 `SegmentedControl` 以及底部 `封面 | 歌词 | 控制 | 播放列表 | 音质` 五段视图切换。
4. 验证：
   - `cargo test -p forma-gpu`
   - `cargo test -p forma-hifi -j 2`
   确保全部测试通过且无内存泄漏或 panic。
```

### 验收标准
- `forma-gpu` 与 `forma-hifi` 全量单元测试通过；
- 沉浸模式下雾笺雨滴清晰折射背景，且右侧控制中心与悬浮播控 Bar 能实时透出背后动态模糊光斑与雨滴。

---

## Milestone 4：全应用 UI 统一迁移、性能体检与 Release 打包

### 派发给 Codex 的提示词

```text
请完成 `apps/forma-hifi` 剩余界面的组件库统一迁移并执行 Release 验收打包：

1. 将非沉浸态主界面的顶部/底部播控条、曲库/专辑/歌手卡片操作按钮、搜索浮层（Search Overlay）、输出设置弹窗全面迁移到 `forma-components` 2.0（`GlassSheet`、`FloatingDock`、`SegmentedControl`、`TactileSlider`、`ButtonVariant::Tinted/Elevated/Recessed`）。
2. 检查性能与显存生命周期：
   - 确保静态背景（`FlutedGlass` / `MonetPoster` / `Gradient`）及 Dual-Kawase 模糊金字塔在无画面变化时零 GPU 重绘（`stamp` 缓存命中）；
   - 确保所有临时/动态切换的 `RenderImage` 在替换及页面关闭时全部调用 `window.drop_image`。
3. 依次运行全量验证（切勿合并命令）：
   - `cargo test -p forma-theme`
   - `cargo test -p forma-material`
   - `cargo test -p forma-gpu`
   - `cargo test -p forma-gpui -j 2`
   - `cargo test -p forma-components -j 2`
   - `cargo test -p forma-hifi -j 2`
4. 构建并打包 Release：
   - 运行 `cargo build --release -p forma-hifi -j 2`。
   - 将 `target/release/forma-hifi.exe` 与更新日志打包到 `artifacts/forma-hifi-v0.2.0-windows-x64/` 并压缩为 `.zip`（通过 `System.IO.Compression.ZipFile` 校验压缩包条目）。
```
