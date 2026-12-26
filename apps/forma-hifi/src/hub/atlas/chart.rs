use super::*;
use gpui::{Bounds, PathBuilder, Pixels, point, size};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct View {
    pub center: Pt,
    pub zoom: f32,
}
impl Default for View {
    fn default() -> Self {
        Self {
            center: [0.5; 2],
            zoom: 1.,
        }
    }
}
impl View {
    pub fn new(center: Pt, z: f32) -> Self {
        let zoom = z.clamp(1., 512.);
        let pad = 0.5 / zoom;
        Self {
            center: center.map(|v| v.clamp(pad, 1. - pad)),
            zoom,
        }
    }
    pub(super) fn pixel(self, p: Pt, dims: Pt) -> Pt {
        std::array::from_fn(|k| dims[k] * (0.5 + (p[k] - self.center[k]) * self.zoom))
    }
    pub(super) fn coord(self, xy: Pt, dims: Pt) -> Pt {
        std::array::from_fn(|k| self.center[k] + (xy[k] / dims[k] - 0.5) / self.zoom)
    }
    pub(super) fn zoom_at(self, by: f32, at: Pt, dims: Pt) -> Self {
        let p = self.coord(at, dims);
        let z = (self.zoom * by).clamp(1., 512.);
        Self::new(
            std::array::from_fn(|k| p[k] + (self.center[k] - p[k]) * self.zoom / z),
            z,
        )
    }
    fn pan(self, start: Pt, end: Pt, dims: Pt) -> Self {
        Self::new(
            std::array::from_fn(|k| self.center[k] + (start[k] - end[k]) / (self.zoom * dims[k])),
            self.zoom,
        )
    }
}
#[derive(Clone, Copy)]
pub(super) struct Drag {
    start: Pt,
    end: Pt,
    view: View,
    add: bool,
    box_mode: bool,
    locator: Option<[f32; 4]>,
}
impl Drag {
    fn moved(self) -> bool {
        (self.end[0] - self.start[0]).hypot(self.end[1] - self.start[1]) > 4.
    }
    fn rect(self) -> [f32; 4] {
        let [x, y] = self.start;
        let [u, v] = self.end;
        [x.min(u), y.min(v), (x - u).abs(), (y - v).abs()]
    }
}
fn inside([x, y, w, h]: [f32; 4], p: Pt) -> bool {
    (x..=x + w).contains(&p[0]) && (y..=y + h).contains(&p[1])
}

#[derive(Clone, Copy)]
enum Hit {
    Land(usize),
    Song(usize),
    Pack(usize, usize),
}
type Hits = Vec<([f32; 4], Hit)>;

impl Atlas {
    pub(super) fn region(&self) -> Option<usize> {
        if self.view.zoom < 1.52 {
            return None;
        }
        let sheet = self.sheet.as_ref()?;
        if let Some(k) = sheet.coast.at(self.view.center) {
            return Some(k);
        }
        let terrain = &sheet.world;
        terrain
            .regions
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                (0..2).all(|axis| {
                    (r.center[axis] - self.view.center[axis]).abs()
                        < r.axes[axis] + 0.5 / self.view.zoom
                })
            })
            .min_by(|(_, a), (_, b)| {
                let delta = |r: &world::Region| {
                    ((r.center[0] - self.view.center[0]) * 2.2).powi(2)
                        + (r.center[1] - self.view.center[1]).powi(2)
                };
                delta(a).total_cmp(&delta(b))
            })
            .map(|(i, _)| i)
    }
    fn hit(&self, at: Pt, dims: Pt, hits: &Hits) -> Option<Hit> {
        if let Some((_, hit)) = hits.iter().rev().find(|(b, _)| inside(*b, at)) {
            return Some(*hit);
        }
        self.sheet
            .as_ref()?
            .coast
            .at(self.view.coord(at, dims))
            .map(Hit::Land)
    }
    fn finish_selection(&mut self, d: Drag, dims: Pt) {
        if !d.add {
            self.choice.clear();
        }
        let Some(map) = &self.sheet else {
            return;
        };
        let prior: BTreeSet<_> = self.choice.iter().copied().collect();
        for r in &map.world.regions {
            for &i in &r.members {
                let loc = d.view.pixel(map.world.locate(i).unwrap().1, dims);
                if inside([0., 0., dims[0], dims[1]], loc)
                    && inside(d.rect(), loc)
                    && !prior.contains(&i)
                {
                    self.choice.push(i);
                }
            }
        }
        self.select_box = false;
    }
}

fn draw_passages(
    win: &mut Window,
    b: Bounds<Pixels>,
    map: &Sheet,
    view: View,
    dims: Pt,
    day: bool,
) {
    if view.zoom >= 1.52 {
        return;
    }
    let mut path = PathBuilder::stroke(px(1.05));
    let origin = b.origin;
    for pair in map.world.regions.windows(2) {
        let [x, y] = view.pixel(pair[0].center, dims);
        let [a, c] = view.pixel(pair[1].center, dims);
        let arc = |t: f32| {
            let bow = 0.50 * t * (1. - t);
            point(
                origin.x + px(x + (a - x) * t + (c - y) * bow),
                origin.y + px(y + (c - y) * t - (a - x) * bow),
            )
        };
        let length = (a - x).hypot(c - y);
        let n = (length / 8.).max(1.) as usize;
        for i in 0..n {
            let p = i as f32 / n as f32;
            if (0.22..0.78).contains(&p) {
                path.move_to(arc(p));
                path.line_to(arc(p + 0.49 / n as f32));
            }
        }
    }
    if let Ok(line) = path.build() {
        win.paint_path(
            line,
            if day {
                rgba(0x224a52a0)
            } else {
                rgba(0xe7c888bf)
            },
        );
    }
}

// Quantize scale, not camera position. A pan doesn't move any cell in
// world space. Pack adjacent cells whose emblems would collide; never
// discard a song to make a marker fit.
#[derive(Clone, Copy)]
struct Pin {
    song: usize,
    pos: Pt,
    count: usize,
    highlighted: bool,
}

fn pins(
    world: &World,
    v: View,
    dims: Pt,
    hover: Option<usize>,
    current: Option<usize>,
    chosen: &BTreeSet<usize>,
    marquee: Option<[f32; 4]>,
) -> Vec<Pin> {
    let overview = v.zoom < 1.52;
    let compact = dims[1] < 210. || dims[0] < 680.;
    let diameter = if overview {
        14.
    } else if compact {
        26.
    } else {
        36.
    };
    let level = (v.zoom.log2() * 2.).floor() * 0.5;
    let step = 2_f32.powf(level);
    let mut result: Vec<Pin> = Vec::new();
    // Keep cell coordinates fixed in the world, but store only visible bins.
    // step <= zoom, so a viewport plus two guard cells per side is sufficient.
    let corner = v.coord([0., 0.], dims);
    let origin: [i32; 2] =
        std::array::from_fn(|j| (corner[j] * dims[j] * step / diameter).floor() as i32 - 2);
    let stride = (dims[0] / diameter).ceil() as usize + 6;
    let rows = (dims[1] / diameter).ceil() as usize + 6;
    let mut cells = vec![usize::MAX; stride * rows];
    for r in &world.regions {
        cells.fill(usize::MAX);
        for &song in &r.members {
            let coord = world.locate(song).unwrap().1;
            let pos = v.pixel(coord, dims);
            if !inside([0., 0., dims[0], dims[1]], pos) {
                continue;
            }
            let hot = Some(song) == hover
                || Some(song) == current
                || chosen.contains(&song)
                || marquee.is_some_and(|rect| inside(rect, pos));
            let cell = |j: usize| (coord[j] * dims[j] * step / diameter) as i32;
            let x = (cell(0) - origin[0]) as usize;
            let y = (cell(1) - origin[1]) as usize;
            let index = y * stride + x;
            // Resolve boundary conflicts with the eight neighbouring cells.
            // The first site is a stable, real song, also the zoom target.
            let at = (cells[index] != usize::MAX)
                .then_some(cells[index])
                .or_else(|| {
                    for u in x - 1..=x + 1 {
                        for v in y - 1..=y + 1 {
                            let k = cells[v * stride + u];
                            if k != usize::MAX {
                                let p = result[k].pos;
                                if (p[0] - pos[0]).abs() < diameter
                                    && (p[1] - pos[1]).abs() < diameter
                                {
                                    return Some(k);
                                }
                            }
                        }
                    }
                    None
                });
            if let Some(k) = at {
                let p = &mut result[k];
                p.count += 1;
                p.highlighted |= hot;
            } else {
                cells[index] = result.len();
                result.push(Pin {
                    song,
                    pos,
                    count: 1,
                    highlighted: hot,
                });
            }
        }
    }
    result
}

// A second, small view of the same world. It uses the very same projection
// as the main canvas, including when the window or drawer is resized.
pub(super) fn locator(dims: Pt, zoom: f32) -> Option<[f32; 4]> {
    let [w, h] = dims;
    (zoom >= 1.52 && w >= 620. && h >= 220.).then(|| {
        let width = (w * 0.16).clamp(114., 162.);
        [w - width - 13., 13., width, width * 0.43]
    })
}
fn jump_target([x, y, w, h]: [f32; 4], at: Pt, zoom: f32) -> View {
    View::new([(at[0] - x) / w, (at[1] - y) / h], zoom)
}
fn draw_locator(
    win: &mut Window,
    b: Bounds<Pixels>,
    rect: [f32; 4],
    sheet: &Sheet,
    v: View,
    day: bool,
    #[cfg(windows)] gpu: &Rc<native::Renderer>,
) {
    let [x, y, w, h] = rect;
    let area = Bounds::new(
        point(b.origin.x + px(x), b.origin.y + px(y)),
        size(px(w), px(h)),
    );
    win.paint_drop_shadows(
        area,
        gpui::Corners::all(px(7.)),
        &[BoxShadow::new(px(0.), px(2.), rgba(0x07142067).into()).blur_radius(px(9.))],
    );
    if let Some((img, _)) = &sheet.print {
        let _ = paint_squircle_image(win, area, area, 7., CONTINUOUS_RECT_SMOOTHNESS, img.clone());
    } else {
        #[cfg(windows)]
        gpu.paint(
            win,
            area,
            sheet,
            View::default(),
            [if day { 1. } else { 0. }, -1., 0., -1.],
            7.,
            [0.; 8],
        );
    }
    win.paint_quad(gpui::outline(area, rgba(0xffffffad), Default::default()).corner_radii(px(7.)));
    let sw = (w / v.zoom).max(4.);
    let sh = (h / v.zoom).max(4.);
    let visible = Bounds::new(
        point(
            area.origin.x + px((v.center[0] * w - sw * 0.5).clamp(0., w - sw)),
            area.origin.y + px((v.center[1] * h - sh * 0.5).clamp(0., h - sh)),
        ),
        size(px(sw), px(sh)),
    );
    win.paint_quad(gpui::fill(visible, rgba(0xffffff26)));
    win.paint_quad(
        gpui::outline(
            visible,
            rgb(if day { 0x103343 } else { 0xffedb2 }),
            Default::default(),
        )
        .corner_radii(px(2.)),
    );
}

fn playback_ring(win: &mut Window, b: Bounds<Pixels>, [x, y]: Pt, radius: f32, progress: f32) {
    let r = radius + 5.;
    let disc = Bounds::new(
        point(b.origin.x + px(x - r), b.origin.y + px(y - r)),
        size(px(r * 2.), px(r * 2.)),
    );
    win.paint_quad(gpui::outline(disc, rgba(0x0b263579), Default::default()).corner_radii(px(r)));
    let mut ring = PathBuilder::stroke(px(2.25));
    let n = (progress * 84.).ceil().max(1.) as usize;
    for j in 0..=n {
        let (s, c) = (std::f32::consts::TAU * progress * j as f32 / n as f32).sin_cos();
        let p = point(b.origin.x + px(x + r * s), b.origin.y + px(y - r * c));
        if j == 0 {
            ring.move_to(p);
        } else {
            ring.line_to(p);
        }
    }
    if let Ok(path) = ring.build() {
        win.paint_path(path, rgb(0xffda86));
    }
}

fn map_pin(
    w: &mut Window,
    b: Bounds<Pixels>,
    pos: Pt,
    r: f32,
    hot: bool,
    light: bool,
    cover: Option<std::sync::Arc<gpui::RenderImage>>,
) {
    let [x, y] = pos;
    let bounds = |r: f32| {
        Bounds::new(
            point(b.origin.x + px(x - r), b.origin.y + px(y - r)),
            size(px(r * 2.), px(r * 2.)),
        )
    };
    let color = if hot {
        0xffba63
    } else if light {
        0x193e49
    } else {
        0xffebbe
    };
    let disk = |win: &mut Window, r: f32, col: u32| {
        win.paint_quad(gpui::fill(bounds(r), rgb(col)).corner_radii(px(r)));
    };
    if r > 5. || hot {
        w.paint_drop_shadows(
            bounds(r),
            gpui::Corners::all(px(r)),
            &[BoxShadow::new(px(0.), px(1.5), rgba(0x02101a83).into()).blur_radius(px(6.))],
        );
    }
    if hot {
        disk(w, r + 3.2, 0xffc065);
    }
    disk(w, r + 1.1, if light { 0xfff8e3 } else { 0x102334 });
    disk(w, r, color);
    if let Some(image) = cover.filter(|im| im.frame_count() > 0) {
        let area = bounds(r - 0.6);
        let crop = gpui::ObjectFit::Cover.get_bounds(area, image.size(0));
        let _ = w.paint_image_with_corner_exponent(
            area,
            crop,
            gpui::Corners::all(px(r - 0.6)),
            2.,
            image,
        );
    } else if r > 5. {
        disk(w, r * 0.93, 0x172c37);
        disk(w, r * 0.78, 0x345059);
        disk(w, r * 0.73, 0x172c37);
        disk(w, r * 0.59, 0x39525b);
        disk(w, r * 0.53, 0x172c37);
        disk(w, r * 0.37, if hot { 0xffad5c } else { 0xf3cf90 });
        disk(w, r * 0.095, 0x23343e);
    }
}

impl AppState {
    fn release_atlas(
        &mut self,
        pos: gpui::Point<Pixels>,
        dims: Pt,
        hits: &Hits,
        outside: bool,
        cx: &mut Context<Self>,
    ) {
        let end = self.atlas.point(pos);
        let Some(mut d) = self.atlas.drag.take() else {
            return;
        };
        d.end = end;
        if let Some(rect) = d.locator {
            let target = jump_target(rect, end, d.view.zoom);
            if d.moved() {
                self.atlas.view = target;
                if target != d.view {
                    self.atlas.remember(d.view);
                }
            } else if !outside {
                self.atlas.view = d.view;
                self.atlas.fly(target);
            }
            cx.notify();
            return;
        }
        if d.moved() {
            if d.box_mode {
                self.atlas.finish_selection(d, dims);
            } else {
                self.atlas.view = d.view.pan(d.start, d.end, dims);
                if self.atlas.view != d.view {
                    self.atlas.remember(d.view);
                }
            }
        } else if !outside {
            match self.atlas.hit(end, dims, hits) {
                Some(Hit::Song(i)) => self.atlas_pick(i, d.add || d.box_mode, cx),
                Some(Hit::Land(k)) if d.add => {
                    if let Some(sheet) = &self.atlas.sheet {
                        let mut prior: BTreeSet<_> = self.atlas.choice.iter().copied().collect();
                        self.atlas.choice.extend(
                            sheet.world.regions[k]
                                .members
                                .iter()
                                .copied()
                                .filter(|&i| prior.insert(i)),
                        );
                    }
                }
                Some(Hit::Land(k)) => self.atlas.enter_region(k),
                Some(Hit::Pack(i, _)) => {
                    if let Some((_, p)) = self.atlas.sheet.as_ref().and_then(|s| s.world.locate(i))
                    {
                        self.atlas.fly(View::new(p, self.atlas.view.zoom * 2.4));
                    }
                }
                None => {
                    self.atlas.choice.clear();
                    self.atlas.select_box = false;
                }
            }
        }
        cx.notify();
    }

    pub(super) fn chart_layer(
        &self,
        atlas: &Atlas,
        dims: Pt,
        plane: layers::Plane,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let [w, h] = dims;
        let day = self.theme_light;
        let Some(sheet) = atlas.sheet.as_ref().cloned() else {
            let loading = atlas.working || self.sonic.busy();
            let filtered_empty = atlas.filters.scope.as_ref().is_some_and(|scope| scope.is_empty());
            return div()
                .w(px(w))
                .h(px(h))
                .flex()
                .flex_col()
                .gap(px(8.))
                .items_center()
                .justify_center()
                .rounded(px(15.))
                .bg(rgba(if day { 0xc3dadd88 } else { 0x0c223bbc }))
                .text_color(rgb(self.palette().text))
                .child(if filtered_empty {
                    t("没有同时匹配这些标签的歌曲", "No tracks match these tags")
                } else if self.sonic.paused() && !loading {
                    t("已暂停 · 恢复分析以生成地图", "Paused · Resume analysis to build the map")
                } else if loading || self.scan_rx.is_some() {
                    t("正在绘制曲库地图…", "Mapping your library…")
                } else {
                    t("还没有可用的声音分析，请打开搜索曲库重试", "No analysis yet. Open Search to retry.")
                })
                .when(filtered_empty, |d| d.child(self.atlas_button(
                    "atlas:clear-empty", t("清空筛选", "Clear filters"), ButtonVariant::Tinted,
                    |s, _, _| s.atlas.clear_filters(), cx,
                )))
                .into_any_element();
        };
        #[cfg(test)]
        atlas.dimensions.set(dims);
        let v = plane.camera(atlas.view, w);
        let compact = h < 210. || w < 680.;
        let overview = atlas.view.zoom < 1.52;
        let mut hits = Hits::new();
        let mut labels = Vec::<AnyElement>::new();
        let mut dots = Vec::new();
        let mut occupied = Vec::<[f32; 4]>::new();
        let map = &sheet.world;
        let vocabulary = atlas.cloud.as_ref().map(|c| c.tags()).or(atlas.filters.index.as_deref());
        let ink = if day { 0x102b32 } else { 0xfff7d9 };
        let current = self.layer_current(atlas);
        let chosen: BTreeSet<_> = atlas.choice.iter().copied().collect();
        let marquee = atlas.drag
            .filter(|d| d.moved() && d.box_mode)
            .map(Drag::rect);
        let hover = atlas.motion.hover();
        let spotlight = atlas.spotlight();
        let zoom_mix = if self.reduced {
            if overview { 0. } else { 1. }
        } else {
            smooth_progress(atlas.view.zoom, 1.28, 1.77)
        };
        let paper = self.atlas.motion.ink.value();
        let drawn = if self.reduced {
            1.
        } else {
            smooth_progress(paper, 0.18, 0.96)
        };
        let mut regions = Vec::new();
        if zoom_mix < 1. {
            // A word belongs to the island only if all of it fits. Use the
            // same font as the caption, including localized fallback glyphs.
            let mut caption_font = gpui::TextStyle::default().font();
            caption_font.weight = FontWeight::SEMIBOLD;
            let mut measure = cx.text_system().line_wrapper(caption_font, px(12.));
            let brush = crate::lyrics_page::display_family(
                cx.text_system(),
                crate::lyrics_page::LyricStyle::Monet,
            )
            .unwrap_or("Microsoft YaHei UI");
            for (k, r) in map.regions.iter().enumerate() {
                let [x, y] = v.pixel(r.center, dims);
                let width =
                    (r.axes[0] * w * v.zoom * 1.94).clamp(if compact { 66. } else { 94. }, 208.);
                if x < -width || x > w + width || y < -86. || y > h + 86. {
                    continue;
                }
                let hot = hover[k];
                let show_art = !compact && w > 705. && h > 245. && r.axes[1] * h * v.zoom > 52.;
                let mut fits = |text: &str| {
                    measure
                        .should_truncate_line(text, px(width - 5.), "", gpui::TruncateFrom::End)
                        .is_none()
                };
                let mut traits = String::new();
                if show_art && h >= 330. && width >= 108.
                    && let Some(index) = vocabulary
                    && let Some(terms) = sheet.captions.get(k)
                {
                    for id in terms {
                        let Some(tag) = index.tags.get(*id) else { continue };
                        if tag.label() == atlas.names.title(r) { continue; }
                        let keep = traits.len();
                        if keep > 0 { traits.push_str("  "); }
                        traits.push('#');
                        traits.push_str(tag.label());
                        if !fits(&traits) {
                            traits.truncate(keep);
                        } else if keep > 0 || width < 150. {
                            break;
                        }
                    }
                }
                let third_line = !traits.is_empty();
                let height = if show_art {
                    if third_line { 113. } else { 94. }
                } else if compact {
                    40.
                } else {
                    57.
                };
                let rect = [x - width * 0.5, y - height * 0.5, width, height];
                if overview {
                    occupied.push(rect);
                    hits.push((rect, Hit::Land(k)));
                }
                let editing = atlas.naming.as_ref().filter(|edit| edit.index == k);
                let name = editing
                    .and_then(|edit| {
                        let value = edit.input.read(cx).value().trim();
                        (!value.is_empty() && value.len() <= 256).then_some(value)
                    })
                    .unwrap_or_else(|| atlas.names.title(r));
                let latin = name.is_ascii();
                let face = if atlas.filters.tagged {
                    "Microsoft YaHei UI"
                } else if latin && cfg!(windows) {
                    "Segoe Script"
                } else {
                    brush
                };
                let scale = if compact {
                    17_f32
                } else if w > 1250. {
                    27.
                } else {
                    24.
                };
                let playing = current.filter(|&i| map.locate(i).is_some_and(|(g, _)| g == k));
                let prefix = if !show_art && playing.is_some() { 1. } else { 0. };
                let units = name
                    .chars()
                    .map(|c| if c.is_ascii() { 0.67 } else { 1. })
                    .sum::<f32>();
                let size =
                    scale
                        .min((width - 5.) / (units + prefix).max(1.))
                        .max(if compact && latin { 10. } else if compact || latin { 12. } else { 15. });
                let count = r.members.len();
                let picked = if chosen.is_empty() {
                    0
                } else {
                    r.members.iter().filter(|i| chosen.contains(i)).count()
                };
                let tracks = crate::i18n::tracks(count);
                let description = if picked > 0 {
                    let selected = crate::ui_format!("已选 {picked} / {count}", "{picked} / {count} selected");
                    if fits(&selected) { selected } else { format!("✓ {picked}/{count}") }
                } else if let Some(bpm) = r.bpm.filter(|_| !compact) {
                    let tempo = format!("{tracks}  ·  {bpm} BPM");
                    if fits(&tempo) { tempo } else { tracks }
                } else {
                    tracks
                };
                let reveal = if self.reduced {
                    1.
                } else {
                    smooth_progress(paper, 0.10 + 0.028 * k as f32, 0.80 + 0.025 * k as f32)
                };
                let handoff = smooth_progress(plane.ink, 0.025 * k as f32, 0.84 + 0.02 * k as f32);
                let rise = 9. * (1. - reveal) - 3.0 * hot - 8. * zoom_mix
                    + 5. * (1. - handoff);
                let plate = div()
                    .absolute()
                    .left(px(rect[0]))
                    .top(px(rect[1] + rise))
                    .w(px(width))
                    .h(px(height))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .gap(px(if compact { 0. } else { 1. }))
                    .opacity((1. - zoom_mix) * reveal * handoff)
                    .text_color(rgb(ink))
                    .when(show_art, |d| {
                        // Foreground sleeve follows the hovered search result or playing
                        // track. Keep a bounded number of cover requests per region.
                        let lead = spotlight
                            .filter(|&id| map.locate(id).is_some_and(|p| p.0 == k))
                            .or(playing)
                            .unwrap_or(r.members[0]);
                        let mut covers = Vec::new();
                        let mut ids: Vec<usize> = Vec::new();
                        for i in std::iter::once(lead).chain(r.members.iter().copied().take(7)) {
                            if ids.contains(&i)
                                || ids.iter().any(|&j|self.layer_same_sleeve(atlas, i, j))
                            {
                                continue;
                            }
                            ids.push(i);
                            let cover = self.layer_cover(atlas, i);
                            if i == lead || cover.is_some() {
                                covers.push(cover);
                            }
                            if covers.len() == 3 {
                                break;
                            }
                        }
                        if playing.is_none()
                            && spotlight.is_none()
                            && covers.len() > 1
                            && covers[0].is_none()
                        {
                            covers.remove(0);
                        }
                        let active = playing == Some(lead);
                        d.child(
                            canvas(
                                |_, _, _| (),
                                move |b, _, win, _| {
                                    let span = f32::from(b.size.width) * 0.5;
                                    let n = covers.len();
                                    for (j, image) in covers.into_iter().enumerate().rev() {
                                        let t = if j == 0 {
                                            0.
                                        } else if j == 1 {
                                            -1.
                                        } else {
                                            1.
                                        };
                                        let side = if n == 2 {
                                            if j == 0 { 0.5 } else { -0.5 }
                                        } else {
                                            t
                                        };
                                        let offset = side * (19. + hot * 4. + zoom_mix * 16.);
                                        let r = if j == 0 { 16.5 + hot * 2. } else { 12.6 + hot };
                                        map_pin(
                                            win,
                                            b,
                                            [span + offset, 20. + t.abs() * 2. - hot * 2.],
                                            r,
                                            active && j == 0,
                                            day,
                                            image,
                                        );
                                    }
                                },
                            )
                            .w_full()
                            .h(px(41.))
                            .flex_none(),
                        )
                    })
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .font_family(face)
                            .font_weight(if latin {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_size(px(size))
                            .line_height(px(size + 5.))
                            .truncate()
                            .child(if playing.is_some() && !show_art {
                                format!("♪ {name}")
                            } else {
                                name.to_owned()
                            }),
                    )
                    .when(third_line, |d| d.child(
                        div().max_w_full().truncate().text_size(px(12.))
                            .line_height(px(16.)).font_weight(FontWeight::SEMIBOLD)
                            .text_color(color_alpha(ink, 224)).child(traits)
                    ))
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(if compact { 10.5 } else { 11.5 }))
                            .line_height(px(if compact { 15. } else { 17. }))
                            .font_weight(FontWeight::MEDIUM)
                            .child(description),
                    );
                regions.push(plate.into_any_element());
            }
        }
        let inset = locator(dims, v.zoom).filter(|_| !atlas.select_box && marquee.is_none());
        if let Some(rect) = inset {
            occupied.push(rect);
        }
        let selection_count = marquee.map(|rect| {
            let additive = atlas.drag.is_some_and(|d| d.add);
            let inside_count = map
                .points
                .iter()
                .enumerate()
                .filter(|(song, pt)| {
                    if additive && chosen.contains(song) {
                        return false;
                    }
                    pt.is_some_and(|(_, xy)| {
                        let p = v.pixel(xy, dims);
                        inside([0., 0., w, h], p) && inside(rect, p)
                    })
                })
                .count();
            inside_count + if additive { chosen.len() } else { 0 }
        });
        let mut points = pins(map, v, dims, spotlight, current, &chosen, marquee);
        points.sort_by_key(|p| {
            if spotlight == Some(p.song) {
                0
            } else if p.highlighted {
                1
            } else {
                2
            }
        });
        let rich = !overview && !compact && points.len() <= 16;
        let mut taken = Vec::new();
        let mut nodes = Vec::<[f32; 4]>::new();
        let mut sleeves = 0;
        for pin in &points {
            let [x, y] = pin.pos;
            if overview && occupied.iter().any(|&rect| inside(rect, pin.pos)) {
                continue;
            }
            let i = pin.song;
            let hot = pin.highlighted || atlas.pack.is_some_and(|(song, _)| song == i);
            let pack = pin.count > 1;
            let r = if overview {
                if hot { 4.2 } else { 2.7 }
            } else if rich && !pack {
                17.
            } else if compact {
                9.
            } else {
                13.5
            };
            let frame = [x - r - 3., y - r - 3., r * 2. + 6., r * 2. + 6.];
            if inset.is_some_and(|rect| overlap(rect, frame)) {
                continue;
            }
            nodes.push(frame);
            let art = if !overview && !pack && sleeves < 26 {
                sleeves += 1;
                self.layer_cover(atlas, i)
            } else {
                None
            };
            let lift = atlas.motion.lift(i);
            let radius = if overview {
                r
            } else {
                2.7 + (r - 2.7) * zoom_mix + lift * 2.25
            };
            dots.push((pin.pos, radius, hot, art, pack, Some(i) == current));
            if overview {
                continue;
            }
            let action = if pack {
                Hit::Pack(i, pin.count)
            } else {
                Hit::Song(i)
            };
            hits.push((frame, action));
            if pack {
                labels.push(
                    div()
                        .absolute()
                        .left(px(x - r))
                        .top(px(y - r))
                        .size(px(r * 2.))
                        .opacity(zoom_mix * plane.ink)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(0xfff8e9))
                        .text_size(px(if compact { 9. } else { 11. }))
                        .child(if pin.count > 999 {
                            format!("{:.1}k", pin.count as f32 / 1000.)
                        } else {
                            pin.count.to_string()
                        })
                        .into_any_element(),
                );
            } else {
                taken.push((i, x, y, r));
            }
        }
        for (i, x, y, r) in taken {
            let Some(song)=self.layer_label(atlas, i) else {continue;};
            let title = song.title;
            let subtitle = if let Some(tags) = vocabulary && !tags.row(i).is_empty() {
                format!("{} · {}", tags.labels(i, 2), song.artist)
            } else if !song.artist.trim().is_empty()
                && !song.album.trim().is_empty()
                && song.artist != song.album
            {
                format!("{} · {}", song.artist, song.album)
            } else if !song.artist.trim().is_empty() {
                song.artist.to_owned()
            } else {
                song.album.clone()
            };
            let card = rich && !subtitle.is_empty();
            let wid = (title
                .chars()
                .map(|c| if c.is_ascii() { 7.2 } else { 13. })
                .sum::<f32>()
                + 19.)
                .clamp(
                    if card {
                        (subtitle
                            .chars()
                            .map(|c| if c.is_ascii() { 5.9 } else { 10.8 })
                            .sum::<f32>()
                            + 24.)
                            .clamp(98., 165.)
                    } else {
                        43.
                    },
                    165.,
                );
            let ht = if card { 42. } else { 24. };
            let side = r + 8.;
            let Some(rect) = [
                [x + side, y - ht * 0.5, wid, ht],
                [x - side - wid, y - ht * 0.5, wid, ht],
                [x - wid * 0.5, y + side, wid, ht],
                [x - wid * 0.5, y - side - ht, wid, ht],
            ]
            .into_iter()
            .find(|&rect| {
                rect[0] > 1.
                    && rect[1] > 1.
                    && rect[0] + wid < w - 1.
                    && rect[1] + ht < h - 1.
                    && !nodes.iter().chain(&occupied).any(|&n| overlap(n, rect))
            }) else {
                continue;
            };
            occupied.push(rect);
            hits.push((rect, Hit::Song(i)));
            let hot = spotlight == Some(i) || chosen.contains(&i) || current == Some(i);
            let label_ink = if hot { 0x1a2a30 } else { ink };
            labels.push(
                div()
                    .absolute()
                    .left(px(rect[0]))
                    .top(px(
                        rect[1] + (1. - zoom_mix) * 6. - atlas.motion.lift(i) * 2.
                    ))
                    .opacity(zoom_mix * plane.ink)
                    .w(px(wid))
                    .h(px(ht))
                    .rounded(px(if card { 10. } else { 6. }))
                    .bg(rgba(if hot {
                        0xffda98f8
                    } else if day {
                        0xfffbebed
                    } else {
                        0x0b1b27df
                    }))
                    .px(px(if card { 10. } else { 7. }))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .text_color(rgb(label_ink))
                    .child(
                        div()
                            .w_full()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(px(17.))
                            .truncate()
                            .child(title.clone()),
                    )
                    .when(card, |d| {
                        d.child(
                            div()
                                .w_full()
                                .truncate()
                                .line_height(px(14.))
                                .text_color(color_alpha(label_ink, 185))
                                .text_size(px(10.5))
                                .child(subtitle),
                        )
                    })
                    .into_any_element(),
            );
        }
        let hits = Rc::new(hits);
        let moving = plane.interactive && atlas.flight.is_some();
        let progress = if self.snap.duration > 0. && self.snapshot_matches_track(&self.snap) {
            Some((self.snap.position / self.snap.duration).clamp(0., 1.) as f32)
        } else {
            None
        };
        #[cfg(windows)]
        let gpu = atlas.gpu.clone();
        #[cfg(windows)]
        let detail = {
            let live = current
                .filter(|_| !self.reduced && self.snap.playing)
                .and_then(|i| map.locate(i))
                .map(|(k, _)| k);
            [
                if day { 1. } else { 0. },
                zoom_mix,
                self.snap.position as f32,
                live.map_or(-1., |i| i as f32),
            ]
        };
        let origin = atlas.origin.clone();
        let mouse = hits.clone();
        let up = hits.clone();
        let rename = hits.clone();
        div()
            .id(if plane.interactive { "atlas:land" } else if atlas.cloud.is_some() {
                "atlas:online-paper"
            } else {
                "atlas:local-paper"
            })
            .opacity(drawn)
            .relative()
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .flex_none()
            .when(plane.interactive, |d| d.cursor(
                if self.atlas.select_box || self.atlas.drag.is_some_and(|d| d.box_mode) {
                    gpui::CursorStyle::Crosshair
                } else if self.atlas.drag.is_some() {
                    gpui::CursorStyle::ClosedHand
                } else if self.atlas.over.is_some()
                    || self.atlas.hover.is_some()
                    || self.atlas.pack.is_some()
                {
                    gpui::CursorStyle::PointingHand
                } else if v.zoom > 1. {
                    gpui::CursorStyle::OpenHand
                } else {
                    gpui::CursorStyle::Arrow
                },
            )
            .on_scroll(cx.listener(move |s, e: &ScrollEvent, _, cx| {
                s.atlas_wheel(e, Some(dims), cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, window, cx| {
                    let at = s.atlas.point(e.position);
                    if inset.is_some_and(|rect| inside(rect, at)) {
                        return;
                    }
                    let k = match s.atlas.hit(at, dims, &rename) {
                        Some(Hit::Land(k)) => Some(k),
                        Some(Hit::Song(i) | Hit::Pack(i, _)) => s
                            .atlas
                            .sheet
                            .as_ref()
                            .and_then(|p| p.world.locate(i))
                            .map(|(k, _)| k),
                        None => None,
                    };
                    if let Some(k) = k {
                        cx.stop_propagation();
                        s.name_district(k, window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    s.hub_focus.focus(window, cx);
                    let start = s.atlas.point(e.position);
                    let locator = inset.filter(|&r| {
                        inside(r, start) && !e.modifiers.shift && !e.modifiers.control
                    });
                    s.atlas.flight = None;
                    s.atlas.drag = Some(Drag {
                        locator,
                        start,
                        end: start,
                        view: s.atlas.view,
                        add: e.modifiers.control,
                        box_mode: s.atlas.select_box || e.modifiers.shift || e.modifiers.control,
                    });
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                let at = s.atlas.point(e.position);
                if e.dragging()
                    && let Some(d) = s.atlas.drag.as_mut()
                {
                    d.end = at;
                    if d.moved() && !d.box_mode {
                        s.atlas.view = match d.locator {
                            Some(rect) => jump_target(rect, at, d.view.zoom),
                            None => d.view.pan(d.start, at, dims),
                        };
                    }
                    s.atlas.hover = None;
                    s.atlas.over = None;
                    s.atlas.pack = None;
                    cx.notify();
                    return;
                }
                let (song, land, pack) = match s.atlas.hit(at, dims, &mouse) {
                    _ if inset.is_some_and(|rect| inside(rect, at)) => (None, None, None),
                    Some(Hit::Song(i)) => (Some(i), None, None),
                    Some(Hit::Land(i)) => (None, Some(i), None),
                    Some(Hit::Pack(i, count)) => (None, None, Some((i, count))),
                    _ => (None, None, None),
                };
                if (song, land, pack) != (s.atlas.hover, s.atlas.over, s.atlas.pack) {
                    s.atlas.hover = song;
                    s.atlas.over = land;
                    s.atlas.pack = pack;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|s, inside: &bool, _, cx| {
                if !*inside {
                    s.atlas.hover = None;
                    s.atlas.over = None;
                    s.atlas.pack = None;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                    s.release_atlas(e.position, dims, &up, false, cx)
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                    s.release_atlas(e.position, dims, &hits, true, cx)
                }),
            ))
            .child(
                {
                    let sheet = sheet.clone();
                    #[cfg(windows)]
                    let gpu = gpu.clone();
                    canvas(
                    move |b, _, _| origin.set([b.origin.x.into(), b.origin.y.into()]),
                    move |b, _, win, _| {
                        if let Some((img, _)) = &sheet.print {
                            let [u, t] = v.pixel([0., 0.], dims);
                            let crop = Bounds::new(
                                point(b.origin.x + px(u), b.origin.y + px(t)),
                                size(px(w * v.zoom), px(h * v.zoom)),
                            );
                            let _ = paint_squircle_image(
                                win,
                                b,
                                crop,
                                14.,
                                CONTINUOUS_RECT_SMOOTHNESS,
                                img.clone(),
                            );
                        } else {
                            #[cfg(windows)]
                            gpu.paint(win, b, &sheet, v, detail, 16., hover);
                        }
                        draw_passages(win, b, &sheet, v, dims, day);
                    },
                    )
                    .absolute()
                    .inset_0()
                },
            )
            .child(
                div().absolute().inset_0().opacity(plane.ink).child(canvas(
                    |_, _, _| (),
                    move |b, _, win, _| {
                        for (pos, r, hot, art, pack, active) in dots {
                            if pack && !overview {
                                let area = Bounds::new(
                                    point(b.origin.x + px(pos[0] - r), b.origin.y + px(pos[1] - r)),
                                    size(px(r * 2.), px(r * 2.)),
                                );
                                win.paint_quad(
                                    gpui::fill(
                                        area,
                                        rgba(if hot { 0x925829ff } else { 0x0b2336d9 }),
                                    )
                                    .corner_radii(px(r)),
                                );
                                win.paint_quad(
                                    gpui::outline(
                                        area,
                                        rgba(if hot { 0xffffbdff } else { 0xffffed9a }),
                                        Default::default(),
                                    )
                                    .corner_radii(px(r)),
                                );
                            } else {
                                map_pin(win, b, pos, r, hot, day, art);
                                if active
                                    && !overview
                                    && let Some(t) = progress
                                {
                                    playback_ring(win, b, pos, r, t.max(0.005));
                                }
                            }
                        }
                        if let Some(rect) = inset {
                            draw_locator(
                                win,
                                b,
                                rect,
                                &sheet,
                                v,
                                day,
                                #[cfg(windows)]
                                &gpu,
                            );
                        }
                        if moving {
                            win.request_animation_frame();
                        }
                    },
                )
                .absolute()
                .inset_0()),
            )
            .children(regions)
            .children(labels)
            .when_some(marquee, |d, [x, y, w, h]| {
                d.child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(w))
                        .h(px(h))
                        .bg(rgba(if day { 0x155d6c22 } else { 0xffe6a735 }))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(rgb(if day { 0x16616c } else { 0xffcd72 })),
                )
                .child(
                    div()
                        .absolute()
                        .left(px((x + w - 76.).clamp(4., (dims[0] - 81.).max(4.))))
                        .top(px((y + h + 5.).clamp(4., (dims[1] - 29.).max(4.))))
                        .h(px(24.))
                        .w(px(76.))
                        .rounded_full()
                        .bg(rgba(0x102733ec))
                        .text_size(px(12.))
                        .line_height(px(24.))
                        .text_color(rgb(0xfff7da))
                        .text_center()
                        .child(crate::i18n::tracks(selection_count.unwrap_or(0))),
                )
            })
            .into_any_element()
    }
}

fn overlap([x, y, w, h]: [f32; 4], [a, b, c, d]: [f32; 4]) -> bool {
    a < x + w + 3. && x < a + c + 3. && b < y + h + 3. && y < b + d + 3.
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(n: usize) -> World {
        World::build(
            (0..n)
                .map(|song| world::Entry {
                    song,
                    p: Profile {
                        energy: (song % 31) as f32 / 31.,
                        bass: (song % 17) as f32 / 17.,
                        ..Default::default()
                    },
                    genre: None,
                })
                .collect(),
        )
    }

    #[test]
    fn cursor_zoom_and_locator_use_world_coordinates() {
        let dims = [1000., 410.];
        let v = View::new([0.44, 0.58], 3.);
        let at = [277., 164.];
        let anchor = v.coord(at, dims);
        let zoomed = v.zoom_at(2.4, at, dims);
        for k in 0..2 {
            assert!((zoomed.pixel(anchor, dims)[k] - at[k]).abs() < 0.001);
        }
        let rect = locator(dims, zoomed.zoom).unwrap();
        let [x, y, w, h] = rect;
        let target = jump_target(rect, [x + 0.75 * w, y + 0.25 * h], zoomed.zoom);
        assert_eq!(target.zoom, zoomed.zoom);
        assert!((target.center[0] - 0.75).abs() < 1e-5 && (target.center[1] - 0.25).abs() < 1e-5);
        assert_eq!(v.zoom_at(0.01, at, dims), View::default());
        assert_eq!(locator(dims, 1.), None);
    }

    #[test]
    fn packed_markers_conserve_the_visible_library_at_every_scale() {
        let world = world(20_000);
        let chosen = BTreeSet::from([9]);
        let anchor = world.locate(9).unwrap().1;
        for dims in [[535., 149.], [1136., 410.]] {
            for zoom in [1., 2.8, 6., 32., 128.] {
                let v = View::new(anchor, zoom);
                let visible = world
                    .points
                    .iter()
                    .flatten()
                    .filter(|(_, p)| inside([0., 0., dims[0], dims[1]], v.pixel(*p, dims)))
                    .count();
                let markers = pins(&world, v, dims, None, None, &chosen, None);
                assert_eq!(markers.iter().map(|p| p.count).sum::<usize>(), visible);
                assert_eq!(markers.iter().filter(|p| p.highlighted).count(), 1);
                if zoom == 1. {
                    assert_eq!(visible, world.count);
                }
                if zoom == 128. {
                    assert!(markers.iter().any(|p| p.song == 9 && p.count == 1));
                }
            }
        }
    }

    #[test]
    fn reverse_marquee_includes_hidden_members_once_and_adds_without_duplicates() {
        let world = world(500);
        let sheet = Sheet {
            coast: terrain::Shore::new(&world),
            captions: vec![],
            world,
            print: None,
            revision: 1,
            tag_revision: 0,
            analyzed: 0,
            tagged: false,
        };
        let mut atlas = Atlas {
            sheet: Some(Rc::new(sheet)),
            ..Default::default()
        };
        let dims = [460., 180.];
        let mut d = Drag {
            start: dims,
            end: [0., 0.],
            view: atlas.view,
            add: false,
            box_mode: true,
            locator: None,
        };
        atlas.finish_selection(d, dims);
        assert_eq!(atlas.route().len(), 500);
        let sorted = atlas.route();
        d.add = true;
        atlas.finish_selection(d, dims);
        assert_eq!(atlas.route(), sorted);
        assert!(atlas.back());
        assert!(atlas.choice.is_empty());
    }
}
