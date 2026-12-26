# Forma 陶瓷控件

正常构建直接使用仓库内的两张光照数据图。Windows 由 `forma-gpu` 预编译的 D3D11 着色器绘制，设备不可用时保留同样的键位、状态和交互，改由便携绘制路径提供简化的明暗。运行播放器不需要 Blender 或 Python。

## 运行预览

在仓库根目录用 PowerShell 执行以下命令。发布布局把六张原有画面素材放在可执行文件同目录的 `monet` 下。

```powershell
cargo build --locked --release -p forma-hifi --features stream-monet
& .\target\release\forma-hifi.exe --preview-materials
& .\target\release\forma-hifi.exe --preview-controls
```

第一个入口打开外观材质，第二个入口打开声音调校。两者使用临时配置和空曲库，不注册系统级媒体控制或托盘。正常关闭后删除本次预览的配置。用户在文件选择器中主动导出的文件仍保留。

## 光照与交互

- `bake.py` 建模并渲染键帽、槽壁、面板和两侧相邻键。分别使用暖白和石墨的釉料、曝光与色调映射。每套光照有 4 类键面各 7 档键程、开关的 33 个位置及两档按压深度、7 × 7 个有方向的接缝组合。
- `crates/forma-gpui/src/surface_material/porcelain.png` 与 `graphite.png` 是 1024 × 1976 的 RGBA8 数据图。红通道为相对同光源空面板的有符号亮度差，采用平方根编码。绿、蓝为屏幕朝向下的法线分量，透明通道保存覆盖率。按线性 UNORM 数据读取，禁止预乘、色彩转换和丢弃全透明像素的 RGB。
- `crates/forma-material/src/porcelain.rs` 描述形状、上下行程和外扩范围。GPUI 先收集整排键的实际位置和深度，再在绘制阶段查询相邻键。放大长标签只拉伸近似平坦的键面，保留边缘圆角和槽宽。
- `crates/forma-gpu/src/porcelain.hlsl` 插值受光和接触阴影，叠加随指针变化的柔和镜面反射。首次使用时向当前窗口的材质通道上传数据，后续帧只改变参数。启动时准备当前主题，打开外观页时准备另一主题。上传后释放已取走的像素缓冲。
- `crates/forma-components/src/feedback.rs` 处理悬停、按下、取消和回弹。键帽与印字同步运动，原有焦点和命中区域保持不变。减少动效时直接呈现目标状态。

## 透明面板与选中态

日常播放器不传参数。Windows 下 `forma-hifi.exe --preview-materials` 会打开虹彩设置卡，`--preview-controls` 会打开声音调校。两个入口各自使用临时配置和空曲库，关闭后退出，不更改日常播放器的分区选择。

- `SurfaceMaterial::CHOICES` 是播放器与组件库实验室共用的五种可选材质。`ALL` 还包含旧渲染器。读取旧配置时，播放器会把长虹棱纹映射到虹彩镀膜。
- 分组、仪表和外壳的接入例子见[组件库说明](../../docs/library-usage.md)。文字区的高光受 `with_readability` 控制。凹面使用 `SurfaceInset` 在父材质上绘制内壁遮光和反射，不采样第二张背景。
- `Porcelain::LATCH` 在键面越过槽口后保持九成行程。鼠标按下走完全程，松手后保留选择，拖出取消。自绘选择项通过 `key_feedback` 接入。样片与名称共享整格命中，`sample_feedback` 只改变样片边缘。

## 重建材质

使用 Python 3.13、Blender 的 bpy 5.2、NumPy、Pillow 和 OpenEXR。下面的命令会覆盖这两张数据图，适合修改模型或灯光后重建。默认使用 OptiX，无兼容 GPU 时在每次调用中加 `--cpu`。在一次完整重建之前，可先用 `--proof` 验证关键姿态，校样应使用独立输出目录。

```powershell
foreach ($theme in 'porcelain','graphite') {
    $options = @('--dest', "artifacts/forma-ui-polish/ceramic/$theme", '--spp', '144')
    if ($theme -eq 'graphite') { $options += '--dark' }
    foreach ($part in 'bank','joint','return','button','fader','switch','pack') {
        python -u tools/forma-ceramic/bake.py --part $part @options
        if ($LASTEXITCODE) { throw "Failed $theme $part" }
    }
}
```

## 验证

完整回归后，以下原生测试各自运行在独立的 Windows 进程中。截图测试覆盖设置、菜单和控制中心。材质测试输出 139 张 D3D11 回读帧。动效测试需要 PATH 中有 FFmpeg，按实际时钟分派鼠标事件，断言交互结果，并在日志中单独记录抓到的帧数及含回读耗时。视频时间轴为 60 fps，未抓到的时间槽延用上一帧。

```powershell
cargo test --workspace --release --locked --features forma-hifi/stream-monet -- --test-threads=1
$env:FORMA_UI_FRAMES = (New-Item -ItemType Directory -Force -Path 'artifacts/forma-ui-polish/check').FullName
$env:FORMA_UI_EXTENDED = '1'
foreach ($case in 'render_menu_controls','compare_ceramic_controls','render_ceramic_motion') {
    cargo test -p forma-hifi --bin forma-hifi --release --locked --features stream-monet -- $case --ignored --nocapture --test-threads=1
    if ($LASTEXITCODE) { throw $case }
}
```

设置 `FORMA_UI_DARK=1` 可从石墨主题开始，`FORMA_UI_TOUR=1` 会操作导航与控制中心。仅在检查简化材质时设置 `FORMA_CPU_MATERIAL=1`，恢复 GPU 路径要移除这个环境变量。

### 验证选中后仍有下沉

以下脚本在默认暖白主题重放点击名称、松手、移出、换材质、拖出取消、切换分区与返回。分析脚本需要 Python、Pillow 和 NumPy。它从原生窗口记录的焦点范围定位样片，比较上沿和中央的亮度。`--matrix` 还会检验「设置卡」与「前往菜单」选中后下沉、切走后回弹的明暗关系。

```powershell
$session = (New-Item -ItemType Directory -Force -Path 'artifacts/forma-ui-polish/check/choices').FullName
$env:FORMA_UI_FRAMES = Join-Path $session 'stills'
$env:FORMA_UI_CHOICE_STILLS = '1'
cargo test -p forma-hifi --bin forma-hifi --release --locked --features stream-monet -- render_iridescent_choices --ignored --nocapture --test-threads=1 2>&1 | Out-File -FilePath "$session/stills.log" -Encoding utf8
if ($LASTEXITCODE) { throw 'render_iridescent_choices' }
python tools/forma-ceramic/check_readback.py --matrix $session
if ($LASTEXITCODE) { throw 'check_readback' }
Remove-Item Env:FORMA_UI_CHOICE_STILLS
```

运行原生按压截图时每次只启动一个用例。并发创建另一个 Windows 窗口可能使前一个窗口失去焦点，取消正在按住的滑钮或样片。若录到按压已取消的状态，保留原图并单独重放，检查窗口激活状态与图标颜色。不要删掉按压断言。

不同主题应使用独立输出目录。`FORMA_UI_CHOICE_BACKDROP=checker` 检查高频黑白壁纸，`desktop` 检查透明窗口的无采样路径和标题栏对比度。两者都不会读取应用外的像素。移除 `FORMA_UI_CHOICE_STILLS` 后会录制 MP4。用同样的 `FORMA_UI_FRAMES` 运行 `cargo test -p forma-showcase --release --locked render_material_lab -- --ignored --nocapture --test-threads=1` 可核对组件库按压、主题、推子和轮播。

### 检查玻璃边缘与透光

`surface.hlsl` 在同一曲面上计算折射、薄膜干涉、掠射高光与远侧回光。光源固定在左上，指针移动改变反射角。样片离开安装面时才有外投影，键程超过 80% 时仅保留槽壁遮光和回光。减少动效时关闭跟随，并立即更新最终状态。

在新的 PowerShell 会话中执行下列命令。该用例通过程序绘制两组背景，调换入射背景后检查设置卡的响应，覆盖两种主题、五种材质、前往菜单、控制中心、工作区和搜索结果。

```powershell
$env:FORMA_UI_FRAMES = (New-Item -ItemType Directory -Force -Path 'artifacts/forma-ui-polish/check/glass').FullName
$env:FORMA_UI_GLASS_ALL = '1'
cargo test -p forma-hifi --bin forma-hifi --release --locked --features stream-monet -- render_glass_workspaces --ignored --nocapture --test-threads=1
if ($LASTEXITCODE) { throw 'render_glass_workspaces' }
```

### 原生控件库回放

Windows 测试在隐藏的 GPUI 窗口内分发事件，只保存该窗口的渲染纹理。同一进程检验两种主题、紧凑布局、导航、媒体推子、旋钮、焦点返回和命令搜索。在单独的 PowerShell 会话里运行。设置 `FORMA_UI_BENCH_FILM=1` 会让 FFmpeg 保存每秒 60 帧的无声录像。

```powershell
$env:FORMA_UI_FRAMES = (New-Item -ItemType Directory -Force -Path 'artifacts/forma-ui-polish/check/bench').FullName
$env:FORMA_UI_BENCH_FILM = '1'
cargo test --release --locked -p forma-showcase -- render_control_bench --ignored --nocapture --test-threads=1
if ($LASTEXITCODE) { throw 'render_control_bench' }
$env:FORMA_UI_FRAMES = (New-Item -ItemType Directory -Force -Path 'artifacts/forma-ui-polish/check/catalogue').FullName
cargo test --release --locked -p forma-showcase -- render_catalogue_tour --ignored --nocapture --test-threads=1
if ($LASTEXITCODE) { throw 'render_catalogue_tour' }
```

### 侧边瓷钮和底部播放栏

播放器用 `--preview-relief` 启动临时体验窗口。下例检查按住、松开、拖出、反向、键盘取消和选中保持。该用例会生成三个临时静音样本。用不同目录分别运行暖白、石墨、减少动效和材质回退。

```powershell
$root = 'artifacts/forma-ui-polish/check/light'
$env:FORMA_UI_RELIEF_STILLS = '1'
foreach ($view in 'intro', 'rail') {
    $env:FORMA_UI_SELECTOR = if ($view -eq 'rail') { '1' } else { $null }
    $env:FORMA_UI_FRAMES = (New-Item -ItemType Directory -Force -Path "$root/$view").FullName
    cargo test -p forma-hifi --bin forma-hifi --release --locked --features stream-monet -- render_frameless_motion --ignored --nocapture --test-threads=1
    if ($LASTEXITCODE) { throw $view }
}
python -B tools/forma-ceramic/check_relief.py $root
```

石墨、减少动效和材质回退分别设置 `FORMA_UI_DARK=1`、`FORMA_UI_RELIEF_REDUCED=1`、`FORMA_CPU_MATERIAL=1`。每轮切换场景前清理上一轮的环境变量。省略 `FORMA_UI_RELIEF_STILLS` 可录制完整过程。


### 播放进度与音量实测

在独立 PowerShell 会话执行。脚本新建临时目录，在隐藏窗口中加载一段 48 秒的本地静音 PCM。通过原生输入路径检查音量拖动、静音还原、悬停、上拖微调、确认、两端限位与控制中心联动。它不会打开真实的音频输出设备。每次运行只保存本窗口的画面。

```powershell
$env:FORMA_UI_FRAMES = (New-Item -ItemType Directory -Force -Path 'artifacts/forma-ui-polish/check/faders-light').FullName
$env:FORMA_UI_FADERS = '1'
$env:FORMA_UI_RELIEF_STILLS = '1'
cargo test -p forma-hifi --bin forma-hifi --release --locked --features stream-monet -- render_frameless_motion --ignored --nocapture --test-threads=1
if ($LASTEXITCODE) { throw 'render_frameless_motion' }
python -B tools/forma-ceramic/check_faders.py $env:FORMA_UI_FRAMES
if ($LASTEXITCODE) { throw 'check_faders' }
```

每组 25 张截图。检查脚本按 1240 × 820 的逻辑尺寸定位指针和两侧釉面，测量刻线位置、音量与进度的按压差异、未播放槽壁的可见度、预览刻线出现，以及松手后起点刻线消失。主测试还会直接读取播放器状态，验证微调回到轨道时没有跳回鼠标下方。选择不同输出目录后，分别用 `FORMA_UI_DARK=1`、`FORMA_CPU_MATERIAL=1`、`FORMA_UI_RELIEF_REDUCED=1` 覆盖石墨、软件材质和减少动效。清除 `FORMA_UI_RELIEF_STILLS` 后会生成 60 帧每秒的静音 MP4。运行其他回放之前清除 `FORMA_UI_FADERS`。


### Windows 辅助功能

在 Windows 的 PowerShell 7 运行以下命令。测试会分别打开隐藏的按键体验和声音调校窗口，按新进程的编号与窗口标题定位。只操作预览进程中的临时数据，结束后关闭这两个窗口。

```powershell
cargo build --release --locked -p forma-hifi --features stream-monet
if ($LASTEXITCODE) { throw 'build' }
./tools/forma-ceramic/check_automation.ps1
```

脚本通过 Windows UI Automation 的 `RangeValuePattern` 检查音量、播放位置、十个均衡器频段和前置增益的焦点、范围及步进，并逐一写入、回读。每次同时检查同窗中其他可调滑块的数值保持不变。可以传入 `-Player` 指定解压后的播放器路径。

### 场景 SVG

运行 `python -B tools/forma-ceramic/check_scene_marks.py` 可检查场景小图、常规图及元素选择器的源轮廓。需要 fontTools。脚本按路径的贝塞尔曲线极值、圆或旋转椭圆的外接范围和描边半径核对 viewBox。它会对未知形状或变换报错。控件库「矢量图标」页的耳机示例另由 GPUI 实测。在暖白、石墨下检查按下时的图标反光、拖出时的复位及文字基线。
