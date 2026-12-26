//! Studio-grade vector icon engine.
//!
//! Every built-in [`IconKind`] is authored on a 24×24 optical grid using GPU
//! Bézier curves (`cubic_bezier_to` / `curve_to`) and round-capped strokes
//! (`LineCap::Round`, `LineJoin::Round`) so icons scale crisply across DPIs,
//! tint cleanly from `ControlPalette`, and stay visually unified without
//! font-dependent Unicode glyphs.

mod transport;

use std::rc::Rc;

use forma_theme::tokens;
use gpui::{
    AnyElement, FillOptions, FillRule, Hsla, LineCap, LineJoin, PathBuilder, PathStyle, Pixels,
    Point, StrokeOptions, Window, canvas, point, prelude::*, px, rgba, svg,
};

/// Unified studio icon family authored on a 24×24 optical grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconKind {
    // Transport (optically softened solid silhouettes)
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    // Audio & stage
    VolumeHigh,
    VolumeMid,
    VolumeMute,
    Lyrics,
    Queue,
    Sliders,
    Scene,
    Compass,
    Layers,
    Appearance,
    Language,
    Expand,
    Minimize,
    MiniPlayer,
    // Music library & management
    Search,
    Folder,
    FolderPlus,
    Refresh,
    Download,
    Disc,
    Artist,
    Playlist,
    Heart,
    HeartFilled,
    Tag,
    Image,
    Trash,
    Filter,
    WaveScan,
    MusicMap,
    CopyCheck,
    // Navigation & system
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronDown,
    Close,
    Plus,
    Check,
    External,
    Settings,
    MoreHorizontal,
}

impl IconKind {
    pub const ALL: &'static [Self] = &[
        Self::Play,
        Self::Pause,
        Self::Stop,
        Self::Prev,
        Self::Next,
        Self::Shuffle,
        Self::Repeat,
        Self::RepeatOne,
        Self::VolumeHigh,
        Self::VolumeMid,
        Self::VolumeMute,
        Self::Lyrics,
        Self::Queue,
        Self::Sliders,
        Self::Scene,
        Self::Compass,
        Self::Layers,
        Self::Appearance,
        Self::Language,
        Self::Expand,
        Self::Minimize,
        Self::MiniPlayer,
        Self::Search,
        Self::Folder,
        Self::FolderPlus,
        Self::Refresh,
        Self::Download,
        Self::Disc,
        Self::Artist,
        Self::Playlist,
        Self::Heart,
        Self::HeartFilled,
        Self::Tag,
        Self::Image,
        Self::Trash,
        Self::Filter,
        Self::WaveScan,
        Self::MusicMap,
        Self::CopyCheck,
        Self::ChevronLeft,
        Self::ChevronRight,
        Self::ChevronUp,
        Self::ChevronDown,
        Self::Close,
        Self::Plus,
        Self::Check,
        Self::External,
        Self::Settings,
        Self::MoreHorizontal,
    ];

    /// Legacy coarse polygon approximation kept for callers expecting normalized
    /// transport geometry; `Icon` itself renders smooth Bézier + stroke vectors.
    pub fn polygons(self) -> &'static [&'static [[f32; 2]]] {
        match self {
            IconKind::Play => &[&[[0.30, 0.18], [0.84, 0.50], [0.30, 0.82]]],
            IconKind::Pause => &[
                &[[0.32, 0.18], [0.44, 0.18], [0.44, 0.82], [0.32, 0.82]],
                &[[0.58, 0.18], [0.70, 0.18], [0.70, 0.82], [0.58, 0.82]],
            ],
            IconKind::Stop => &[&[[0.26, 0.26], [0.74, 0.26], [0.74, 0.74], [0.26, 0.74]]],
            IconKind::Prev => &[
                &[[0.24, 0.20], [0.33, 0.20], [0.33, 0.80], [0.24, 0.80]],
                &[[0.78, 0.18], [0.40, 0.50], [0.78, 0.82]],
            ],
            IconKind::Next => &[
                &[[0.22, 0.18], [0.60, 0.50], [0.22, 0.82]],
                &[[0.67, 0.20], [0.76, 0.20], [0.76, 0.80], [0.67, 0.80]],
            ],
            _ => &[&[[0.20, 0.20], [0.80, 0.20], [0.80, 0.80], [0.20, 0.80]]],
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            IconKind::Play => "播放",
            IconKind::Pause => "暂停",
            IconKind::Stop => "停止",
            IconKind::Prev => "上一首",
            IconKind::Next => "下一首",
            IconKind::Shuffle => "随机播放",
            IconKind::Repeat => "列表循环",
            IconKind::RepeatOne => "单曲循环",
            IconKind::VolumeHigh => "音量",
            IconKind::VolumeMid => "音量",
            IconKind::VolumeMute => "静音",
            IconKind::Lyrics => "歌词",
            IconKind::Queue => "待播队列",
            IconKind::Sliders => "音效调音",
            IconKind::Scene => "演出场景",
            IconKind::Compass => "探索",
            IconKind::Layers => "材质",
            IconKind::Appearance => "界面主题",
            IconKind::Language => "界面语言",
            IconKind::Expand => "沉浸模式",
            IconKind::Minimize => "退出沉浸",
            IconKind::MiniPlayer => "迷你播放器",
            IconKind::Search => "搜索",
            IconKind::Folder => "文件夹",
            IconKind::FolderPlus => "添加目录",
            IconKind::Refresh => "刷新",
            IconKind::Download => "下载",
            IconKind::Disc => "专辑",
            IconKind::Artist => "歌手",
            IconKind::Playlist => "歌单",
            IconKind::Heart => "喜欢",
            IconKind::HeartFilled => "已喜欢",
            IconKind::Tag => "编辑标签",
            IconKind::Image => "封面图片",
            IconKind::Trash => "移除",
            IconKind::Filter => "筛选",
            IconKind::WaveScan => "响度扫描",
            IconKind::MusicMap => "音乐地图",
            IconKind::CopyCheck => "重复检测",
            IconKind::ChevronLeft => "向左",
            IconKind::ChevronRight => "向右",
            IconKind::ChevronUp => "收起",
            IconKind::ChevronDown => "展开",
            IconKind::Close => "关闭",
            IconKind::Plus => "新建",
            IconKind::Check => "确认",
            IconKind::External => "打开位置",
            IconKind::Settings => "设置",
            IconKind::MoreHorizontal => "更多",
        }
    }
}

#[derive(Clone)]
pub enum IconSource {
    Builtin(IconKind),
    /// Continuous play (0) to pause (1) silhouette, tinted like builtin icons.
    PlayPause(f32),
    /// Speaker level and mute transition, both normalized to 0..1.
    Volume { level: f32, mute: f32 },
    /// Closed polygons in a unit box, same convention as [`IconKind`].
    Polygons(Rc<Vec<Vec<[f32; 2]>>>),
    /// Monochrome artwork. GPUI caches the SVG's alpha mask and applies
    /// the current icon ink, including animated relief, at paint time.
    Svg(Rc<Vec<u8>>),
}

impl IconSource {
    pub const fn builtin(kind: IconKind) -> Self {
        Self::Builtin(kind)
    }

    pub fn polygons(polygons: Vec<Vec<[f32; 2]>>) -> Self {
        Self::Polygons(Rc::new(polygons))
    }

    pub fn svg(bytes: impl Into<Vec<u8>>) -> Self {
        Self::Svg(Rc::new(bytes.into()))
    }
}

/// 24×24 optical vector canvas helper for constructing crisp Bézier & stroke icons.
struct VectorPen {
    ox: f32,
    oy: f32,
    s: f32,
    fill: PathBuilder,
    has_fill: bool,
    stroke: PathBuilder,
    has_stroke: bool,
}

impl VectorPen {
    fn new(ox: f32, oy: f32, size: f32) -> Self {
        let s = size / 24.0;
        let line_width = (size * (2.05 / 24.0)).clamp(1.18, 2.55);
        Self {
            ox,
            oy,
            s,
            fill: PathBuilder::default().with_style(PathStyle::Fill(FillOptions {
                fill_rule: FillRule::NonZero,
            })),
            has_fill: false,
            stroke: PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                line_width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                miter_limit: 4.0,
            })),
            has_stroke: false,
        }
    }

    #[inline]
    fn pt(&self, x: f32, y: f32) -> Point<Pixels> {
        point(px(self.ox + x * self.s), px(self.oy + y * self.s))
    }

    fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.has_stroke = true;
        self.stroke.move_to(self.pt(x0, y0));
        self.stroke.line_to(self.pt(x1, y1));
    }

    fn stroke_polyline(&mut self, pts: &[(f32, f32)], close: bool) {
        let Some((&(x0, y0), rest)) = pts.split_first() else {
            return;
        };
        self.has_stroke = true;
        self.stroke.move_to(self.pt(x0, y0));
        for &(x, y) in rest {
            self.stroke.line_to(self.pt(x, y));
        }
        if close {
            self.stroke.close();
        }
    }

    fn stroke_cubic(&mut self, p0: (f32, f32), c1: (f32, f32), c2: (f32, f32), p1: (f32, f32)) {
        self.has_stroke = true;
        self.stroke.move_to(self.pt(p0.0, p0.1));
        self.stroke.cubic_bezier_to(
            self.pt(p1.0, p1.1),
            self.pt(c1.0, c1.1),
            self.pt(c2.0, c2.1),
        );
    }

    fn stroke_quad(&mut self, p0: (f32, f32), ctrl: (f32, f32), p1: (f32, f32)) {
        self.has_stroke = true;
        self.stroke.move_to(self.pt(p0.0, p0.1));
        self.stroke.curve_to(self.pt(p1.0, p1.1), self.pt(ctrl.0, ctrl.1));
    }

    fn add_circle_to(pb: &mut PathBuilder, ox: f32, oy: f32, s: f32, cx: f32, cy: f32, r: f32) {
        let k = r * 0.552_284_8;
        let pt = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
        pb.move_to(pt(cx + r, cy));
        pb.cubic_bezier_to(pt(cx, cy + r), pt(cx + r, cy + k), pt(cx + k, cy + r));
        pb.cubic_bezier_to(pt(cx - r, cy), pt(cx - k, cy + r), pt(cx - r, cy + k));
        pb.cubic_bezier_to(pt(cx, cy - r), pt(cx - r, cy - k), pt(cx - k, cy - r));
        pb.cubic_bezier_to(pt(cx + r, cy), pt(cx + k, cy - r), pt(cx + r, cy - k));
        pb.close();
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32) {
        self.has_stroke = true;
        Self::add_circle_to(&mut self.stroke, self.ox, self.oy, self.s, cx, cy, r);
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32) {
        self.has_fill = true;
        Self::add_circle_to(&mut self.fill, self.ox, self.oy, self.s, cx, cy, r);
    }

    fn add_rounded_rect_to(
        pb: &mut PathBuilder,
        ox: f32,
        oy: f32,
        s: f32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
    ) {
        let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
        let k = r * 0.552_284_8;
        let pt = |px_x: f32, px_y: f32| point(px(ox + px_x * s), px(oy + px_y * s));
        let x1 = x + w;
        let y1 = y + h;
        pb.move_to(pt(x + r, y));
        pb.line_to(pt(x1 - r, y));
        if r > 0.0 {
            pb.cubic_bezier_to(pt(x1, y + r), pt(x1 - r + k, y), pt(x1, y + r - k));
        }
        pb.line_to(pt(x1, y1 - r));
        if r > 0.0 {
            pb.cubic_bezier_to(pt(x1 - r, y1), pt(x1, y1 - r + k), pt(x1 - r + k, y1));
        }
        pb.line_to(pt(x + r, y1));
        if r > 0.0 {
            pb.cubic_bezier_to(pt(x, y1 - r), pt(x + r - k, y1), pt(x, y1 - r + k));
        }
        pb.line_to(pt(x, y + r));
        if r > 0.0 {
            pb.cubic_bezier_to(pt(x + r, y), pt(x, y + r - k), pt(x + r - k, y));
        }
        pb.close();
    }

    fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.has_fill = true;
        Self::add_rounded_rect_to(&mut self.fill, self.ox, self.oy, self.s, x, y, w, h, r);
    }

    fn stroke_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.has_stroke = true;
        Self::add_rounded_rect_to(&mut self.stroke, self.ox, self.oy, self.s, x, y, w, h, r);
    }

    /// Draws a closed polygon with optically rounded quadratic-Bézier corners.
    fn add_rounded_polygon_to(
        pb: &mut PathBuilder,
        ox: f32,
        oy: f32,
        s: f32,
        pts: &[(f32, f32)],
        corner_r: f32,
    ) {
        let n = pts.len();
        if n < 3 {
            return;
        }
        let pt = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
        let inset = |a: (f32, f32), b: (f32, f32)| -> (f32, f32) {
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            let len = (dx * dx + dy * dy).sqrt().max(1e-4);
            let d = corner_r.min(len * 0.42);
            (a.0 + dx * (d / len), a.1 + dy * (d / len))
        };
        let first_start = inset(pts[0], pts[1]);
        pb.move_to(pt(first_start.0, first_start.1));
        for i in 0..n {
            let cur = pts[(i + 1) % n];
            let prev = pts[i];
            let next = pts[(i + 2) % n];
            let arrive = inset(cur, prev);
            let depart = inset(cur, next);
            pb.line_to(pt(arrive.0, arrive.1));
            pb.curve_to(pt(depart.0, depart.1), pt(cur.0, cur.1));
        }
        pb.close();
    }

    fn stroke_rounded_polygon(&mut self, pts: &[(f32, f32)], corner_r: f32) {
        self.has_stroke = true;
        Self::add_rounded_polygon_to(&mut self.stroke, self.ox, self.oy, self.s, pts, corner_r);
    }

    fn add_heart_to(pb: &mut PathBuilder, ox: f32, oy: f32, s: f32) {
        let pt = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
        pb.move_to(pt(12.0, 20.4));
        pb.cubic_bezier_to(pt(3.5, 9.6), pt(8.6, 17.5), pt(3.5, 13.7));
        pb.cubic_bezier_to(pt(8.2, 4.4), pt(3.5, 6.2), pt(5.8, 4.4));
        pb.cubic_bezier_to(pt(12.0, 7.2), pt(10.1, 4.4), pt(11.4, 5.6));
        pb.cubic_bezier_to(pt(15.8, 4.4), pt(12.6, 5.6), pt(13.9, 4.4));
        pb.cubic_bezier_to(pt(20.5, 9.6), pt(18.2, 4.4), pt(20.5, 6.2));
        pb.cubic_bezier_to(pt(12.0, 20.4), pt(20.5, 13.7), pt(15.4, 17.5));
        pb.close();
    }

    fn paths(self) -> [Option<gpui::Path>; 2] {
        [
            self.has_fill.then(|| self.fill.build().ok()).flatten(),
            self.has_stroke.then(|| self.stroke.build().ok()).flatten(),
        ]
    }
}

fn draw_icon_kind(pen: &mut VectorPen, kind: IconKind) {
    draw_icon_pose(pen, kind, 0.);
}

fn draw_icon_pose(pen: &mut VectorPen, kind: IconKind, t: f32) {
    match kind {
        IconKind::Play => transport::play(pen, 0.),
        IconKind::Pause => transport::play(pen, 1.),
        IconKind::Stop => {
            pen.fill_rounded_rect(5.6, 5.6, 12.8, 12.8, 2.6);
        }
        IconKind::Prev => transport::next(pen, true),
        IconKind::Next => transport::next(pen, false),
        IconKind::Shuffle => transport::shuffle(pen, t),
        IconKind::Repeat | IconKind::RepeatOne => transport::repeat(pen, kind == IconKind::RepeatOne, t),
        IconKind::VolumeHigh => transport::volume(pen, 0.8, 0.),
        IconKind::VolumeMid => transport::volume(pen, 0.35, 0.),
        IconKind::VolumeMute => transport::volume(pen, 0., 1.),
        IconKind::Lyrics => transport::lyrics(pen),
        IconKind::Queue => transport::queue(pen),
        IconKind::Sliders => {
            // Three studio audio fader channels
            pen.stroke_line(6.0, 4.2, 6.0, 11.4);
            pen.stroke_line(6.0, 16.2, 6.0, 19.8);
            pen.fill_rounded_rect(3.8, 12.3, 4.4, 3.0, 1.25);

            pen.stroke_line(12.0, 4.2, 12.0, 6.8);
            pen.stroke_line(12.0, 11.6, 12.0, 19.8);
            pen.fill_rounded_rect(9.8, 7.7, 4.4, 3.0, 1.25);

            pen.stroke_line(18.0, 4.2, 18.0, 13.4);
            pen.stroke_line(18.0, 18.2, 18.0, 19.8);
            pen.fill_rounded_rect(15.8, 14.3, 4.4, 3.0, 1.25);
        }
        IconKind::Scene => {
            // A widescreen frame with a single subtitle, legible at 14 px.
            pen.stroke_rounded_rect(2.6, 4.8, 18.8, 14.4, 3.1);
            pen.stroke_line(7.8, 14.8, 16.2, 14.8);
        }
        IconKind::Compass => {
            pen.stroke_circle(12., 12., 9.1);
            pen.has_fill = true;
            VectorPen::add_rounded_polygon_to(
                &mut pen.fill, pen.ox, pen.oy, pen.s,
                &[(16.85, 7.15), (13.75, 13.75), (7.15, 16.85), (10.25, 10.25)], 0.62,
            );
        }
        IconKind::Layers => {
            // The second sheet is open so both edges stay distinct at small sizes.
            pen.stroke_rounded_rect(6.8, 3.25, 13.95, 13.25, 2.85);
            pen.stroke_line(3.25, 8.4, 3.25, 17.55);
            pen.stroke_cubic((3.25, 17.55), (3.25, 19.55), (4.45, 20.75), (6.45, 20.75));
            pen.stroke_line(6.45, 20.75, 15.6, 20.75);
        }
        IconKind::Appearance => {
            pen.stroke_circle(12., 12., 8.9);
            pen.has_fill = true;
            pen.fill.move_to(pen.pt(12., 3.1));
            pen.fill.cubic_bezier_to(pen.pt(20.9, 12.), pen.pt(16.92, 3.1), pen.pt(20.9, 7.08));
            pen.fill.cubic_bezier_to(pen.pt(12., 20.9), pen.pt(20.9, 16.92), pen.pt(16.92, 20.9));
            pen.fill.close();
        }
        IconKind::Language => {
            pen.stroke_circle(12., 12., 9.1);
            pen.stroke_line(3., 12., 21., 12.);
            pen.stroke_cubic((12., 2.9), (6.85, 7.1), (6.85, 16.9), (12., 21.1));
            pen.stroke_cubic((12., 2.9), (17.15, 7.1), (17.15, 16.9), (12., 21.1));
        }
        IconKind::Expand => transport::corners(pen, t),
        IconKind::Minimize => transport::corners(pen, 1. - t),
        IconKind::MiniPlayer => transport::mini(pen),
        IconKind::Search => {
            pen.stroke_circle(10.5, 10.5, 5.65);
            pen.stroke_line(14.6, 14.6, 19.6, 19.6);
        }
        IconKind::Folder => {
            pen.stroke_rounded_polygon(
                &[
                    (3.2, 5.2),
                    (9.5, 5.2),
                    (11.6, 7.8),
                    (20.8, 7.8),
                    (20.8, 18.8),
                    (3.2, 18.8),
                ],
                1.8,
            );
        }
        IconKind::FolderPlus => {
            draw_icon_kind(pen, IconKind::Folder);
            pen.stroke_line(12.0, 10.8, 12.0, 15.8);
            pen.stroke_line(9.5, 13.3, 14.5, 13.3);
        }
        IconKind::Refresh => {
            // A continuous return arc leaves no round caps at the joins.
            let (x, y, s) = (pen.ox, pen.oy, pen.s);
            let p = |u: f32, v: f32| point(px(x + u * s), px(y + v * s));
            pen.has_stroke = true;
            let arc = &mut pen.stroke;
            arc.move_to(p(19.30, 15.30));
            arc.cubic_bezier_to(p(12., 20.), p(18.04, 18.13), p(15.26, 20.));
            arc.cubic_bezier_to(p(4., 12.), p(7.58, 20.), p(4., 16.42));
            arc.cubic_bezier_to(p(12., 4.), p(4., 7.58), p(7.58, 4.));
            arc.cubic_bezier_to(p(19.48, 9.15), p(15.40, 4.), p(18.32, 6.11));
            pen.stroke_polyline(&[(15.04, 9.15), (19.48, 9.15), (19.48, 4.71)], false);
        }
        IconKind::Download => {
            pen.stroke_line(12.0, 4.2, 12.0, 15.2);
            pen.stroke_polyline(&[(7.6, 11.2), (12.0, 15.6), (16.4, 11.2)], false);
            pen.stroke_polyline(&[(4.4, 16.4), (4.4, 19.2), (19.6, 19.2), (19.6, 16.4)], false);
        }
        IconKind::Disc => {
            // Centre the short groove between the spindle and the outer rim.
            pen.stroke_circle(12., 12., 9.05);
            pen.stroke_circle(12., 12., 2.45);
            pen.stroke_quad((6.72, 9.72), (7.88, 6.98), (10.76, 6.39));
        }
        IconKind::Artist => {
            pen.stroke_circle(12.0, 8.2, 3.8);
            pen.stroke_cubic((4.8, 19.8), (5.4, 14.8), (18.6, 14.8), (19.2, 19.8));
        }
        IconKind::Playlist => {
            pen.stroke_line(3.65, 5.65, 14.45, 5.65);
            pen.stroke_line(3.65, 11.05, 12.25, 11.05);
            pen.stroke_line(3.65, 16.45, 9.85, 16.45);
            // The stem and note head form a single cut silhouette. No
            // separate highlight crosses the head at the base of the stem.
            let (x, y, s) = (pen.ox, pen.oy, pen.s);
            let p = |u: f32, v: f32| point(px(x + u * s), px(y + v * s));
            pen.has_fill = true;
            let note = &mut pen.fill;
            note.move_to(p(16.42, 14.94));
            note.line_to(p(16.42, 9.22));
            note.curve_to(p(17.27, 8.08), p(16.42, 8.29));
            note.line_to(p(20.42, 7.30));
            note.cubic_bezier_to(p(20.95, 9.32), p(21.75, 6.97), p(22.27, 9.));
            note.line_to(p(18.52, 9.92));
            note.line_to(p(18.52, 16.72));
            note.cubic_bezier_to(p(15.16, 19.64), p(18.52, 18.39), p(16.94, 19.64));
            note.cubic_bezier_to(p(12.86, 17.69), p(13.84, 19.64), p(12.86, 18.92));
            note.cubic_bezier_to(p(16.42, 14.94), p(12.86, 16.), p(14.72, 14.79));
            note.close();
        }
        IconKind::Heart => {
            pen.has_stroke = true;
            VectorPen::add_heart_to(&mut pen.stroke, pen.ox, pen.oy, pen.s);
            if t > 0.01 {
                let inset = 12. * pen.s * (1. - t);
                pen.has_fill = true;
                VectorPen::add_heart_to(&mut pen.fill, pen.ox + inset, pen.oy + inset, pen.s * t);
            }
        }
        IconKind::HeartFilled => {
            pen.has_fill = true;
            VectorPen::add_heart_to(&mut pen.fill, pen.ox, pen.oy, pen.s);
        }
        IconKind::Tag => {
            pen.stroke_rounded_polygon(
                &[(4.2, 4.2), (11.6, 4.2), (20.0, 12.6), (12.6, 20.0), (4.2, 11.6)],
                1.6,
            );
            pen.fill_circle(8.4, 8.4, 1.35);
        }
        IconKind::Image => {
            pen.stroke_rounded_rect(3.8, 4.4, 16.4, 15.2, 2.8);
            pen.fill_circle(8.8, 9.2, 1.45);
            pen.stroke_polyline(&[(5.4, 17.8), (10.4, 12.8), (13.4, 15.6), (16.0, 13.2), (19.2, 16.8)], false);
        }
        IconKind::Trash => transport::trash(pen),
        IconKind::MusicMap => transport::map(pen),
        IconKind::Filter => {
            pen.stroke_line(4.0, 6.6, 20.0, 6.6);
            pen.stroke_line(6.8, 12.0, 17.2, 12.0);
            pen.stroke_line(9.8, 17.4, 14.2, 17.4);
        }
        IconKind::WaveScan => {
            pen.stroke_line(4.0, 10.2, 4.0, 13.8);
            pen.stroke_line(8.0, 6.6, 8.0, 17.4);
            pen.stroke_line(12.0, 4.2, 12.0, 19.8);
            pen.stroke_line(16.0, 7.6, 16.0, 16.4);
            pen.stroke_line(20.0, 10.2, 20.0, 13.8);
        }
        IconKind::CopyCheck => {
            pen.stroke_rounded_rect(8.4, 8.4, 11.4, 11.4, 2.2);
            pen.stroke_polyline(&[(5.4, 15.4), (4.2, 15.4), (4.2, 4.2), (15.4, 4.2), (15.4, 5.4)], false);
            pen.stroke_polyline(&[(11.4, 14.2), (13.3, 16.1), (17.0, 12.2)], false);
        }
        IconKind::ChevronLeft => {
            pen.stroke_polyline(&[(14.8, 5.8), (8.6, 12.0), (14.8, 18.2)], false);
        }
        IconKind::ChevronRight => {
            pen.stroke_polyline(&[(9.2, 5.8), (15.4, 12.0), (9.2, 18.2)], false);
        }
        IconKind::ChevronUp => {
            pen.stroke_polyline(&[(5.8, 14.8), (12.0, 8.6), (18.2, 14.8)], false);
        }
        IconKind::ChevronDown => {
            pen.stroke_polyline(&[(5.8, 9.2), (12.0, 15.4), (18.2, 9.2)], false);
        }
        IconKind::Close => {
            pen.stroke_line(6.2, 6.2, 17.8, 17.8);
            pen.stroke_line(17.8, 6.2, 6.2, 17.8);
        }
        IconKind::Plus => {
            pen.stroke_line(12.0, 5.2, 12.0, 18.8);
            pen.stroke_line(5.2, 12.0, 18.8, 12.0);
        }
        IconKind::Check => {
            pen.stroke_polyline(&[(5.2, 12.6), (9.8, 17.2), (18.8, 7.2)], false);
        }
        IconKind::External => {
            pen.stroke_polyline(&[(14.0, 4.6), (19.4, 4.6), (19.4, 10.0)], false);
            pen.stroke_line(10.6, 13.4, 19.2, 4.8);
            pen.stroke_polyline(&[(10.6, 5.4), (5.0, 5.4), (5.0, 19.0), (18.6, 19.0), (18.6, 13.4)], false);
        }
        IconKind::Settings => {
            // Place each tooth square to its radius. The wider roots keep
            // open channels on both sides of the bore at 13–16 dp.
            let tooth = [(-1.98, -7.12), (-1.37, -9.45), (1.37, -9.45), (1.98, -7.12)];
            let rim: [(f32, f32); 24] = std::array::from_fn(|step| {
                let (x, y) = tooth[step % 4];
                let (sin, cos) = ((step / 4) as f32 * std::f32::consts::FRAC_PI_3).sin_cos();
                (12. + cos * x - sin * y, 12. + sin * x + cos * y)
            });
            pen.stroke_rounded_polygon(&rim, 0.94);
            pen.stroke_circle(12., 12., 2.78);
        }
        IconKind::MoreHorizontal => {
            pen.fill_circle(6.0, 12.0, 1.55);
            pen.fill_circle(12.0, 12.0, 1.55);
            pen.fill_circle(18.0, 12.0, 1.55);
        }
    }
}

/// A tinted vector icon sized to a square box from `tokens::icon_size`.
pub struct Icon {
    source: IconSource,
    size: f32,
    color: u32,
    alpha: f32,
    relief: Option<(crate::ReliefMotion, forma_theme::ControlPalette)>,
}

impl Icon {
    pub fn new(source: IconSource, size: f32, color: u32) -> Self {
        Self {
            source,
            size: size.max(1.0),
            color,
            alpha: 1.0,
            relief: None,
        }
    }

    pub fn builtin(kind: IconKind, size: f32, color: u32) -> Self {
        Self::new(IconSource::Builtin(kind), size, color)
    }

    /// Optical softening of the glyph. `color` stays `0xRRGGBB` like the rest of
    /// the palette; alpha is separate so tokens never carry two meanings.
    pub fn alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha.clamp(0.0, 1.0);
        self
    }

    /// Light a glyph in the same frame as its host. Use the host's
    /// `ReliefMotion::wrap` once around the complete legend for key travel.
    pub fn relief(mut self, motion: crate::ReliefMotion, palette: forma_theme::ControlPalette) -> Self {
        self.relief = Some((motion, palette));
        self
    }

    /// Fill and stroke contours for vectors and caller-supplied polygons.
    /// Monochrome SVGs use GPUI's mask atlas via `into_element` instead.
    pub fn vector_paths(&self, origin: Point<Pixels>) -> [Option<gpui::Path>; 2] {
        self.vector_paths_at(origin, 0.)
    }

    /// Same geometry as the resting icon. `amount` controls the repeat/shuffle
    /// pulse, the fill of a heart or the transition between stage corners.
    pub fn vector_paths_at(&self, origin: Point<Pixels>, amount: f32) -> [Option<gpui::Path>; 2] {
        let amount = if amount.is_finite() { amount.clamp(0., 1.) } else { 0. };
        let mut pen = VectorPen::new(origin.x.into(), origin.y.into(), self.size);
        match self.source {
            IconSource::Builtin(kind) => draw_icon_pose(&mut pen, kind, amount),
            IconSource::PlayPause(t) => transport::play(&mut pen, t),
            IconSource::Volume { level, mute } => transport::volume(&mut pen, level, mute),
            IconSource::Polygons(ref contours) => {
                // Preserve the polygon API's fill rule, including cut-outs.
                let mut fill = PathBuilder::fill();
                for contour in contours.iter() {
                    if contour.len() < 3 || !contour.iter().flatten().all(|v| v.is_finite()) {
                        continue;
                    }
                    let pt = |[x, y]: [f32; 2]| origin + point(px(x * self.size), px(y * self.size));
                    fill.move_to(pt(contour[0]));
                    for &vertex in &contour[1..] {
                        fill.line_to(pt(vertex));
                    }
                    fill.close();
                }
                return [fill.build().ok(), None];
            }
            IconSource::Svg(_) => return [None, None],
        }
        pen.paths()
    }

    /// Paint a vector glyph directly inside a host canvas.
    pub fn paint_vector(&self, origin: Point<Pixels>, window: &mut Window) {
        let paths = self.vector_paths(origin);
        if let Some((motion, palette)) = &self.relief {
            motion.paint_paths(window, &paths, self.color, self.alpha, *palette);
            return;
        }
        let color: Hsla = rgba((self.color << 8) | (self.alpha * 255.).round() as u32).into();
        for path in paths.into_iter().flatten() {
            window.paint_path(path, color);
        }
    }

    pub fn into_element(self) -> AnyElement {
        let size = self.size;
        if let IconSource::Svg(bytes) = self.source {
            let ink = gpui::rgb(self.color).opacity(self.alpha);
            let Some((motion, palette)) = self.relief else {
                return svg()
                    .data(bytes.as_slice())
                    .text_color(ink)
                    .size(px(size))
                    .flex_none()
                    .into_any_element();
            };
            // The key is content-based like gpui::Svg::data, never dependent
            // on pointer identity, theme, interaction state or screen position.
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut hash = DefaultHasher::new();
            bytes.as_slice().hash(&mut hash);
            let key = gpui::SharedString::from(format!("forma/icon/{:x}", hash.finish()));
            return canvas(
                |_, _, _| (),
                move |bounds, _, w, cx| {
                    motion.paint_svg_mask(w, cx, bounds, (key, bytes.as_slice()), ink, palette);
                },
            )
            .size(px(size))
            .flex_none()
            .into_any_element();
        }
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| self.paint_vector(bounds.origin, window),
        )
        .size(px(size))
        .flex_none()
        .into_any_element()
    }
}

/// Default icon box for compact controls.
pub const DEFAULT_ICON_SIZE: f32 = tokens::icon_size::MEDIUM;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_polygons_stay_inside_the_unit_box() {
        for kind in [IconKind::Play, IconKind::Pause, IconKind::Prev, IconKind::Next] {
            let polygons = kind.polygons();
            assert!(!polygons.is_empty(), "{kind:?} has no geometry");
            for polygon in polygons {
                assert!(polygon.len() >= 3, "{kind:?} polygon is not closed");
                for &[x, y] in *polygon {
                    assert!((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y));
                }
            }
        }
    }

    #[test]
    fn transport_morphs_have_valid_outlines_at_small_sizes() {
        for size in [16., 20., 24., 30.] {
            for frame in 0..=60 {
                let t = frame as f32 / 60.;
                let mut pen = VectorPen::new(0., 0., size);
                transport::play(&mut pen, t);
                assert!(pen.has_fill && pen.fill.build().is_ok());
                let mut speaker = VectorPen::new(0., 0., size);
                transport::volume(&mut speaker, 1. - t, t);
                assert!(speaker.has_stroke && speaker.stroke.build().is_ok());
                if speaker.has_fill {
                    assert!(speaker.fill.build().is_ok());
                }
            }
        }
    }

    #[test]
    fn animated_transport_marks_keep_their_readable_span_at_half_travel() {
        use gpui::{Bounds, ContentMask, PaintedPath, rgb, size};
        let origin = point(px(2.), px(2.));
        for kind in [IconKind::Shuffle, IconKind::Repeat, IconKind::RepeatOne,
            IconKind::Heart, IconKind::Expand, IconKind::Minimize] {
            for edge in [14., 18., 20., 24.] {
                let mask = ContentMask { bounds: Bounds::new(
                    point(px(0.), px(0.)), size(px(edge + 4.), px(edge + 4.)),
                ) };
                let icon = Icon::builtin(kind, edge, 0);
                for amount in [-1., 0., 0.25, 0.5, 0.75, 1., 2., f32::NAN] {
                    let paths = icon.vector_paths_at(origin, amount);
                    let stroke = paths[1].clone().expect("unbroken transport mark");
                    for scale in [1., 1.25, 1.5, 2.] {
                        let painted = PaintedPath::new(stroke.clone(), scale, mask, rgb(0).into());
                        let b = painted.bounds();
                        assert!(b.size.width.0 > edge * scale * 0.5, "{kind:?}: {amount}");
                        assert!(b.size.height.0 > edge * scale * 0.5, "{kind:?}: {amount}");
                        assert!(b.left().0 >= 0. && b.top().0 >= 0.);
                        assert!(b.right().0 <= (edge + 4.) * scale && b.bottom().0 <= (edge + 4.) * scale);
                    }
                }
            }
        }
    }

    #[test]
    fn every_builtin_icon_builds_valid_vector_paths_and_label() {
        for &kind in IconKind::ALL {
            assert!(!kind.label_zh().is_empty(), "{kind:?} missing label");
            let mut pen = VectorPen::new(0.0, 0.0, 24.0);
            draw_icon_kind(&mut pen, kind);
            assert!(
                pen.has_fill || pen.has_stroke,
                "{kind:?} emitted neither fill nor stroke geometry"
            );
            if pen.has_fill {
                assert!(pen.fill.build().is_ok(), "{kind:?} fill path failed to build");
            }
            if pen.has_stroke {
                assert!(
                    pen.stroke.build().is_ok(),
                    "{kind:?} stroke path failed to build"
                );
            }
        }
    }

    #[test]
    fn custom_polygons_round_trip() {
        let source = IconSource::polygons(vec![vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]]);
        let glyph = Icon::new(source, 18., 0x342e28);
        let [fill, stroke] = glyph.vector_paths(point(px(1.), px(2.)));
        assert!(fill.is_some());
        assert!(stroke.is_none());
    }

    #[test]
    fn alpha_defaults_to_opaque_and_clamps() {
        let make = || Icon::builtin(IconKind::Play, 16.0, 0xf4f2ec);
        assert_eq!(make().alpha, 1.0);
        assert_eq!(make().alpha(0.93).alpha, 0.93);
        assert_eq!(make().alpha(2.0).alpha, 1.0);
        assert_eq!(make().alpha(-1.0).alpha, 0.0);
    }

    #[test]
    fn svg_source_carries_bytes_not_polygons() {
        let source = IconSource::svg(&b"<svg/>"[..]);
        let icon = Icon::new(source.clone(), 18., 0x342e28);
        assert!(icon.vector_paths(Default::default()).iter().all(Option::is_none));
        assert!(matches!(source, IconSource::Svg(_)));
    }
}
