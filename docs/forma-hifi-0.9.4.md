# Forma HiFi 0.9.4 R2

Windows x64 本地发行版

## 界面语言 / Language

按 Ctrl+K，搜索 English 或「语言」，选择切换命令。也可在「设置 → 外观材质 → 界面语言」切换，或者点击控制中心右上角的 EN / 中。小尺寸窗口中的语言按钮位于「控制」页。选择会自动保存，曲名、歌词和自制主题名称保留原文。

Press Ctrl+K, search for English and choose “切换到 English”. You can also press G to open Control Center and click EN. In short windows, open the Controls tab. To switch back, click 中 or go to Settings → Appearance → Language. Your choice is saved automatically.

## Quick start

- Quit any previous copy of Forma, including the tray icon. Extract the entire ZIP and open forma-hifi.exe, or install the MSI and open Forma HiFi 0.9.4 R2 from Start.
- Add a music folder in Settings → Library. Press Ctrl+K to find a track. Press L for lyrics, F for immersive mode and G for Control Center.
- Open Lyrics and select the current scene to expand the scene picker. The timing controls move lyrics by 100 ms per click. The reset button returns to zero.
- Settings → Lyrics → Theme engine includes Ember Court and Tide Station. Choose Auto, Eco, Balanced or High for render quality. The 主题制作 folder has a JSON template and editor schema.
- Original lyrics, track metadata, file paths and custom names stay in their original language. Translation and romanization depend on the selected lyric file.

## 打开播放器

- 首次运行时，先在系统托盘退出旧版。免安装版请完整解压，双击 forma-hifi.exe，保留同目录下的 monet 文件夹。
- MSI 版会给当前用户安装程序。安装后从开始菜单打开 Forma HiFi 0.9.4 R2。
- 两种方式都沿用原有的曲库与设置。希望保留升级前状态时，可在退出后复制 %APPDATA%\forma-hifi 作为备份。
- 进入「设置」的「曲库账号」添加本地音乐文件夹，或在「音乐源」添加常用平台。窄窗口里「曲库账号」显示为「曲库」。

## 选择歌词场景

播放歌曲时，按 L 打开歌词，按 F 切换沉浸模式。想看混凝土墙上的字迹，在「样式」里选「DOOM · 留痕」。想看雨窗上的笔迹，选「雾笺雨窗」。

0.9.4 新增了「主题引擎」。打开「设置 → 演出歌词 → 主题引擎」即可选择「余烬天井」和「潮汐观测站」。镜头、光线和转场跟随歌曲进度。拖动进度条时，场景跳到对应位置。调整歌词偏移只改变文字的时间。

画质默认设为「自动」。如果电脑使用电池或画面不流畅，可以选「节能」。想兼顾细节和资源占用，选「均衡」。需要更清晰的墙面纹理和雨窗细节，选「高画质」。各档分别控制材质和雨滴模拟的精度，歌词与场景按窗口大小合成。

## 制作自己的主题

1. 打开播放器安装目录或免安装版目录中的「主题制作」。用文本编辑器打开 forma-scenes.md 查看参数。atrium.json 是「余烬天井」的主题文件，forma-scene.schema.json 是供编辑器使用的格式定义。
2. 在「主题引擎」中点「打开主题目录」。通常会打开 %APPDATA%\forma-hifi\themes。把 atrium.json 复制到这里，改一个文件名，同时修改文件里的 name，方便和内置主题区分。
3. 调整镜头、材质、光照或笔迹，以 UTF-8 编码保存 JSON。回到「主题引擎」，点「重新加载」，然后选中自己的主题。修改后再次保存和重新加载即可。

每个主题文件最大 256 KiB。遇到格式错误时，检查逗号、引号、各镜头的起始时间和数值范围。备份自制主题时复制个人主题目录，安装目录中的「主题制作」只保留随包资料。

## 显字方式

在「样式」面板，或「设置」的「演出歌词」中调整。雾笺和留痕各自保存选择。旧版关闭了逐字显示的用户从整句开始。

- 跟随主题。留痕把中文笔迹和英文单词刻进同一面墙。雾笺在雨窗上逐笔写出歌词。
- 逐笔。沿笔画轨迹写出汉字、假名和英文字母。有笔顺的字按轨迹书写。缺少笔顺时优先使用随包字体的原始轮廓。
- 逐字。按每个字的时间显现，组合重音与原字母一起出现。
- 逐词。优先读取歌词的分词时间，英文缩写和连字符词保持完整。只有行时间时按字宽和标点估算，未分词的中文逐字显示。
- 整句。开始演唱时直接显示整行。开启「减少动效」时，留痕固定场景并显示整句，雾笺使用静态歌词排版。

「译文」和「罗马音」可分别开关。歌词文件提供对应内容时才会显示。支持 TTML 和声和交叠声部，主唱结束后，另一声部可按自己的时间唱完。

原版留痕的站钟、鸟影、列车和日食跟随整首歌的播放进度。雾笺会给新句留出空间，旧笔迹在玻璃上重新结雾。

## 播放与下载

播放栏上排左侧是当前曲目。点击封面回到播放页，点击歌名或歌手查看歌词。上一首、播放或暂停、下一首始终居中。右侧的「迷你播放器」图标位于沉浸模式和控制中心之间。点击它即可切到小窗，独立试听也能用。

在线曲目加载或播放时，下载箭头紧挨在爱心右边。点击后查看提示，或进入「下载中心」检查队列、进度和失败原因。本地曲目只显示爱心。平台、账号、歌曲和音质档位都会影响能否下载完整音频。

底部细线用斜切留白标出进度。把鼠标移到线上可看到短弧，按住拖动可以定位，拖动中向上移能精调。首次加载时可点波形取消请求。播放中缓冲时可以暂停和拖动。

在设置的「外观」中找到「底部播放栏」，可选「固定两排」或「自动收线」。旧版的「智能显示」和「始终展开」会对应到固定两排。沉浸模式中静置约三秒，按键收起，只留下进度线。将指针移到底部即可唤回。

## 快捷操作

- Ctrl+K 打开搜索。输入 > 查看可用指令，或输入 >全部歌曲、>我的歌单、>离线音乐 直达页面。
- Alt+M 打开「前往」，选择要去的位置。也可以在听歌桌上滚动展开卡片，按 Esc 返回。
- G 打开或关闭控制中心，里面也有「迷你播放器」。F 切换沉浸模式，L 在封面和歌词之间切换。
- 在「全部歌曲」用 Ctrl+F 过滤歌名、艺术家或专辑。切换本地和在线筛选可分别查看不同版本。

## 0.9 系列的变化

- 按钮、标签、选择组、设置和播放栏共用悬停与按压反馈。快速点按仍有短反馈，拖离可以取消按压。开启「减少动效」后，选择和焦点会直接更新。
- 展开卡片时，周边卡片向后退。跨页切换和返回会从当前画面继续，连续操作时保留原来的空间方向。
- 深浅主题的玻璃边缘、折射和磨砂按区域绘制。搜索时压暗透过来的文字，阅读区保持清晰。播放栏延续贴边的双排样式。
- 专辑、歌手和歌曲列表突出正在播放的内容。宽窗分列显示歌手、专辑、音质或来源，窄窗把辅助信息排到第二行。搜索结果保留来源和同曲版本。
- 晚到的封面在原位置淡入。切换歌词行时考虑行高和间距，快速定位时直接对齐。动态背景随声音变化，暂停后渐渐停止。
- 全部歌曲按索引归组，保留 CUE 分轨、首选与拆分规则。曲库深滚动直接定位可见行。封面取色和动态背景减少了内存复制，播放器空闲时降低轮询频率。

## 遇到问题

- 下载未开始时，先看下载中心的任务状态，再核对音源、账号和存储目录。在包内的 music-sources.md 可以查看各平台说明。
- 声卡独占或外接设备不可用时，可在输出设置中选择共享输出，重新检查设备与信号链。
- 如果界面玻璃材质在当前驱动上显示异常，可在播放器目录打开 PowerShell，执行以下两行临时使用兼容材质。退出该终端后不影响其他启动方式。

    $env:FORMA_CPU_MATERIAL = '1'
    .\forma-hifi.exe

源码包名为 forma-hifi-v0.9.4-r2-source.zip。第三方声明和许可证随本版提供，见 NOTICE.md、LICENSE、LICENSE-APACHE 和 licenses 目录。
