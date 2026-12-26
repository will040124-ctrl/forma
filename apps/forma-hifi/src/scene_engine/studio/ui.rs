use forma_ui::ControlFeedback as _;
use super::*;
use crate::surface_preferences::SurfaceTarget;
use forma_ui::{
    Button, ButtonVariant as Face, FocusScope, GlassSheet, GlassTier, IconKind as Icon, IconSource, Tabs, TabsVariant,
    ReliefKind, ReliefMotion, TactileSlider,
};
use gpui::{ClickEvent, Div, FontWeight, Role, Stateful, Toggled, div, relative, rgb, rgba};
use serde_json::Value;

fn line() -> Div {
    div().w_full().flex().items_center().gap(px(6.)).flex_none()
}
fn label(s: impl Into<String>, color: u32, size: f32) -> Div {
    div()
        .min_w_0()
        .text_size(px(size))
        .text_color(rgb(color))
        .child(s.into())
}
fn clock(t: f64) -> String {
    let n = (t.max(0.) * 100.).round() as u64;
    format!("{:02}:{:02}.{:02}", n / 6000, n / 100 % 60, n % 100)
}
fn time(v: &Value) -> f64 {
    v["at"].as_f64().unwrap_or_default()
}

// Use the actual preview column for transport and track sizing. A 960 px
// two-column editor has less space here than a 900 px single-column one.
#[derive(Clone, Copy)]
struct Layout {
    pad: f32,
    gap: f32,
    inset: f32,
    width: f32,
    left: f32,
    right: f32,
    preview_height: f32,
    stacked: bool,
    short: bool,
}

impl Layout {
    fn new(width: f32, height: f32, has_sections: bool) -> Self {
        let stacked = width < 960.;
        let short = height < 620.;
        let pad = if stacked || short { 10. } else { 18. };
        let gap = if short { 10. } else { 16. };
        let inset = if short { 12. } else { 16. };
        let width = (width - 2. * pad).max(1.);
        let right = if stacked {
            width
        } else {
            (width * 0.32).clamp(362., 434.)
        };
        let left = if stacked { width } else { width - right - gap };
        // Reserve the header and the full timeline before sizing the native
        // preview. At very small heights both columns can still scroll.
        let body = height - 2. * pad - 48.;
        let timeline = if short { 182. } else { 207. } + if has_sections { 20. } else { 0. };
        let preview_height = if stacked {
            (body * 0.46).min(body - timeline).clamp(126., 396.)
        } else {
            (body - timeline).max(140.)
        };
        Self {
            pad,
            gap,
            inset,
            width,
            left,
            right,
            preview_height,
            stacked,
            short,
        }
    }

    fn narrow_header(self) -> bool {
        self.width < 750.
    }

    fn field_width(self) -> f32 {
        if crate::i18n::wide() { 110. } else { 78. }
    }
}

fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}

struct Controls<'a, 'b> {
    s: &'a AppState,
    cx: &'a mut Context<'b, AppState>,
    p: ControlPalette,
    pr: &'a Project,
    drag: &'a mut HashMap<&'static str, Rc<Cell<bool>>>,
    disabled: bool,
    layout: Layout,
}

impl Controls<'_, '_> {
    fn action(
        &self,
        id: &str,
        text: &str,
        icon: Option<Icon>,
        act: Act,
        face: Face,
        enabled: bool,
    ) -> Stateful<Div> {
        let mut button = Button::new(format!("studio:{id}").into(), text)
            .variant(face)
            .disabled(!enabled || self.disabled)
            .on_click(self.cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                if let Some(editor) = s.scenes.studio.as_ref()
                    && editor.discard
                    && matches!(act, Act::Keep | Act::Save)
                {
                    editor.focus.focus(w, cx);
                }
                s.studio_act(act, w, cx);
            }));
        if let Some(i) = icon {
            button = button.leading_icon(IconSource::builtin(i), 14.);
        }
        let shortcut = match act {
            Act::Edit(Op::Undo) => "Ctrl+Z",
            Act::Edit(Op::Redo) => "Ctrl+Y",
            Act::Save => "Ctrl+S",
            Act::Close => "Esc",
            _ => "",
        };
        if self.layout.width >= 1050. && !shortcut.is_empty() && id != "save-last" {
            button = button.badge(shortcut);
        }
        button
            .into_animated_element(self.p, self.s.metrics(), self.s.reduced)
            .aria_label(text.to_owned())
            .when(!shortcut.is_empty(), |el| el.aria_description(shortcut))
            .flex_none()
            .whitespace_nowrap()
            .px(px(if self.layout.short || self.layout.left < 620. {
                8.
            } else {
                10.
            }))
            .py(px(5.))
            .line_height(px(18.))
            .text_size(px(12.))
    }
    fn choices(
        &self,
        field: &'static str,
        selected: &str,
        options: &[(&'static str, &'static str)],
    ) -> AnyElement {
        let title = match field {
            "surface" => tr("场景", "Scene"),
            "floor" => tr("地面", "Ground"),
            "horizon" => tr("天际线", "Horizon"),
            "rig" => tr("构架", "Frame"),
            "material" => tr("表面材质", "Material"),
            "finish" => tr("笔迹", "Lettering"),
            "transition" => tr("入场转场", "Incoming transition"),
            "sync" => tr("跟随歌曲", "Follow song"),
            _ => tr("到下一帧", "To next key"),
        };
        let mut row = div()
            .id(format!("studio:options:{field}"))
            .role(Role::RadioGroup)
            .aria_label(title)
            .flex()
            .flex_wrap()
            .min_w_0()
            .gap(px(2.))
            .rounded(px(10.))
            .p(px(2.))
            .bg(rgba(self.p.elevation().well_bg));
        for &(id, text) in options {
            let active = selected == id;
            row = row.child(
                self.action(
                    &format!("{field}:{id}"),
                    text,
                    None,
                    Act::Edit(Op::Type(field, id)),
                    if active { Face::Tinted } else { Face::Ghost },
                    true,
                )
                .role(Role::RadioButton)
                .aria_toggled(toggled(active))
                .px(px(7.))
                .py(px(3.))
                .flex_grow_1(),
            );
        }
        if matches!(field, "surface" | "floor" | "horizon" | "rig") {
            return line()
                .child(self.field_label(title))
                .child(row.flex_1())
                .into_any_element();
        }
        if field == "material" {
            return div()
                .w_full()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(4.))
                .child(self.caption(title))
                .child(row.w_full())
                .into_any_element();
        }
        row.w_full().flex_none().into_any_element()
    }
    fn field_label(&self, text: &str) -> Div {
        label(text, self.p.glass_text_muted(), 12.)
            .w(px(self.layout.field_width()))
            .flex_none()
    }
    fn caption(&self, title: impl Into<String>) -> Div {
        label(title, self.p.text, 13.)
            .font_weight(FontWeight::SEMIBOLD)
            .pt(px(5.))
    }
    fn bar(
        &mut self,
        id: &'static str,
        name: &'static str,
        value: f32,
        lo: f32,
        hi: f32,
        step: f32,
    ) -> AnyElement {
        let key = format!("theme:{id}");
        let focus = self.s.focus.get(&key, self.cx);
        let drag = self.drag.entry(id).or_default().clone();
        let seek = id == "cursor";
        let slider = TactileSlider::new(
            key.into(),
            value,
            lo,
            hi.max(lo + 0.0001),
            &focus,
            drag,
            move |this: &mut AppState, x, w, cx| {
                let act = if seek {
                    Act::Seek(x as f64)
                } else {
                    Act::Edit(Op::Value(id, x as f64))
                };
                this.studio_act(act, w, cx);
            },
        )
        .disabled(self.disabled || lo >= hi)
        .label(name)
        .fill(true)
        .step(step)
        .reduced_motion(self.s.reduced);
        if seek {
            return slider
                .volume_fader()
                .into_element(self.p, self.s.metrics(), self.cx)
                .into_any_element();
        }
        let slider = slider.tactile().into_element(self.p, self.s.metrics(), self.cx);
        let number = if matches!(id, "at" | "fade") {
            format!("{value:.2} s")
        } else if step >= 1. {
            format!("{value:.0}")
        } else if step >= 0.1 {
            format!("{value:.1}")
        } else {
            format!("{value:.2}")
        };
        line()
            .child(self.field_label(name))
            .child(div().flex_1().min_w_0().child(slider))
            .child(
                label(number, self.p.text, 12.)
                    .font_family("Consolas")
                    .w(px(66.))
                    .text_right()
                    .flex_none(),
            )
            .into_any_element()
    }

    fn panel_heading(&mut self, page: Page) -> Div {
        let pages = [Page::Light, Page::Camera, Page::Surface, Page::Cut];
        let focus = self.s.focus.get("studio:tabs", self.cx);
        let mut metrics = self.s.metrics();
        metrics.body_size = 12.;
        let tabs = Tabs::new(
            "studio:tabs".into(),
            vec![
                tr("光照", "Light").into(),
                tr("镜头", "Camera").into(),
                tr("材质", "Surface").into(),
                tr("转场", "Cuts").into(),
            ],
            pages.iter().position(|p| *p == page).unwrap_or(0),
            &focus,
            move |state: &mut AppState, index, w, cx| {
                state.studio_act(Act::Page(pages[index]), w, cx)
            },
        )
        .variant(TabsVariant::Segmented)
        .reduced_motion(self.s.reduced)
        .into_element(self.p, metrics, self.cx)
        .w_full()
        .flex_none();
        let selected = line()
            .gap(px(8.))
            .child(
                div()
                    .w(px(3.))
                    .h(px(14.))
                    .rounded_full()
                    .bg(rgb(self.p.accent)),
            )
            .child(
                label(
                    format!("{} {:02}", tr("镜头", "Shot"), self.pr.shot() + 1),
                    self.p.text,
                    12.,
                )
                .font_weight(FontWeight::SEMIBOLD),
            )
            .child(label("/", self.p.text_muted, 12.))
            .child(
                label(
                    format!("{} {:02}", tr("关键帧", "Key"), self.pr.key() + 1),
                    self.p.text,
                    12.,
                )
                .flex_1(),
            )
            .child(
                label(clock(self.pr.key_time()), self.p.glass_text_muted(), 12.)
                    .font_family("Consolas")
                    .flex_none(),
            );
        div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(tabs)
            .child(selected)
    }

    fn inspector(&mut self, page: Page) -> Div {
        let pr = self.pr;
        let key = pr.key();
        let shot = pr.shot();
        let current = &pr.shots()[shot];
        let v = pr.selected();
        let glass = pr.theme.surface().glass();
        let mut rows = div()
            .flex()
            .flex_col()
            .gap(px(if self.layout.short { 3. } else { 6. }))
            .w_full()
            .flex_none();
        match page {
            Page::Light => {
                rows = rows
                    .child(self.bar("exposure", tr("曝光", "Exposure"), v.sun[3], 0.03, 4., 0.01))
                    .child(self.bar(
                        "warmth",
                        tr("冷暖", "Warmth"),
                        ((v.grade[0] - v.grade[2]) / 0.82).clamp(-1., 1.),
                        -1.,
                        1.,
                        0.01,
                    ))
                    .child(self.bar("sun_x", tr("光源横向", "Sun X"), v.sun[0], -1., 1., 0.01))
                    .child(self.bar("sun_y", tr("光源高度", "Sun Y"), v.sun[1], -1., 1., 0.01))
                    .child(self.bar(
                        "softness",
                        tr("半影", "Softness"),
                        v.optics[0],
                        0.2,
                        3.,
                        0.01,
                    ))
                    .child(self.bar(
                        "cloud",
                        if glass {
                            tr("凝雾", "Mist")
                        } else {
                            tr("云量", "Clouds")
                        },
                        v.weather[0],
                        0.,
                        1.,
                        0.01,
                    ))
                    .child(self.bar("wind", tr("风速", "Wind"), v.weather[1], 0., 4., 0.01))
                    .child(self.bar("fog", tr("雾密度", "Fog density"), v.fog[3], 0., 1., 0.01));
                if !glass {
                    rows =
                        rows.child(self.bar("dust", tr("尘埃", "Dust"), v.optics[3], 0., 3., 0.01));
                }
            }
            Page::Camera => {
                let reach = if v.is_space() { 16. } else { 3. };
                rows = rows
                    .child(self.bar("lens", tr("焦距", "Lens"), v.eye[3], 0.45, 2.5, 0.01))
                    .child(self.bar("eye_x", tr("横移", "Pan"), v.eye[0], -reach, reach, 0.01))
                    .child(self.bar(
                        "eye_y",
                        tr("高度", "Height"),
                        v.eye[1],
                        0.06,
                        reach + 2.,
                        0.01,
                    ))
                    .child(self.bar("eye_z", tr("推进", "Dolly"), v.eye[2], -24., 12., 0.01))
                    .child(self.bar("lift", tr("升降", "Lift"), v.sun[2], -60., 60., 0.1));
                let ease = pr.keys()[key]["ease"].as_str().unwrap_or("smooth");
                rows = rows
                    .child(self.caption(tr("到下一帧", "To next key")))
                    .child(self.choices(
                        "ease",
                        ease,
                        &[
                            ("smooth", tr("缓入缓出", "Smooth")),
                            ("linear", tr("线性", "Linear")),
                        ],
                    ));
                if key > 0 {
                    let (lo, hi) = pr.span();
                    rows = rows.child(self.bar(
                        "at",
                        tr("帧时间", "Key time"),
                        time(&pr.keys()[key]) as f32,
                        lo as f32,
                        hi as f32,
                        0.01,
                    ));
                }
            }
            Page::Surface => {
                let colour = v.ink[..3]
                    .iter()
                    .fold(0u32, |rgb, c| (rgb << 8) | (c * 255.).round() as u32);
                if !glass {
                    rows = rows.child(self.choices(
                        "surface",
                        if v.is_space() { "space" } else { "wall" },
                        &[("wall", tr("墙面", "Wall")), ("space", tr("空间", "Space"))],
                    ));
                    if v.is_space() {
                        rows = rows
                            .child(self.choices(
                                "floor",
                                current["floor"].as_str().unwrap_or("stone"),
                                &[
                                    ("stone", tr("石地", "Stone")),
                                    ("ocean", tr("海面", "Ocean")),
                                ],
                            ))
                            .child(self.choices(
                                "horizon",
                                current["horizon"].as_str().unwrap_or("city"),
                                &[
                                    ("city", tr("城市", "City")),
                                    ("mountains", tr("群山", "Mountains")),
                                ],
                            ))
                            .child(self.choices(
                                "rig",
                                current["rig"].as_str().unwrap_or("none"),
                                &[
                                    ("none", tr("无构架", "No frame")),
                                    ("gate", tr("门架", "Gate")),
                                ],
                            ));
                    } else {
                        rows = rows.child(self.choices(
                            "material",
                            current["material"].as_str().unwrap_or("concrete"),
                            &[
                                ("concrete", tr("混凝土", "Concrete")),
                                ("basalt", tr("玄武岩", "Basalt")),
                                ("copper", tr("铜", "Copper")),
                                ("ceramic", tr("陶瓷", "Ceramic")),
                            ],
                        ));
                    }
                }
                rows = rows
                    .child(self.bar("wet", tr("湿润度", "Wetness"), v.weather[2], 0., 1., 0.01))
                    .child(self.bar(
                        "reflection",
                        tr("反射", "Reflection"),
                        v.optics[1],
                        0.,
                        2.,
                        0.01,
                    ));
                if glass {
                    rows = rows.child(self.bar(
                        "refraction",
                        tr("折射", "Refraction"),
                        v.optics[2],
                        0.,
                        2.,
                        0.01,
                    ));
                }
                rows = rows
                    .child(
                        line()
                            .child(self.caption(tr("笔迹", "Lettering")).flex_1())
                            .child(
                                div()
                                    .size(px(14.))
                                    .rounded_full()
                                    .bg(rgb(colour))
                                    .border_1()
                                    .border_color(rgba(self.p.elevation().hairline)),
                            )
                            .child(
                                label(format!("#{colour:06X}"), self.p.glass_text_muted(), 12.)
                                    .font_family("Consolas"),
                            ),
                    )
                    .child(
                        self.choices(
                            "finish",
                            current["ink"]["finish"]
                                .as_str()
                                .unwrap_or(if v.is_space() { "glow" } else { "native" }),
                            &[
                                ("native", tr("原生", "Native")),
                                ("ink", tr("着色", "Ink")),
                                ("glow", tr("微光", "Glow")),
                            ],
                        ),
                    )
                    .child(self.bar(
                        "ink_power",
                        tr("笔迹强度", "Ink strength"),
                        v.ink[3],
                        0.2,
                        2.,
                        0.01,
                    ));
                rows = rows
                    .child(self.bar("red", tr("红", "Red"), v.ink[0], 0., 1., 0.01))
                    .child(self.bar("green", tr("绿", "Green"), v.ink[1], 0., 1., 0.01))
                    .child(self.bar("blue", tr("蓝", "Blue"), v.ink[2], 0., 1., 0.01))
                    .child(self.bar(
                        "seed",
                        tr("纹理种子", "Texture seed"),
                        v.weather[3],
                        0.,
                        100.,
                        1.,
                    ));
                if !glass && !v.is_space() {
                    rows = rows.child(self.caption(tr("墙面投影", "Wall shadows")));
                    for (id, text, x) in [
                        ("clock", tr("站钟", "Clock"), v.projections[0]),
                        ("flock", tr("鸟群", "Flock"), v.projections[1]),
                        ("train", tr("列车", "Train"), v.projections[2]),
                        ("eclipse", tr("日食", "Eclipse"), v.projections[3]),
                        ("extinction", tr("末日光变", "Afterglow"), v.flags[0]),
                    ] {
                        rows = rows.child(self.bar(id, text, x, 0., 1., 0.01));
                    }
                }
            }
            Page::Cut => {
                rows = rows.child(self.caption(tr("入场转场", "Incoming transition")));
                if shot == 0 {
                    rows = rows.child(label(
                        tr(
                            "选中后续镜头，或在时间轴上拆分首镜。",
                            "Select a later shot or split the first shot.",
                        ),
                        self.p.text_muted,
                        12.,
                    ));
                } else {
                    let kind = current["transition"]["kind"].as_str().unwrap_or("cut");
                    rows = rows.child(self.choices(
                        "transition",
                        kind,
                        &[
                            ("cut", tr("直切", "Cut")),
                            ("mix", tr("淡化", "Dissolve")),
                            ("wipe", tr("斜扫", "Wipe")),
                            ("iris", tr("光圈", "Iris")),
                        ],
                    ));
                    if kind != "cut" {
                        let d = current["transition"]["duration"].as_f64().unwrap_or(1.);
                        rows = rows.child(self.bar(
                            "fade",
                            tr("时长", "Duration"),
                            d as f32,
                            0.05,
                            (pr.end() - pr.start()) as f32,
                            0.05,
                        ));
                    }
                }
                let dir = pr.theme.direction();
                rows = rows
                    .child(self.caption(tr("跟随歌曲", "Follow song")))
                    .child(self.choices(
                        "sync",
                        if dir.sync { "on" } else { "off" },
                        &[
                            ("on", tr("贴合段落", "Align to sections")),
                            ("off", tr("固定切点", "Fixed cuts")),
                        ],
                    ))
                    .child(self.bar(
                        "strength",
                        tr("响应强度", "Response"),
                        dir.strength,
                        0.,
                        1.,
                        0.01,
                    ))
                    .child(label(
                        tr(
                            "开启「歌曲预览」可查看分段和光照联动。",
                            "Use Song preview to see the lighting follow song sections.",
                        ),
                        self.p.text_muted,
                        12.,
                    ))
                    .child(
                        line()
                            .flex_wrap()
                            .child(self.action(
                                "split2",
                                tr("拆分镜头", "Split shot"),
                                None,
                                Act::Edit(Op::Split),
                                Face::Secondary,
                                pr.can_split(),
                            ))
                            .child(self.action(
                                "delshot",
                                tr("删除本镜", "Delete shot"),
                                None,
                                Act::Edit(Op::DeleteShot),
                                Face::Ghost,
                                shot > 0,
                            )),
                    );
            }
        }
        rows.pb(px(10.))
    }
}

impl Controls<'_, '_> {
    fn shot_track(&mut self, length: f64) -> Stateful<Div> {
        let pr = self.pr;
        let p = self.p;
        let total = pr.theme.duration();
        let phase = (pr.cursor / total).clamp(0., 1.);
        let shot_index = pr.shot();
        let key_index = pr.key();
        let last = pr.shots().len() - 1;
        let focus = self.s.focus.get("studio:track", self.cx);
        let key_focus = focus.clone();
        let reduced = self.s.reduced;
        let mut track = div()
            .id("studio:track")
            .role(Role::Group)
            .aria_label(format!(
                "{} · {} {} · {} {} · {}",
                tr("主题时间线", "Theme timeline"),
                tr("镜头", "Shot"),
                shot_index + 1,
                tr("关键帧", "Key"),
                key_index + 1,
                clock(phase * length),
            ))
            .aria_description(format!(
                "← {} · → {} · ↑ ↓ {}",
                tr("上一关键帧", "Previous key"),
                tr("下一关键帧", "Next key"),
                tr("镜头", "Shot")
            ))
            .tab_index(0)
            .track_focus(&focus)
            .on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
            .on_key_down(self.cx.listener(move |s, event: &KeyDownEvent, w, cx| {
                let mods = event.keystroke.modifiers;
                if mods.control || mods.alt || mods.platform {
                    return;
                }
                let act = match event.keystroke.key.as_str() {
                    "left" => Act::Back,
                    "right" => Act::Forward,
                    "up" if shot_index > 0 => Act::Pick(shot_index - 1, 0),
                    "down" if shot_index < last => Act::Pick(shot_index + 1, 0),
                    "home" => Act::Seek(0.),
                    "end" => Act::Seek(total),
                    "space" if !reduced && !event.is_held => Act::Play,
                    _ => return,
                };
                cx.stop_propagation();
                s.studio_act(act, w, cx);
            }))
            .w_full()
            .flex_none()
            .h(px(if self.layout.short { 42. } else { 48. }))
            .relative()
            .overflow_hidden()
            .rounded(px(9.))
            .border_1()
            .border_color(rgba(0))
            .focus_visible(move |el| el.border_color(rgb(p.focus_ring)))
            .bg(rgba(p.elevation().well_bg));
        let mut markers = 0;
        for (i, shot) in pr.shots().iter().enumerate() {
            let start = time(shot);
            let end = pr.shots().get(i + 1).map_or(total, time);
            let selected = i == shot_index;
            let kind = shot["surface"]
                .as_str()
                .or_else(|| pr.doc["surface"].as_str())
                .unwrap_or("");
            let tone = if selected {
                p.accent
            } else if kind == "rain" {
                0x547693
            } else if kind == "space" {
                0x5f6e77
            } else {
                0x967453
            };
            let name = format!("{} {:02}", tr("镜头", "Shot"), i + 1);
            let full = format!("{} · {}", name, clock(start / total * length));
            let fraction = ((end - start) / total) as f32;
            let span = fraction * self.layout.left;
            let mut part = div()
                .id(format!("edit:shot:{i}"))
                .absolute()
                .h_full()
                .left(relative((start / total) as f32))
                .w(relative(fraction))
                .border_r_1()
                .border_color(rgb(p.canvas))
                .overflow_hidden()
                .text_size(px(11.))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(if selected {
                    p.text
                } else {
                    p.glass_text_muted()
                }))
                .bg(rgb(tone).opacity(if selected { 0.20 } else { 0.12 }))
                .cursor_pointer()
                .feedback_radius(tone, false, reduced, 0.)
                .role(Role::Button)
                .aria_toggled(toggled(selected))
                .aria_label(full.clone())
                .on_click(self.cx.listener(move |s, _: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    s.studio_act(Act::Pick(i, 0), w, cx)
                }))
                .child(div().w_full().h(px(3.)).bg(rgb(tone).opacity(if selected {
                    1.
                } else {
                    0.42
                })));
            if span >= 28. {
                let caption = if span >= 176. {
                    full
                } else if span >= 98. {
                    name
                } else {
                    format!("{:02}", i + 1)
                };
                part = part.child(
                    div()
                        .px(px(6.))
                        .pt(px(if self.layout.short { 1. } else { 3. }))
                        .whitespace_nowrap()
                        .child(caption),
                );
            }
            // Reserve the last marker for the selected identity, even on a
            // dense imported track. Draw it last so adjacent hit areas can't
            // hide the currently selected point at a shared shot boundary.
            let keys = shot["keys"].as_array().unwrap();
            let shown = keys.len().min(255 - markers);
            markers += shown;
            let indices = (0..shown)
                .filter(|index| !selected || *index != key_index)
                .chain(selected.then_some(key_index));
            for index in indices {
                let t = time(&keys[index]);
                let current = selected && index == key_index;
                let x = (t / (end - start)).clamp(0., 1.) as f32;
                let hit = span.clamp(1., 20.);
                let offset = (x * span - hit * 0.5).clamp(0., (span - hit).max(0.));
                let focus = key_focus.clone();
                // Keep the full acquisition area, but only light the actual
                // key stroke. A round hover plate can obscure adjacent keys.
                let motion = ReliefMotion::default();
                let ink = motion.clone();
                let marker = gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let pose = ink.pose();
                        let base = if current { 1. } else if selected { 0.8 } else { 0.48 };
                        let hover = if current { 0.87 } else { 1. };
                        let alpha = (base + (hover - base) * pose.hover) * (1. - 0.28 * pose.press);
                        let color = if current { p.accent } else { p.text };
                        let stroke = gpui::fill(bounds, rgb(color).opacity(alpha)).corner_radii(px(2.));
                        w.paint_quad(if current {
                            stroke.border_widths(px(2.)).border_color(rgb(p.card))
                        } else {
                            stroke
                        });
                    },
                )
                .w(px(if current { 7. } else { 3. }))
                .h(px(if current { 14. } else if selected { 9. } else { 7. }));
                part = part.child(
                    div()
                        .id(format!("edit:key:{i}:{index}"))
                        .absolute()
                        .left(px(offset))
                        .bottom_0()
                        .w(px(hit))
                        .h(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .role(Role::Button)
                        .aria_toggled(toggled(current))
                        .aria_label(format!(
                            "{} {} · {}",
                            tr("关键帧", "Key"),
                            index + 1,
                            clock((start + t) / total * length)
                        ))
                        .block_mouse_except_scroll()
                        .on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
                        .relief_feedback(p, false, reduced, ReliefKind::Inscription, motion.clone())
                        .on_click(self.cx.listener(move |s, _: &ClickEvent, w, cx| {
                            cx.stop_propagation();
                            s.studio_act(Act::Pick(i, index), w, cx);
                        }))
                        .child(motion.wrap(marker)),
                );
            }
            track = track.child(part);
        }
        track.child(
            div()
                .absolute()
                .top_0()
                .bottom(px(17.))
                .left(relative(phase as f32))
                .ml(px(-2. * phase as f32))
                .w(px(2.))
                .rounded_full()
                .bg(rgb(p.text)),
        )
    }

    fn timeline(&mut self, playing: bool, audition: bool, lyrics: bool) -> Div {
        let pr = self.pr;
        let p = self.p;
        let total = pr.theme.duration();
        let phase = (pr.cursor / total).clamp(0., 1.);
        let length = if audition {
            preview_length(self.s, &pr.theme)
        } else {
            total
        };
        let track = self.shot_track(length);
        let plan = self.s.scenes.cache.data.as_deref();
        let transport = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(self.action(
                "back",
                tr("上一关键帧", "Previous key"),
                Some(Icon::Prev),
                Act::Back,
                Face::Ghost,
                phase > 0.,
            ))
            .child(
                self.action(
                    "play",
                    if playing {
                        tr("暂停预览", "Pause preview")
                    } else {
                        tr("播放预览", "Play preview")
                    },
                    Some(if playing { Icon::Pause } else { Icon::Play }),
                    Act::Play,
                    Face::Tinted,
                    !self.s.reduced,
                )
                .aria_toggled(toggled(playing))
                .min_w(px(if crate::i18n::wide() { 164. } else { 104. })),
            )
            .child(self.action(
                "next",
                tr("下一关键帧", "Next key"),
                Some(Icon::Next),
                Act::Forward,
                Face::Ghost,
                phase < 1.,
            ));
        let readout = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .font_family("Consolas")
            .child(label(clock(phase * length), p.text, 14.).font_weight(FontWeight::SEMIBOLD))
            .child(label("/", p.text_muted, 12.))
            .child(label(clock(length), p.glass_text_muted(), 12.));
        let controls = line()
            .flex_wrap()
            .child(transport)
            .child(div().flex_1().min_w_0())
            .when(self.layout.left >= 720., |el| {
                el.child(label(tr("主题时间线", "Theme timeline"), p.text_muted, 12.).pr(px(8.)))
            })
            .child(readout);
        let mut group = div()
            .flex()
            .flex_col()
            .gap(px(if self.layout.short { 4. } else { 6. }))
            .w_full()
            .flex_none()
            .child(controls)
            .child(track);
        if let Some(plan) = plan {
            let current = plan.at(phase * plan.duration);
            let previous = plan.sections[current.saturating_sub(1)].start / plan.duration * total;
            let next = plan
                .sections
                .get(current + 1)
                .map_or(total, |s| s.start / plan.duration * total);
            let mut strip = div()
                .id("studio:sections")
                .role(Role::Group)
                .aria_label(format!(
                    "{} · {}",
                    tr("跟随歌曲", "Follow song"),
                    performance::title(plan.sections[current].part)
                ))
                .tab_index(0)
                .border_1()
                .border_color(rgba(0))
                .focus_visible(move |el| el.border_color(rgb(p.focus_ring)))
                .on_key_down(self.cx.listener(move |s, event: &KeyDownEvent, w, cx| {
                    let t = match event.keystroke.key.as_str() {
                        "left" => previous,
                        "right" => next,
                        "home" => 0.,
                        "end" => total,
                        _ => return,
                    };
                    cx.stop_propagation();
                    s.studio_act(Act::Seek(t), w, cx);
                }))
                .w_full()
                .relative()
                .flex_none()
                .h(px(14.))
                .rounded(px(5.))
                .overflow_hidden();
            let mut last = -1.;
            let mut visible = plan
                .sections
                .iter()
                .enumerate()
                .filter_map(|(i, section)| {
                    let start = section.start / plan.duration;
                    if start - last < 0.004 && i != current {
                        return None;
                    }
                    last = start;
                    Some((i, section, start))
                })
                .peekable();
            while let Some((i, section, start)) = visible.next() {
                let end = visible.peek().map_or(1., |next| next.2);
                let t = total * start;
                let color = match section.part {
                    forma_scene::director::Part::Intro | forma_scene::director::Part::Outro => {
                        0x778a9b
                    }
                    forma_scene::director::Part::Verse => 0x508378,
                    forma_scene::director::Part::Chorus => 0xc48c52,
                    forma_scene::director::Part::Peak => 0xc65e48,
                    forma_scene::director::Part::Break => 0x8c82ab,
                };
                strip = strip.child(
                    div()
                        .id(format!("studio:section:{i}"))
                        .absolute()
                        .h_full()
                        .left(relative(start as f32))
                        .w(relative((end - start) as f32))
                        .role(Role::Button)
                        .aria_toggled(toggled(i == current))
                        .aria_label(format!(
                            "{} · {}",
                            performance::title(section.part),
                            clock(start * length)
                        ))
                        .bg(rgb(color))
                        .opacity(if i == current { 1. } else { 0.58 })
                        .border_r_1()
                        .border_color(rgb(p.card))
                        .cursor_pointer()
                        .feedback_radius(0xffffff, false, self.s.reduced, 0.)
                        .on_click(self.cx.listener(move |s, _: &ClickEvent, w, cx| {
                            cx.stop_propagation();
                            s.studio_act(Act::Seek(t), w, cx);
                        })),
                );
            }
            group = group.child(strip);
        }
        let ops = line()
            .flex_wrap()
            .gap(px(4.))
            .child(self.action(
                "new-key",
                tr("加关键帧", "Add key"),
                None,
                Act::Edit(Op::Add),
                Face::Recessed,
                pr.insertable(),
            ))
            .child(self.action(
                "del-key",
                tr("删除关键帧", "Delete key"),
                Some(Icon::Trash),
                Act::Edit(Op::Delete),
                Face::Ghost,
                pr.key() > 0,
            ))
            .child(self.action(
                "split",
                tr("拆分镜头", "Split shot"),
                None,
                Act::Edit(Op::Split),
                Face::Recessed,
                pr.can_split(),
            ))
            .child(div().flex_1().min_w_0())
            .child(
                self.action(
                    "audition",
                    tr("歌曲预览", "Song preview"),
                    None,
                    Act::Audition,
                    if audition { Face::Tinted } else { Face::Ghost },
                    !self.s.reduced
                        && self.s.scenes.prefs.director != performance::Mode::Original
                        && plan.is_some(),
                )
                .aria_toggled(toggled(audition)),
            )
            .child(
                self.action(
                    "ink",
                    tr("歌词", "Lyrics"),
                    Some(Icon::Lyrics),
                    Act::Lyrics,
                    if lyrics { Face::Tinted } else { Face::Ghost },
                    true,
                )
                .aria_toggled(toggled(lyrics)),
            );
        group
            .child(self.bar(
                "cursor",
                tr("预览位置", "Preview time"),
                pr.cursor as f32,
                0.,
                total as f32,
                0.01,
            ))
            .child(ops)
    }
}

impl Studio {
    pub(super) fn view(
        &mut self,
        state: &AppState,
        w: &mut Window,
        cx: &mut Context<AppState>,
    ) -> AnyElement {
        let p = state.palette();
        let size = w.viewport_size();
        let top = if state.immersive.enabled {
            0.
        } else {
            state.content_top
        };
        let width = f32::from(size.width);
        let height = (f32::from(size.height) - top).max(1.);
        let layout = Layout::new(width, height, state.scenes.cache.data.is_some());
        let Layout {
            pad,
            gap,
            inset,
            width: ww,
            right,
            left,
            preview_height: vh,
            stacked,
            short,
        } = layout;
        let narrow = layout.narrow_header();
        let name_width = layout.field_width();
        let field = self.name.read(cx);
        if state
            .lyric
            .as_ref()
            .is_none_or(|stage| stage.lyrics.lines.is_empty())
            && !field.is_composing()
            && !self.proof.lines[0]
                .text
                .chars()
                .eq(field.value().trim().chars().take(60))
        {
            self.proof = proof(field.value());
        }
        let preview = self.render_preview(state, (left, vh), w);
        self.name.update(cx, |field, cx| {
            let input = right - 2. * inset - if narrow { 0. } else { name_width + 6. };
            field.set_width(input.max(100.), cx);
            field.set_palette(p, cx);
            field.set_surface(forma_ui::SurfaceMaterial::CeramicMatte, state.reduced, cx);
        });
        let pr = &self.project;
        let mut c = Controls {
            s: state,
            p,
            cx,
            pr,
            drag: &mut self.drag,
            disabled: self.saving,
            layout,
        };
        let title = tr("主题工作台", "Theme Studio");
        let mut header = line()
            .min_h(px(40.))
            .flex_wrap()
            .gap(px(if narrow { 4. } else { 8. }))
            .child(
                label(title, p.text, if stacked || short { 16. } else { 19. })
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_none(),
            )
            .child(if narrow {
                div().flex_1().min_w_0()
            } else {
                label(&self.origin, p.glass_text_muted(), 13.)
                    .flex_1()
                    .truncate()
            })
            .child(c.action(
                "undo",
                tr("撤销", "Undo"),
                (!narrow).then_some(Icon::ChevronLeft),
                Act::Edit(Op::Undo),
                Face::Ghost,
                pr.can_undo(),
            ))
            .child(c.action(
                "redo",
                tr("重做", "Redo"),
                (!narrow).then_some(Icon::ChevronRight),
                Act::Edit(Op::Redo),
                Face::Ghost,
                pr.can_redo(),
            ));
        let save_copy = c.action(
            "copy",
            tr("另存副本", "Save copy"),
            None,
            Act::Save,
            Face::Secondary,
            !state.scenes.loading,
        );
        let mut name = line();
        if narrow {
            name = name
                .child(label(tr("副本名称", "Copy name"), p.glass_text_muted(), 12.).flex_none())
                .child(label(&self.origin, p.text_muted, 12.).flex_1().truncate())
                .child(save_copy);
        } else {
            header = header.child(save_copy);
            name = name
                .child(c.field_label(tr("副本名称", "Copy name")))
                .child(self.name.clone());
        }
        header = header
            .child(c.action(
                "apply",
                tr("另存并应用", "Save & apply"),
                None,
                Act::Apply,
                Face::Primary,
                !state.scenes.loading,
            ))
            .child(c.action(
                "close",
                tr("关闭", "Close"),
                Some(Icon::Close),
                Act::Close,
                Face::Ghost,
                true,
            ));
        let mut notice = if self.saving {
            tr("正在保存", "Saving").to_owned()
        } else if !self.notice.is_empty() {
            self.notice.clone()
        } else if state.reduced {
            tr(
                "已减少动效，可拖动时间轴查看静帧。",
                "Reduced motion is on. Scrub to inspect still frames.",
            )
            .into()
        } else if self.audition {
            tr(
                "歌曲预览 · 时间轴按当前歌曲缩放",
                "Song preview · Timeline scaled to the current track",
            )
            .into()
        } else {
            tr(
                "独立预览 · 不改变歌曲进度",
                "Independent preview · Playback position stays unchanged",
            )
            .into()
        };
        if !self.saving
            && self.notice.is_empty()
            && state.focus.get("studio:track", c.cx).is_focused(w)
        {
            notice.push_str(&format!(
                "    ·    ← → {}    ↑ ↓ {}",
                tr("关键帧", "Key"),
                tr("镜头", "Shot")
            ));
        }
        let mut status = line().items_start().gap(px(10.)).child(
            label(
                notice,
                if self.failure {
                    p.error
                } else {
                    p.glass_text_muted()
                },
                12.,
            )
            .line_height(px(18.))
            .flex_1(),
        );
        if let Some(plan) = state.scenes.cache.data.as_deref() {
            let phase = pr.cursor / pr.theme.duration();
            let section = plan.sections[plan.at(phase * plan.duration)];
            status = status.child(
                label(
                    format!(
                        "{} · {}",
                        performance::title(section.part),
                        performance::evidence(section.evidence)
                    ),
                    p.glass_text_muted(),
                    12.,
                )
                .line_height(px(18.))
                .text_right()
                .max_w(px(left * 0.42)),
            );
        }
        let screen = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(left))
            .gap(px(if short { 5. } else { 8. }))
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex_none()
                    .h(px(vh))
                    .rounded(px(14.))
                    .overflow_hidden()
                    .bg(rgb(0x181b20))
                    .child(preview),
            )
            .child(c.timeline(self.playing, self.audition, self.lyrics))
            .child(status);
        let finish = state.surfaces.sheet(SurfaceTarget::Settings, state.reduced);
        let backdrop = state.surface_backdrop(state.immersive.stage_visible());
        let panel = div()
            .relative()
            .flex_none()
            .w(px(right))
            .rounded(px(15.))
            .p(px(inset))
            .flex()
            .flex_col()
            .gap(px(if short { 6. } else { 10. }))
            .child(
                GlassSheet::new("studio:inspector:face".into(), GlassTier::Sheet)
                    .material_config(finish)
                    .backdrop(backdrop)
                    .radius(15.)
                    .background(p),
            )
            .child(name)
            .when(narrow, |el| el.child(self.name.clone()))
            .child(c.panel_heading(self.page));
        let fields = c.inspector(self.page);
        let body = if stacked {
            div()
                .id("studio:small")
                .w_full()
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .child(screen)
                .child(div().pt(px(gap)).child(panel.child(fields)))
                .into_any_element()
        } else {
            // Keep the name, tabs and selected key in view when scrolling a
            // long inspector. Each tab restores its own scroll offset.
            let scroll_id = match self.page {
                Page::Light => "studio:right:light",
                Page::Camera => "studio:right:camera",
                Page::Surface => "studio:right:surface",
                Page::Cut => "studio:right:cut",
            };
            let inspector = panel.h_full().child(
                div()
                    .id(scroll_id)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(fields),
            );
            div()
                .w_full()
                .min_h_0()
                .flex_1()
                .flex()
                .gap(px(gap))
                .child(
                    div()
                        .id("studio:left")
                        .h_full()
                        .w(px(left))
                        .flex_none()
                        .overflow_y_scroll()
                        .child(screen),
                )
                .child(inspector)
                .into_any_element()
        };
        let mut root = div()
            .id("studio:window")
            .absolute()
            .top(px(top))
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .p(px(pad))
            .gap(px(8.))
            .occlude()
            .role(Role::Dialog)
            .aria_label(title)
            .tab_group()
            .when(!self.discard, |el| el.track_focus(&self.focus))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(header)
            .child(body);
        if self.discard {
            let warning = tr("还有未保存的修改", "You have unsaved changes");
            let keep = state.focus.get("studio:confirm:keep", c.cx);
            let discard = state.focus.get("studio:confirm:discard", c.cx);
            let save = state.focus.get("studio:confirm:save", c.cx);
            let can_save = !state.scenes.loading && !self.saving;
            let row = line()
                .flex_wrap()
                .justify_end()
                .child(
                    c.action(
                        "keep",
                        tr("继续编辑", "Keep editing"),
                        None,
                        Act::Keep,
                        Face::Secondary,
                        true,
                    )
                    .track_focus(&keep),
                )
                .child(
                    c.action(
                        "discard",
                        tr("放弃修改", "Discard"),
                        None,
                        Act::Discard,
                        Face::Ghost,
                        true,
                    )
                    .track_focus(&discard),
                )
                .child(
                    c.action(
                        "save-last",
                        tr("另存副本", "Save copy"),
                        None,
                        Act::Save,
                        Face::Primary,
                        can_save,
                    )
                    .when(can_save, |el| el.track_focus(&save)),
                );
            let mut members = vec![keep, discard];
            if can_save {
                members.push(save);
            }
            let dialog = FocusScope::new("studio:confirm".into(), &self.focus, members)
                .child(
                    GlassSheet::new("studio:confirm:face".into(), GlassTier::Popover)
                        .material_config(finish.with_body_opacity(0.98))
                        .backdrop(backdrop)
                        .radius(16.)
                        .background(p),
                )
                .child(label(warning, p.text, 15.).font_weight(FontWeight::SEMIBOLD))
                .child(row)
                .into_element()
                .relative()
                .role(Role::Dialog)
                .aria_label(warning)
                .gap(px(18.))
                .p(px(20.))
                .rounded(px(16.))
                .w(px(ww.min(475.)));
            root = root.child(
                div()
                    .id("studio:cover")
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x090c117e))
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(dialog),
            );
        }
        root.into_any_element()
    }
}
