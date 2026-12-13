# Forma HiFi 的罗马、专辑取色与 MAD

在 Windows 歌词页打开右上角的主题选择器，或按 `Ctrl+K` 输入「罗马」「专辑取色」或「MAD」。开启「逐字」可以看到字落下的节奏，点击已经显示的词组可以回听。用「减少动效」固定镜头、整句阅读。

![同一首《破格》随两种封面换色](assets/forma/mad-native.jpg)

## 三段演出

| 主题 | 试听曲 | 关键镜头 |
| --- | --- | --- |
| 罗马 | 《光认得你》16 秒 | 红绸带过石阶。约第 8 秒，地上圆形光斑与穹顶天窗对齐，斜射光落在雕像肩上。 |
| 专辑取色 | 《漏掉的一拍》12 秒 | 黑胶滑出封套，放大到沟槽，纸页沿对角线撕开。第 3.75 到 4 秒停住画面与声音，撕口化成燕翼，群燕飞回封套。 |
| MAD · 破格 | 《破格》12 秒 | 字的中心切片错开再合拢。第 4.5 秒留下一根细线，第 6 秒冲入一组圆环，第 7.5 秒折面向左爆开。 |

专辑取色与 MAD 都从播放器读到的封面提取六个色样。选择覆盖面积大的彩色部分作主色，再寻找与主色有差异的第二色。黑白封面保持灰阶。没有封面时，MAD 使用荧光黄绿和朱红，专辑取色使用群青和朱红。两种主题都用着色器绘制，封面只提供颜色。罗马使用现有的六格石材与天空画稿，另行绘制飘带、阴影、光束和浮尘。

表中的时间属于这三段试听。长曲会根据歌词密度、句首时间、副歌标记和曲目标识调整镜头。字的时间来自播放器解析的歌词，只有行级时间戳时会按词长和标点估算。背景也支持无歌词的器乐。Windows 版本在原生 D3D11 渲染器内合成。其他平台及显卡初始化失败时使用简化背景。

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
