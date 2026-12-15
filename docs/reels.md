# Forma HiFi 的罗马、专辑取色、MAD 与海风电车

在 Windows 歌词页打开右上角的主题选择器，或按 `Ctrl+K` 输入「罗马」「专辑取色」「MAD」或「海风电车」。开启「逐字」可以看到字落下的节奏，点击已经显示的词组可以回听。用「减少动效」固定镜头、整句阅读。

![同一首《破格》随两种封面换色](assets/forma/mad-native.jpg)

## 三段演出

| 主题 | 试听曲 | 关键镜头 |
| --- | --- | --- |
| 罗马 | 《光认得你》16 秒 | 红绸带过石阶。约第 8 秒，地上圆形光斑与穹顶天窗对齐，斜射光落在雕像肩上。 |
| 专辑取色 | 《漏掉的一拍》12 秒 | 黑胶滑出封套，放大到沟槽，纸页沿对角线撕开。第 3.75 到 4 秒停住画面与声音，撕口化成燕翼，群燕飞回封套。 |
| MAD · 破格 | 《破格》12 秒 | 字的中心切片错开再合拢。第 4.5 秒留下一根细线，第 6 秒冲入一组圆环，第 7.5 秒折面向左爆开。 |

专辑取色与 MAD 都从播放器读到的封面提取六个色样。选择覆盖面积大的彩色部分作主色，再寻找与主色有差异的第二色。黑白封面保持灰阶。没有封面时，MAD 使用荧光黄绿和朱红，专辑取色使用群青和朱红。两种主题都用着色器绘制，封面只提供颜色。罗马使用现有的六格石材与天空画稿，另行绘制飘带、阴影、光束和浮尘。

表中的时间属于这三段试听。长曲会根据歌词密度、句首时间、副歌标记和曲目标识调整镜头。字的时间来自播放器解析的歌词，只有行级时间戳时会按词长和标点估算。背景也支持无歌词的器乐。Windows 版本在原生 D3D11 渲染器内合成。其他平台及显卡初始化失败时使用简化背景。

## 海风电车

在歌词主题中直接选择「海风电车」。选择「随主题」会使用内嵌的[霞鹜漫黑](https://github.com/lxgw/LxgwMarkerGothic/releases/tag/v1.013)，可单独更改字体。车窗、海岸、道口、列车和花瓣由 D3D11 实时绘制，无人物和背景贴图。与 MAD 共用按歌曲时间查询的节奏和分段数据，各自独立保存字体。MAD 的四个本曲元素只作用于 MAD。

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
