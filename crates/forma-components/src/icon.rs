//! Studio-grade vector icon engine.
//!
//! Every built-in [`IconKind`] is authored on a 24×24 optical grid using GPU
//! Bézier curves (`cubic_bezier_to` / `curve_to`) and round-capped strokes
//! (`LineCap::Round`, `LineJoin::Round`) so icons scale crisply across DPIs,
//! tint cleanly from `ControlPalette`, and stay visually unified without
//! font-dependent Unicode glyphs.

use std::rc::Rc;

use forma_theme::tokens;
use gpui::{
    AnyElement, FillOptions, FillRule, Hsla, LineCap, LineJoin, PathBuilder, PathStyle, Pixels,
    Point, StrokeOptions, Window, canvas, div, point, prelude::*, px, rgba, svg,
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
    Sparkles,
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
        Self::Sparkles,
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
            IconKind::Sparkles => "动态舞台",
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
    /// Closed polygons in a unit box, same convention as [`IconKind`].
    Polygons(Rc<Vec<Vec<[f32; 2]>>>),
    /// Raw SVG bytes. Rendered as authored — GPUI cannot retint an SVG, so use
    /// `Builtin` or `Polygons` when the icon must follow the control's palette color.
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

    fn owned_polygons(&self) -> Vec<Vec<[f32; 2]>> {
        match self {
            IconSource::Builtin(kind) => kind
                .polygons()
                .iter()
                .map(|polygon| polygon.to_vec())
                .collect(),
            IconSource::Polygons(polygons) => polygons.as_ref().clone(),
            IconSource::PlayPause(_) | IconSource::Svg(_) => Vec::new(),
        }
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

    fn fill_rounded_polygon(&mut self, pts: &[(f32, f32)], corner_r: f32) {
        self.has_fill = true;
        Self::add_rounded_polygon_to(&mut self.fill, self.ox, self.oy, self.s, pts, corner_r);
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

    fn finish(self, window: &mut Window, color: Hsla) {
        if self.has_fill
            && let Ok(path) = self.fill.build()
        {
            window.paint_path(path, color);
        }
        if self.has_stroke
            && let Ok(path) = self.stroke.build()
        {
            window.paint_path(path, color);
        }
    }
}

// Split the triangle on a vertical chord. Its two halves open into bars
// without rotating the tip or moving the control's optical centre.
fn draw_play_pause(pen: &mut VectorPen, mix: f32) {
    let t = mix.clamp(0.0, 1.0);
    if t <= 0.001 {
        return draw_icon_kind(pen, IconKind::Play);
    }
    if t >= 0.999 {
        return draw_icon_kind(pen, IconKind::Pause);
    }
    let blend = |a: f32, b: f32| a + (b - a) * t;
    let a = blend(7.2, 6.1);
    let b = blend(12.7, 10.4);
    let c = blend(12.7, 13.6);
    let d = blend(19.8, 17.9);
    let outer = blend(4.9, 5.2);
    let chord = blend(8.0, 5.2);
    let tip = blend(12.0, 5.2);
    pen.fill_rounded_polygon(&[(a, outer), (b, chord), (b, 24.0-chord), (a, 24.0-outer)], 1.65);
    pen.fill_rounded_polygon(&[(c, chord), (d, tip), (d, 24.0-tip), (c, 24.0-chord)], 1.65);
}

fn draw_icon_kind(pen: &mut VectorPen, kind: IconKind) {
    match kind {
        IconKind::Play => {
            pen.fill_rounded_polygon(&[(7.2, 4.9), (19.8, 12.0), (7.2, 19.1)], 2.1);
        }
        IconKind::Pause => {
            pen.fill_rounded_rect(6.1, 5.2, 4.3, 13.6, 1.65);
            pen.fill_rounded_rect(13.6, 5.2, 4.3, 13.6, 1.65);
        }
        IconKind::Stop => {
            pen.fill_rounded_rect(5.6, 5.6, 12.8, 12.8, 2.6);
        }
        IconKind::Prev => {
            pen.fill_rounded_rect(5.0, 5.8, 2.3, 12.4, 1.15);
            pen.fill_rounded_polygon(&[(18.8, 5.7), (8.3, 12.0), (18.8, 18.3)], 1.9);
        }
        IconKind::Next => {
            pen.fill_rounded_polygon(&[(5.2, 5.7), (15.7, 12.0), (5.2, 18.3)], 1.9);
            pen.fill_rounded_rect(16.7, 5.8, 2.3, 12.4, 1.15);
        }
        IconKind::Shuffle => {
            // Smooth S-curve crossing ribbons with clean arrow tips
            pen.stroke_cubic((3.5, 7.2), (10.5, 7.2), (13.0, 16.8), (20.0, 16.8));
            pen.stroke_cubic((3.5, 16.8), (10.5, 16.8), (13.0, 7.2), (20.0, 7.2));
            pen.stroke_polyline(&[(17.2, 4.5), (20.2, 7.2), (17.2, 9.9)], false);
            pen.stroke_polyline(&[(17.2, 14.1), (20.2, 16.8), (17.2, 19.5)], false);
        }
        IconKind::Repeat => {
            // Upper loop path (left -> top -> right arrow)
            pen.stroke_polyline(&[(4.0, 11.2), (4.0, 9.2)], false);
            pen.stroke_quad((4.0, 9.2), (4.0, 6.2), (7.2, 6.2));
            pen.stroke_line(7.2, 6.2, 19.8, 6.2);
            pen.stroke_polyline(&[(16.8, 3.6), (19.8, 6.2), (16.8, 8.8)], false);
            // Lower loop path (right -> bottom -> left arrow)
            pen.stroke_polyline(&[(20.0, 12.8), (20.0, 14.8)], false);
            pen.stroke_quad((20.0, 14.8), (20.0, 17.8), (16.8, 17.8));
            pen.stroke_line(16.8, 17.8, 4.2, 17.8);
            pen.stroke_polyline(&[(7.2, 15.2), (4.2, 17.8), (7.2, 20.4)], false);
        }
        IconKind::RepeatOne => {
            draw_icon_kind(pen, IconKind::Repeat);
            // Crisp compact "1" centered inside the loop
            pen.stroke_polyline(&[(10.9, 10.2), (12.2, 9.2), (12.2, 14.8)], false);
        }
        IconKind::VolumeHigh | IconKind::VolumeMid | IconKind::VolumeMute => {
            // Smooth speaker cone silhouette (stroke with rounded corners)
            pen.stroke_rounded_polygon(
                &[
                    (3.4, 9.2),
                    (7.8, 9.2),
                    (13.2, 4.8),
                    (13.2, 19.2),
                    (7.8, 14.8),
                    (3.4, 14.8),
                ],
                1.0,
            );
            match kind {
                IconKind::VolumeHigh => {
                    pen.stroke_quad((16.2, 9.0), (18.4, 12.0), (16.2, 15.0));
                    pen.stroke_quad((18.8, 6.4), (22.0, 12.0), (18.8, 17.6));
                }
                IconKind::VolumeMid => {
                    pen.stroke_quad((16.4, 8.8), (18.9, 12.0), (16.4, 15.2));
                }
                IconKind::VolumeMute => {
                    pen.stroke_line(16.4, 9.4, 21.0, 14.0);
                    pen.stroke_line(21.0, 9.4, 16.4, 14.0);
                }
                _ => {}
            }
        }
        IconKind::Lyrics => {
            pen.stroke_rounded_rect(3.6, 5.0, 16.8, 14.0, 3.6);
            pen.stroke_line(7.3, 10.0, 16.7, 10.0);
            pen.stroke_line(7.3, 14.0, 12.6, 14.0);
            pen.fill_circle(16.5, 14.0, 0.86);
        }
        IconKind::Queue => {
            pen.stroke_line(4.4, 6.4, 19.6, 6.4);
            pen.stroke_line(4.4, 12.0, 13.6, 12.0);
            pen.stroke_line(4.4, 17.6, 11.0, 17.6);
            pen.stroke_polyline(&[(18.0, 17.2), (18.0, 11.1), (20.6, 12.0)], false);
            pen.fill_circle(16.4, 17.5, 1.8);
        }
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
        IconKind::Sparkles => {
            // Primary 4-point Bézier star
            pen.has_fill = true;
            let (ox, oy, s) = (pen.ox, pen.oy, pen.s);
            let p = move |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
            pen.fill.move_to(p(11.0, 3.0));
            pen.fill.cubic_bezier_to(p(19.0, 11.0), p(11.6, 8.6), p(13.4, 10.4));
            pen.fill.cubic_bezier_to(p(11.0, 19.0), p(13.4, 11.6), p(11.6, 13.4));
            pen.fill.cubic_bezier_to(p(3.0, 11.0), p(10.4, 13.4), p(8.6, 11.6));
            pen.fill.cubic_bezier_to(p(11.0, 3.0), p(8.6, 10.4), p(10.4, 8.6));
            pen.fill.close();
            // Companion micro-sparkle top-right
            pen.fill.move_to(p(18.4, 14.0));
            pen.fill.cubic_bezier_to(p(21.4, 17.0), p(18.7, 16.1), p(19.3, 16.7));
            pen.fill.cubic_bezier_to(p(18.4, 20.0), p(19.3, 17.3), p(18.7, 17.9));
            pen.fill.cubic_bezier_to(p(15.4, 17.0), p(18.1, 17.9), p(17.5, 17.3));
            pen.fill.cubic_bezier_to(p(18.4, 14.0), p(17.5, 16.7), p(18.1, 16.1));
            pen.fill.close();
        }
        IconKind::Expand => {
            // 4 sleek rounded corner brackets
            pen.stroke_polyline(&[(4.2, 9.2), (4.2, 4.4), (9.2, 4.4)], false);
            pen.stroke_polyline(&[(14.8, 4.4), (19.8, 4.4), (19.8, 9.2)], false);
            pen.stroke_polyline(&[(4.2, 14.8), (4.2, 19.6), (9.2, 19.6)], false);
            pen.stroke_polyline(&[(14.8, 19.6), (19.8, 19.6), (19.8, 14.8)], false);
        }
        IconKind::MiniPlayer => {
            pen.stroke_rounded_rect(2.5, 4.5, 19., 15., 3.);
            pen.fill_rounded_rect(10.8, 11.2, 8.1, 5.8, 1.35);
        }
        IconKind::Minimize => {
            pen.stroke_polyline(&[(4.2, 9.4), (9.2, 9.4), (9.2, 4.4)], false);
            pen.stroke_polyline(&[(14.8, 4.4), (14.8, 9.4), (19.8, 9.4)], false);
            pen.stroke_polyline(&[(4.2, 14.6), (9.2, 14.6), (9.2, 19.6)], false);
            pen.stroke_polyline(&[(14.8, 19.6), (14.8, 14.6), (19.8, 14.6)], false);
        }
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
            // 270-degree smooth arc + arrow tip
            pen.stroke_cubic((19.4, 9.4), (18.2, 5.6), (14.6, 3.8), (10.6, 4.4));
            pen.stroke_cubic((10.6, 4.4), (6.0, 5.1), (3.4, 9.6), (4.6, 14.2));
            pen.stroke_cubic((4.6, 14.2), (5.8, 18.6), (10.6, 20.8), (15.2, 19.2));
            pen.stroke_cubic((15.2, 19.2), (17.2, 18.5), (18.8, 17.0), (19.6, 15.2));
            pen.stroke_polyline(&[(15.6, 9.4), (19.6, 9.4), (19.6, 5.2)], false);
        }
        IconKind::Download => {
            pen.stroke_line(12.0, 4.2, 12.0, 15.2);
            pen.stroke_polyline(&[(7.6, 11.2), (12.0, 15.6), (16.4, 11.2)], false);
            pen.stroke_polyline(&[(4.4, 16.4), (4.4, 19.2), (19.6, 19.2), (19.6, 16.4)], false);
        }
        IconKind::Disc => {
            pen.stroke_circle(12.0, 12.0, 8.6);
            pen.stroke_circle(12.0, 12.0, 2.5);
            pen.stroke_quad((8.2, 7.6), (9.8, 6.2), (12.0, 6.2));
        }
        IconKind::Artist => {
            pen.stroke_circle(12.0, 8.2, 3.8);
            pen.stroke_cubic((4.8, 19.8), (5.4, 14.8), (18.6, 14.8), (19.2, 19.8));
        }
        IconKind::Playlist => {
            pen.stroke_line(4.0, 6.5, 15.2, 6.5);
            pen.stroke_line(4.0, 11.5, 13.0, 11.5);
            pen.stroke_line(4.0, 16.5, 11.0, 16.5);
            pen.stroke_polyline(&[(17.0, 16.6), (17.0, 9.2), (20.6, 8.4)], false);
            pen.fill_circle(15.5, 17.2, 2.2);
        }
        IconKind::Heart => {
            pen.has_stroke = true;
            VectorPen::add_heart_to(&mut pen.stroke, pen.ox, pen.oy, pen.s);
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
        IconKind::Trash => {
            pen.stroke_line(4.4, 6.6, 19.6, 6.6);
            pen.stroke_polyline(&[(9.2, 6.6), (9.8, 4.2), (14.2, 4.2), (14.8, 6.6)], false);
            pen.stroke_polyline(&[(6.2, 6.6), (7.2, 19.4), (16.8, 19.4), (17.8, 6.6)], false);
            pen.stroke_line(10.2, 10.6, 10.2, 15.8);
            pen.stroke_line(13.8, 10.6, 13.8, 15.8);
        }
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
            let rim: [(f32, f32); 24] = std::array::from_fn(|step| {
                let angle = step as f32 * std::f32::consts::TAU / 24.0;
                let radius = [7.0, 8.7, 8.7, 7.0][step % 4];
                (12.0 + angle.cos() * radius, 12.0 + angle.sin() * radius)
            });
            pen.stroke_rounded_polygon(&rim, 0.82);
            pen.stroke_circle(12.0, 12.0, 2.65);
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
}

impl Icon {
    pub fn new(source: IconSource, size: f32, color: u32) -> Self {
        Self {
            source,
            size: size.max(1.0),
            color,
            alpha: 1.0,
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

    pub fn into_element(self) -> AnyElement {
        let size = self.size;
        if let IconSource::Svg(bytes) = &self.source {
            return svg()
                .data(bytes.as_slice())
                .w(px(size))
                .h(px(size))
                .into_any_element();
        }

        let color: Hsla = rgba((self.color << 8) | (self.alpha * 255.0).round() as u32).into();
        if matches!(self.source, IconSource::Builtin(_) | IconSource::PlayPause(_)) {
            return div()
                .w(px(size))
                .h(px(size))
                .flex_none()
                .child(
                    canvas(
                        move |bounds, _, _| bounds,
                        move |_outer, bounds, window, _| {
                            let ox = f32::from(bounds.origin.x);
                            let oy = f32::from(bounds.origin.y);
                            let scale = f32::from(bounds.size.width)
                                .min(f32::from(bounds.size.height))
                                .max(1.0);
                            let mut pen = VectorPen::new(ox, oy, scale);
                            match self.source {
                                IconSource::Builtin(kind) => draw_icon_kind(&mut pen, kind),
                                IconSource::PlayPause(t) => draw_play_pause(&mut pen, t),
                                _ => unreachable!(),
                            }
                            pen.finish(window, color);
                        },
                    )
                    .size_full(),
                )
                .into_any_element();
        }

        let polygons = self.source.owned_polygons();
        div()
            .w(px(size))
            .h(px(size))
            .flex_none()
            .child(
                canvas(
                    move |bounds, _, _| bounds,
                    move |_outer, bounds, window, _| {
                        let ox = f32::from(bounds.origin.x);
                        let oy = f32::from(bounds.origin.y);
                        let scale = f32::from(bounds.size.width).min(f32::from(bounds.size.height));
                        let mut path = PathBuilder::fill();
                        for polygon in &polygons {
                            let points: Vec<_> = polygon
                                .iter()
                                .map(|&[x, y]| point(px(ox + x * scale), px(oy + y * scale)))
                                .collect();
                            path.add_polygon(&points, true);
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, color);
                        }
                    },
                )
                .size_full(),
            )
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
        assert_eq!(source.owned_polygons().len(), 1);
        assert_eq!(source.owned_polygons()[0].len(), 3);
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
        assert!(source.owned_polygons().is_empty());
        assert!(matches!(source, IconSource::Svg(_)));
    }
}
