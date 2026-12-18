# Forma HiFi 的歌词演出

在 Windows 歌词页打开右上角的主题选择器，或按 `Ctrl+K` 输入「罗马」「专辑取色」「MAD」「海风电车」「构筑手稿」或「星轨纸页」。开启「逐字」可以看到字落下的节奏，点击已经显示的词组可以回听。用「减少动效」固定镜头、整句阅读。

![同一首《破格》随两种封面换色](assets/forma/mad-native.jpg)

## 构筑手稿

在 Windows 歌词页按 `Ctrl+K` 搜索「构筑手稿」或「线稿」。旧名称「旅行手账」仍可搜索，之前为单曲保存的场景和字体设置会继续生效。

在 v0.6.6 Windows 标准包的「试听曲库」里打开 `Preview-Journal-Express.cmd`，从《零点环线》第 5 秒看到第 24 秒，可以观察倒数、换句和列车过桥时的运镜。用 `Preview-Journal-Satellite.cmd` 试听《月球背面》的延音，用 `Preview-Journal-Drift.cmd` 看没有歌词时建筑如何随节奏展开。这些入口使用临时配置。

### v0.6.6 的镜头与线条

- **选景与衔接**　车站、桥、星月和海岸等歌词意象参与选景。遇到「三二一」这样的短倒数时，镜头推近站钟。连续的桥上镜头可以跟随列车跨过换句点，两句歌词仍按各自的时间出现。
- **建筑与遮挡**　有逐字时间时，音节推动结构落笔。只有行时间时，结构按乐句时长展开。桥梁逐跨延伸，穹顶沿圆周合拢。运镜时重新计算投影和前后遮挡，列车经过时会挡住身后的线段。
- **歌词与标注**　尺寸线只量出部分镜头中重点词的宽度。引线从词边连向结构节点，靠近其他词时淡出。底色、线条和重音从专辑封面取色，缺少封面时使用主题默认色。
- **阅读与回听**　点击已显示的词组可以回听，关闭「逐字」可直接阅读整句。「减少动效」和静态模式会固定镜头。

### 歌词字体与多语种回退

构筑手稿选择「随主题」时，中文、日文、拉丁字母和西里尔字母优先使用霞鹜文楷轻便版（LXGW WenKai Lite），含韩文的行优先使用 Gowun Dodum。手动选择的字体优先。东亚文字会先检查候选字体能否覆盖整行文字，缺字时尝试其他内置字体和系统字体。最终字形取决于本机字库。

播放器把 `apps/forma-hifi/resources/fonts` 中的八款字体嵌入程序，在应用内注册，无需安装到系统。Windows 版通过 `ttf-parser` 0.25.1 读取与排版结果匹配的内置字形轮廓。大字沿笔画内外缘描线，车站和桥上镜头里较大的重音字会在笔画内出现方向不同的斜排线。字号缩小时逐渐转为实心字。系统字体或连字无法匹配内置轮廓时，保留系统排版的连写关系，在原字形边缘描线。

### 复现手稿演出

在仓库根目录使用 PowerShell 7。需要 Windows、Rust、Windows SDK 和 FFmpeg（含 `ffprobe`）。脚本默认从 `artifacts/forma-hifi-v0.6.1-windows-x64/试听曲库` 读取样曲，从 `target/v066-final.log` 定位测试程序。已有对应构建日志时可用 `-TestLog` 指定路径，跳过前两行。

```powershell
New-Item -ItemType Directory -Path target -Force | Out-Null
cargo test -p forma-hifi --bin forma-hifi --release --locked *> target/v066-final.log
pwsh -NoProfile -File tools/cinema65/verify-songs.ps1 -Journal
pwsh -NoProfile -File tools/cinema65/verify-songs.ps1 -Journal -Transitions
pwsh -NoProfile -File tools/cinema65/verify-songs.ps1 -Journal -Languages
pwsh -NoProfile -File tools/cinema65/verify-songs.ps1 -Journal -Movie
```

`-Journal` 导出静帧并检查回跳。`-Transitions` 单独检查《零点环线》的换句和非顺序跳转，`-Languages` 使用七组内置歌词检查字体。也可分别加 `-Compact`、`-Reduced`、`-NoMap` 检查小窗口、减少动效和没有节拍分析的情况。在 `-Journal` 或 `-Orbit` 后加 `-Covers -CoverA ./blue.png -CoverB ./red.jpg`，可用自己的两张封面对照同一段歌词的取色。

`-Journal -Movie` 将三段样片导出到 `artifacts/forma-journal-v066/`。若保留了旧版参考片 `artifacts/forma-journal/Express.mp4`，可运行 `pwsh -NoProfile -File tools/cinema65/verify-songs.ps1 -Journal -Movie -Study66`，只导出第 5 至 24 秒的新版片段 `Study-Express.mp4` 和同步对照片 `Compare-Express.mp4`。对照片上半部为 v0.6.5，下半部为 v0.6.6。

## 星轨纸页

Windows 默认构建中，在歌词页按 `Ctrl+K` 搜索「星轨纸页」即可切换。可在当前曲目保存场景，在「变奏」中改变镜头行进方向。轻柔模式减小运动幅度，静态模式固定镜头。

主歌按停顿逐层排字，密集的句子沿横向纸条展开，短句和延音可以竖排。星空、星轨、纸面和歌词从专辑封面取色，主歌用深底，副歌换成浅色纸面。缺少封面时回到深蓝和琥珀色。没有段落标记时，播放器通过相隔较远的重复歌词推测副歌。纯音乐和较长的间奏会展开星盘。

在 v0.6.6 Windows 标准包的「试听曲库」里打开 `Preview-Orbit-Express.cmd`，可用同一首《零点环线》与构筑手稿对照。旧版星轨纸页独立试听包提供 `Preview-Express.cmd`、`Preview-Satellite.cmd`、`Preview-Drift.cmd` 和 `Preview-Local.cmd`。

## v0.6.5 整曲自动分镜

Windows 默认构建已启用海风电车和罗马的自动分镜。使用自己的歌时，在歌词页直接切换主题即可。想对比两种编排，在本地包中先后打开 `Preview-Coast-Express.cmd` 和 `Preview-Roma-Express.cmd`。再打开 `Preview-Roma-Satellite.cmd`，观察同一主题如何为慢歌留出停顿。三项试听都使用临时资料目录。

- **镜头**　`reels/cutlist.rs` 根据曲长、歌词段落、反复句、意象词和可用的音频分析选择镜头。常规切点优先贴近乐句和段落边界，保留转场所需的前后时间。没有分析结果时根据歌词和播放时长安排，纯音乐根据乐句或时长推进。
- **排版**　`reels/staging/automatic.rs` 从每个镜头的留白区选取落点。问答和对唱可以换边，密集短句尽量保持视线稳定，短句可以竖排，单字可以独立成景。长句按实际字宽、词界、标点和停顿分成两到三行，保留逐字时间。
- **层次**　窗框、柱廊和红绸会遮住经过的字。光影交界处允许同一个字局部变色。单字区域用 16×16 采样近似前景轮廓，回听取连续可见区域，极小碎片不响应。
- **字体**　海风电车的中文默认使用霞鹜文楷，罗马使用马善政。含假名的日文分别使用文楷和 Yuji Syuku，韩文使用 Gowun Dodum 和 Nanum Brush Script，拉丁字母使用 Caveat Brush 和 Marck Script，西里尔字母优先用 Marck Script。按整行文字选字，覆盖不足时尝试其他字体，实际效果受系统字库影响。
- **偏好**　可为每个主题另选字体，或在歌词工作室逐句指定构图。减少动效时固定首景并停用入场位移。

### 复现自动分镜

以下命令从仓库根目录运行，使用 Windows、Rust、Windows SDK、PowerShell 7、FFmpeg 和本地试听曲库。使用 `-Audio` 可以指定自备音频及同名逐字 TTML。加 `-NoMap` 可检查没有节拍分析的路径。

```powershell
New-Item -ItemType Directory -Path target -Force | Out-Null
cargo test -p forma-hifi --bin forma-hifi --release --locked *> target/v066-final.log
pwsh -NoProfile -File tools/cinema65/verify-songs.ps1
pwsh -NoProfile -File tools/cinema65/verify-songs.ps1 -Compact
pwsh -NoProfile -File tools/cinema65/verify-songs.ps1 -Reduced
pwsh -NoProfile -File tools/cinema65/verify-songs.ps1 -NoMap
pwsh -NoProfile -File tools/cinema65/verify-songs.ps1 -Languages
pwsh -NoProfile -File tools/cinema65/verify-songs.ps1 -Movie
```

视频导出到 `artifacts/forma-hifi-v0.6.6-films`。测试以音频摘要标识曲目，播放器以曲目路径和分轨偏移标识本地曲目，因此首次排版的方向可能有差异。

## 手工分镜参考片

原来的两支样片只在同时提供 `--cinema-preview` 和 `--preview-lyrics` 时采用固定分镜。解压旧版独立样片包后，运行 `Preview-Coast.cmd` 或 `Preview-Roma.cmd` 即可对照。

| 片名 | 配乐 | 画面与时间 |
| --- | --- | --- |
| 海风电车 | 天光，40 秒 | 河岸远景 → 8 秒车厢 → 16 秒隧道 → 24 秒纸船 → 28 秒海岸 → 35.9 秒海天远景 |
| 罗马 | 光认得你，30 秒 | 柱廊 → 6 秒近景红绸 → 12 秒石阶 → 18 秒光斑 → 22 秒穹顶 |

`studio/reels/cinema.rs` 按歌曲时间计算两个镜头各自的进度、转场比例和文字区域。后一个镜头从转场开始计时，交接时延续已有的位置。暂停和回拖直接重算同一时刻，减少动效时使用固定首镜。每支片使用三张原画。车窗、列车、隧道以及绸带、光影和穹顶透视由 D3D11 实时计算。Windows 默认构建嵌入六张原画。

第二轮样片通过 `studio/reels/staging.rs` 给 16 句编排了独立的落点、进场方向与词组交接。两首歌的文字、音乐与背景保持一致，方便对照。只有试听入口会读取这套编排。详见[歌词字体与镜头排版设计](superpowers/specs/2026-12-15-forma-cinema-typography.md)。

### 复现样片

需要 Windows、PowerShell 7、Rust、Windows SDK、FFmpeg，以及装有 NumPy、SciPy、SoundFile 的 Python。默认读取本地 v0.6.1 试听曲库中的 SeaWind.flac 和 Roma.flac，可用 `--library` 指向另一份相同曲库。在仓库根目录运行以下命令。

```powershell
python tools/cinema65/score.py
New-Item -ItemType Directory -Path target -Force | Out-Null
cargo test -p forma-hifi --bin forma-hifi --release --locked --features cinema-preview *> target/cinema-tests.log
pwsh -NoProfile -File tools/cinema65/render.ps1
pwsh -NoProfile -File tools/cinema65/render.ps1 -Run cinema-small -Compact
pwsh -NoProfile -File tools/cinema65/render.ps1 -Run cinema-still -Reduced
pwsh -NoProfile -File tools/cinema65/render.ps1 -Run cinema-movies -Movie
cargo build -p forma-hifi --bin forma-hifi --release --locked --features cinema-preview
& ./target/release/forma-hifi.exe --cinema-preview --preview-lyrics ./artifacts/forma-cinema-v0.6.5/试听曲库/Coast.flac --preview-style coast
```

导出工具使用播放器的隐藏窗口捕获歌词页，在 `target` 下保留中间帧。第二轮样片的 MP4 默认写入 `artifacts/forma-cinema-typography`，可通过 `-MovieDirectory` 单独指定。首轮试听包及其音频保留在 `artifacts/forma-cinema-v0.6.5`。将最后一条命令中的文件名和主题分别换为 `Roma.flac` 与 `roma` 可试听另一支。普通播放使用上面的自动分镜。

## 早期三段演出与兼容构建

| 主题 | 试听曲 | 关键镜头 |
| --- | --- | --- |
| 罗马 | 《光认得你》16 秒 | 红绸带过石阶。约第 8 秒，地上圆形光斑与穹顶天窗对齐，斜射光落在雕像肩上。 |
| 专辑取色 | 《漏掉的一拍》12 秒 | 黑胶滑出封套，放大到沟槽，纸页沿对角线撕开。第 3.75 到 4 秒停住画面与声音，撕口化成燕翼，群燕飞回封套。 |
| MAD · 破格 | 《破格》12 秒 | 字的中心切片错开再合拢。第 4.5 秒留下一根细线，第 6 秒冲入一组圆环，第 7.5 秒折面向左爆开。 |

专辑取色与 MAD 都从播放器读到的封面提取六个色样。选择覆盖面积大的彩色部分作主色，再寻找与主色有差异的第二色。黑白封面保持灰阶。没有封面时，MAD 使用荧光黄绿和朱红，专辑取色使用群青和朱红。两种主题都用着色器绘制，封面只提供颜色。关闭默认功能时的罗马由着色器绘制石材、天空、飘带、阴影、光束和浮尘。

表中的时间属于这三段试听。长曲会根据歌词密度、句首时间、副歌标记和曲目标识调整镜头。字的时间来自播放器解析的歌词，只有行级时间戳时会按词长和标点估算。背景也支持无歌词的器乐。Windows 版本在原生 D3D11 渲染器内合成。其他平台及显卡初始化失败时使用简化背景。

## 海风电车的兼容构建

编译时使用 `--no-default-features` 可保留原来的程序化场景。海风电车与 MAD 共用按歌曲时间查询的节奏和分段数据，各自独立保存字体。MAD 的四个本曲元素只作用于 MAD。

《天光》的整曲试听中，00:48 的第一遍副歌停在道口，01:44 列车从右侧带入歌词，02:32 退到日落时的海湾。车身、逐字歌词及点击位置共用车厢中心坐标。换句时下一节车厢接入，减少动效时使用静止构图。用下方的 FirstLight 样曲把试听参数改成 --preview-style coast 即可体验。

## 整曲 MAD 开发预览 · 破格 / 天光

保留原来 12 秒的《破格》剪辑。超过 16 秒的歌词按整曲编排，背景和排版共用一条按播放时间查询的镜头表。明确的 TTML 段落与副歌标记优先。无标记时，查找跨段重复的相邻句组，忽略大小写和标点，跳过单字和相同的连续两句。三个副歌各自保留一种主构图，拖动进度不会累计播放历史。选择「随主题」时首尾副歌用宋体，中段切回黑体，手动选择字体优先。

测试曲长 192 秒，原创器乐配同步文字，无人声。选用日轮时，00:48 从地平线开场，01:44 斜切放大，02:00 退到一条线上的刻度盘，02:32 日轮升起。只有一段副歌时只用斜切，两段时用首尾两种构图。曲式主要由歌词段落和重复句组决定。音频分析调整镜头停留时长、切点和背景，保留歌词原本的逐字时间。

### 为每首歌选一组元素

在右上角的歌词样式里选 MAD，打开「本曲元素」。同一套文字与封面颜色可以搭配下列四种演出。点击图标可切换，选「自动」会清除这首歌的手动选择。日常播放器按文件、CUE 子轨或在线曲目标识保存。命令行试听使用临时配置，关闭后不会保留选择。

| 元素 | 自动选择的线索 | 画面 |
| --- | --- | --- |
| 日轮 | 节拍较稳定，速度和起音密度适中 | 地平线、刻度盘、套印日出 |
| 星轨 | 稳定的较慢脉冲 | 五道轨迹与行星前后交错，亮点沿弧线穿行 |
| 断层 | 快速脉冲或密集的强起音 | 印刷条带沿切面错开，尾段重新对齐 |
| 潮汐 | 重复脉冲弱，或明显起音很少 | 三层等高线随长音起伏，疏密随能量变化 |

本地曲目超过 16 秒且不超过 20 分钟，开启 MAD 或海风电车动效后在后台按 10 毫秒分析分频能量、起音、局部节拍和持续安静段。无歌词时用这些数据划分乐句。分析只按时更新一次，切歌可取消。超过 1.5 秒才完成的结果留到下次读取。缓存位于 `%LOCALAPPDATA%\forma-hifi\rhythm-v1`，最多保留 128 条，不保留原始音频。在 MAD 中，在线、过长、过短或无法分析的曲目默认日轮，仍可手动选择。自动选择使用节奏规则，不推断流派或识别人声。

```powershell
cargo build --release --locked -p forma-hifi
$dir = 'target/first-light'
python scripts/reel-score.py $dir --full
ffmpeg -i "$dir/FirstLight.wav" -c:a flac "$dir/FirstLight.flac"
target/release/forma-hifi.exe --preview-lyrics "$dir/FirstLight.flac" --preview-style mad
```

使用 `--waltz` 生成相同歌词的三拍版 FirstLightWaltz，使用 `--elements` 生成 40 秒的 FaultLine 和无歌词的 Drift。可以按下方方法嵌入封面，封面只决定颜色。将验证步骤中的 `FORMA_REEL_SAMPLE` 指向 `FirstLight.flac` 并设置 `FORMA_REQUIRE_RHYTHM=1` 可验证播放器实际加载节奏数据。离线导出原生演出时，设置 `FORMA_PV_REEL` 指向 TTML，`FORMA_PV_AUDIO` 指向音频，`FORMA_PV_STYLE=mad`、`FORMA_PV_SECONDS=192`，配合 `FORMA_PV_FPS`、`FORMA_PV_MOVIE` 和 `FORMA_PV_FRAMES`。用 `FORMA_PV_ELEMENT` 强制选择 sun、orbit、rift 或 tide。视频不含音轨，可再与原始器乐合并。

## 在独立配置中试听

这里的音频是原创器乐。运行以下 PowerShell 命令需要 Python、NumPy、SciPy 和 FFmpeg。可以把两张自己的封面保存为 `warm.png` 和 `cool.png` 放进输出目录，或直接使用已有内嵌封面的本地歌曲。目录下同名 TTML 会随音频加载。

```powershell
cargo build --release --locked -p forma-hifi
$demo = 'target/reels-demo'
python scripts/reel-score.py $demo
Copy-Item apps/forma-hifi/resources/reels/*.ttml $demo
ffmpeg -i "$demo/Roma.wav" -c:a flac "$demo/Roma.flac"

function New-ColourDemo([string]$score, [string]$art, [string]$name) {
    ffmpeg -i "$demo/$score.wav" -i "$demo/$art.png" -map 0:a -map 1:v -c:a flac -c:v copy -disposition:v:0 attached_pic -metadata:s:v:0 'comment=Cover (front)' "$demo/$name.flac"
    Copy-Item "apps/forma-hifi/resources/reels/$score.ttml" "$demo/$name.ttml"
}
New-ColourDemo Sleeve cool Sleeve
New-ColourDemo Break warm Break
New-ColourDemo Break cool BreakBlue
```

任选一条命令启动。关闭试听窗口后可以换曲。命令行试听采用临时配置，直接启动程序则照常读取播放器的资料库和设置。

```powershell
target/release/forma-hifi.exe --preview-lyrics "$demo/Roma.flac" --preview-style roma
target/release/forma-hifi.exe --preview-lyrics "$demo/Sleeve.flac" --preview-style album-color
target/release/forma-hifi.exe --preview-lyrics "$demo/Break.flac" --preview-style mad
target/release/forma-hifi.exe --preview-lyrics "$demo/BreakBlue.flac" --preview-style mad
```

## 验证

```powershell
cargo test --release --locked -p forma-hifi -p forma-gpu -p forma-audio -p forma-library
$env:FORMA_REEL_SAMPLE = (Resolve-Path "$demo/Break.flac").Path
$env:FORMA_REEL_STYLE = 'mad'
$env:FORMA_UI_FRAMES = (Join-Path $PWD "$demo/player")
cargo test --release --locked -p forma-hifi --bin forma-hifi play_monet_sample -- --ignored --nocapture --test-threads=1
```

最后一项测试用静音输出设备加载实际 FLAC 和 TTML，在隐藏的 Windows 窗口中检查播放时钟，并打印播放器读取的调色板。其他两个主题也可以通过同一组环境变量验证。
