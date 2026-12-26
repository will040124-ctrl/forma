# Forma Scene 0.5 · DOOM 留痕

解压后在 Windows x64 上双击 **FormaScene.exe**，默认打开 40 秒的「留痕」。窗口按主屏幕可用尺寸的约九成取 16∶9，渲染上限为 3840 × 2160，标题栏显示渲染尺寸。M 切换声音，空格暂停，左右拖动可回看任意一笔。需要支持 Direct3D 11 的显卡。无需联网、字体包或美术图片。

这是独立的主题预览器。随包的配乐是项目试听曲 FaultLine 的器乐音轨，配合项目中的逐字 TTML 时码。演出不含参考作品的音视频或人物。程序只在播放 DOOM 时尝试打开程序目录旁的 audio/FaultLine.wav。找不到文件或音频设备时仍可观看。按 Tab 体验其他场景。

## 留痕，一面墙

镜头固定在 07 号站的混凝土墙前。墙外发生的事，可以从落在歌词上的影子看见。

| 时间 | 墙上的变化 | 投影设置 |
| --- | --- | --- |
| 开头至约 9 秒 | 日光穿过站钟的镂空刻度，秒针在十二点停住 | clock |
| 约 9 到 14 秒 | 风吹开枝叶，五道鸟影先后穿过空隙 | flock |
| 约 14 到 20 秒 | 斜光越过刻痕，低处突然多出一道反方向的红光 | extinction |
| 约 20 到 27 秒 | 两层车窗和乘客的影子扫过立柱间的光带 | train |
| 约 25 到 30 秒 | 车尾离开，站内灯带熄灭。第二道白光横过站台，投下反向的树影 | extinction |
| 约 30 到 34 秒 | 树影和雨棚截断日食的亮边，天光几乎消失 | eclipse、extinction |
| 最后六秒 | 灯带保持熄灭，云层反射的暗红光带逐渐缩窄 | extinction |

在 [wall.json](themes/wall.json) 的 projections 里，五项分别接受 0 到 1 的强度。将 extinction 设为 0 可以回到上一版站钟、鸟影、列车和日食的光照。删掉整个 projections 对象可只保留基础夕照。保存后按 F5 可以在原进度对比。

- 在 15.6 秒和 34.8 秒分别暂停，观察「沿着裂缝」槽口的亮边换向。按 L 可以看见被笔画挡住的砂眼和接缝。
- 在 11 秒左右看上一句褪色后的残痕。用 Shift 加方向键逐帧检查收笔，按空格继续。
- [wall.json](themes/wall.json) 中的 area 决定落字位置和字距，stamps 决定笔画出现的时机。光照参数见下方表格。修改后按 F5 即可在原进度比较。

| 留痕可调字段 | 本场景中的作用 |
| --- | --- |
| seed、tint | 调整浇筑纹理和画面色调 |
| cloud、wind、wet | 调整直射光强度、树影的摇动速度和冷色反光强度 |
| keys[].sun | 墙面指向光源的二维分量，右和下为正 |
| keys[].lift | 光源朝观察者的分量，数值除以 100，下限为 0.08。越小越接近掠射 |
| keys[].exposure | 整体曝光乘数 |

固定墙面使用 relief，沿用主题格式 1 的必填字段。eye、lens、horizon、floor 和 blocks 不参与墙面构图，不能添加 sequence。光带的位置和演出节奏写在 wall.hlsl，投影形状与运动写在 projections.hlsli。只需调光与排字时，修改 JSON 即可。

## 旧版 07 号站，按 Tab 切换到十个机位

| 起点 | 空间与运动 |
| --- | --- |
| 0 秒 | 褪色的 07 号站墙，手写字在水泥表面显现 |
| 6.4 秒 | 穿过检修廊道，从旧架线上看见远城 |
| 9.6 秒 | 在错层悬挑住宅间抬头，狭长的天光穿过连桥 |
| 12.8 秒 | 视线升到圆形采光井，放射肋梁托起厚重的屋顶 |
| 16 秒 | 桥面断在落日前，残存的电缆悬在缺口 |
| 19.2 秒 | 相机贴近半淹柱厅的水面，转入冷色 |
| 22.4 秒 | 双环中继站，镜头横移经过屋顶设备和支座 |
| 25.6 秒 | 从高处俯瞰阶梯泄洪坝，沿水渠下降 |
| 32 秒 | 闸板即将落地。「沿着裂缝」改为竖排 |
| 35.2 秒 | 回到 07 号站，箭头上的残光收窄并熄灭 |

## 先做一个自己的主题

1. 在 themes 里复制 [starter.json](themes/starter.json)，将副本命名为 my-scene.json。用记事本或支持 JSON 的编辑器打开副本，保存为 UTF-8。使用 VS Code 时，保留主题旁的相对 schema 引用，编辑器就能显示范围和候选项。
2. 将副本拖进预览窗口。把第一条歌词换成自己的文字，修改 cloud、tint 或第二个镜头关键帧的 eye。按 F5，画面会停留在当前进度方便前后对比。按空格暂停后调整更直观。
3. 按 G 查看排字区域。左右拖动鼠标，检查最亮的光会不会穿过正文。按 L 隐藏文字检查纯背景。预览走到结尾后停住，按空格重播。
4. 分享时只需发出自己的 JSON 文件，对方拖到同版本预览器中即可。主题文件只包含数据，程序不会执行主题内的代码，也不接受外部文件路径作为素材。无需发送可执行文件或编译着色器。

| 操作 | 作用 |
| --- | --- |
| Tab | 依次切换留痕、末日余晖、潮汐观测站和入门样例 |
| 拖入 .json | 试播自己的主题 |
| 空格 / Home | 暂停、继续或重播 / 回到开头 |
| 在画面上左右拖动 | 按水平位置定位到全片任意时刻 |
| ← / → | 前后移动一秒 |
| 暂停时 Shift + ← / → | 前后移动一个 60 Hz 时间步 |
| M | DOOM 配乐静音或恢复 |
| G / L | 切换构图辅助框和底部时间线 / 切换示例歌词 |
| F5 或 R | 重读文件。格式检查失败时保留原来的场景 |
| Esc | 退出 |

## 推荐从哪个例子开始

- [海边的两道光](themes/starter.json) 只用四个长方体和一行字，适合改造。把第二个关键帧的 lift 改成 0.2，观察两道灯光如何停止上移。
- [末日余晖](themes/afterglow.json) 通过 lift 让闸板下沉，改变地面反射、受光面和可见天际线。sequence 编排机位，performance 选择字稿。修改其他曲目的通用示例请从 starter.json 开始。
- [潮汐观测站](themes/tide.json) 用同一个渲染器组合海面、山脊、玄武岩、冷色光和三个相机关键帧。对照第一个样例观察柱列的消失点。

## 字段速查

所有属性区分大小写，可用范围见 [theme.schema.json](theme.schema.json)。场景以米为参考单位。X 向右，Y 向上，Z 向前。相机朝正 Z 方向，地面为 Y 等于零。基础场景保持固定朝向。立体建筑镜头支持移动相机和指定注视点。最早的一个关键帧必须位于 0 秒，最后一帧的时间决定总时长。

| 字段 | 含义 |
| --- | --- |
| version、name | 当前格式版本为 1。name 是窗口标题 |
| seed | 0 到 100，可选。同一个数值固定云场初始位置 |
| horizon、floor | city 城市或 mountains 远山。stone 湿石地或 ocean 海面 |
| rig | 自由创作选 none。gate 为「末日余晖」的受光、缆线和控制盒预设，按该场景坐标布置 |
| cloud、wind、wet | 云量 0 到 1、云速 0 到 4、石地湿度 0 到 1。海面有独立波纹 |
| tint | 红、绿、蓝三个通道的乘数，每项 0 到 4。数值 1 保留原色 |
| keys | 2 到 256 个关键帧，最多 900 秒，相邻关键帧至少相隔 0.05 秒 |
| keys[].at、eye、lens | 秒、相机三维坐标、焦距系数。系数增大时视野变窄，相机应保持在地面以上 |
| keys[].sun、lift、exposure | 太阳的水平和垂直方向斜率、联动构件相对高度、曝光乘数 |
| keys[].ease | 到下一帧的插值。smooth 使用平滑起停，linear 保持匀速。省略时使用 smooth |
| blocks | 0 到 64 个轴对齐长方体。min 与 max 的三个分量逐一满足前者小于后者。lift 为 true 时整体按关键帧的升降量移动 |
| blocks[].material | slab 顶板、metal 金属、concrete 清水混凝土、rail 栏杆、basalt 玄武岩、lamp 发光条。发光条用于可见灯面 |
| lyrics | 0 到 512 个预览句。at 为起点，end 为终点，按时间排序且互不重叠。text 最多 120 个 UTF-16 代码单元 |
| lyrics[].area | 四个数依次为左边距、上边距、宽度、高度。坐标以画面左上角为原点，均按总宽或总高的比例填写 |
| lyrics[].motion | fade 淡入、rise 从下方轻抬、drift 从右侧移入。通用场景需要纯背景时让 lyrics 为空数组 |
| performance | 省略或选 standard 使用通用文字。doom 指定多机位演出，relief 指定单墙刻字演出 |
| lyrics[].stamps | 用于 doom 和 relief。每字一个绝对起始秒数，递增，首项等于 at，末项早于 end |

DOOM 使用 gate 场景和 40 秒时间轴。字数按行依次为 6、7、5、4、4、6、6、3、4、4。traces.h 保存本片 38 个汉字的原始笔路。排版、字倾斜和各组位置在 lettering.h 中设定。多机位模式中 area 用作参考构图框。两种演出的 motion 都由脚本接管。G 键仅显示参考区。试播纯背景请按 L。

## 组合建筑镜头

sequence 为可选的机位数组，最多 128 项，第一项 at 为 0，两项相隔至少 1.2 秒，末镜至少留 1.2 秒。用 keys 的最后一个时刻规定总时长。未提供 sequence 时使用原有基础场景。可在标准歌词模式下使用建筑镜头。

station 和 gate 分别使用主题站墙和由 keys、blocks 描述的廊道。另有六套程序建筑可用于不同主题。habitat 为住宅，oculus 为圆形天井，viaduct 为高架，cistern 为柱厅，relay 为中继站，spillway 为泄洪坝。它们的结构由 district.h 生成。from、to 是移动起止位置，look 是注视点，三者用三维坐标表示。look 的 Z 坐标应比相机全程的 Z 大至少 0.2 米。lens 在 0.35 至 1.95 之间，sun 是从地面指向太阳的三维方向，Y 和 Z 为正。相邻机位共用转场期间的时间轴。

```json
"sequence": [
  {"at": 0, "place": "gate"},
  {"at": 6, "place": "oculus", "from": [-5,0,-9], "to": [-2,1.5,-8], "look": [-3,22,6], "lens": 0.62, "sun": [0.79,1.6,1]}
]
```

## 检查与导出

在工具包目录打开 PowerShell，以下三条命令分别检查文件、以 4K 渲染并打开窗口、测量墙面的 GPU 耗时。

```powershell
.\FormaScene.exe .\themes\starter.json check
.\FormaScene.exe .\themes\wall.json view 3840 2160
.\FormaScene.exe .\themes\wall.json bench 3840 2160
```

可以用 FFmpeg 在 PowerShell 7.7 使用以下管道导出含声的 4K60 视频。2400 是帧数，后面的 0 是起始帧。改用 cached 可隐藏文字。请勿直接在终端显示二进制流。

```powershell
.\FormaScene.exe .\themes\wall.json titles 3840 2160 2400 0 - | ffmpeg -n -v error -f rawvideo -pixel_format bgra -s 3840x2160 -framerate 60 -i - -i .\audio\FaultLine.wav -c:v libx264 -pix_fmt yuv420p -crf 15 -c:a aac -b:a 192k -movflags +faststart DOOM.mp4
```

更详细的测量和后续接入建议在 [渲染设计](DESIGN.md) 中。

## 原型边界

本片使用固定的逐字时码，不会自动导入任意歌曲或补全字库。光照、前景和架线是为该场景设计的近似。独立预览器不会写入 Forma HiFi 0.9 的曲库、主题或偏好设置。

Windows 版 Forma HiFi 0.9.2 已内置「DOOM · 留痕」。在歌词页打开「样式」即可选择，播放器按当前曲目的时长与歌词时间轴渲染，不需要另行启动预览器。

源码随工具包提供。在包含 Visual Studio 2022 C++ 桌面开发工具、Windows SDK、C++/WinRT 和 fxc 的环境下运行 build.cmd。开发验证可运行 python verify.py，需要 Python 3 和 Windows 显卡环境。使用现有组件制作主题无需构建。可另用 NumPy 和 `python stability.py . --wall --full` 检查整段墙面背景的时域稳定性。去掉 --wall 可复查旧版多机位场景。
