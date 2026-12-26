use forma_ui::ControlFeedback as _;
use super::*;
use forma_ui::{
    Button,
    ButtonVariant::{self, Ghost, Primary, Tinted},
    Dialog, GlassSheet, GlassTier, IconKind, IconSource, RadiusScale, SurfaceMaterial,
};
use gpui::{AnyElement, FontWeight, px, rgb, uniform_list};
use std::ops::Range;

impl AppState {
    fn album_info_button(
        &self,
        id: &'static str,
        text: &'static str,
        style: ButtonVariant,
        enabled: bool,
        handler: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        Button::new(id.into(), text)
            .variant(style)
            .disabled(!enabled || self.album_info.saving)
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                handler(s, cx);
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced)
            .into_any_element()
    }
    fn album_info_row(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let album = self.album_shelf.get(index)?;
        let first = *album.indices.first()?;
        let p = self.palette();
        let mut parts = vec![album.artist.clone()];
        self.append_album_info(album, &mut parts);
        let title = if album.title.trim().is_empty() {
            crate::i18n::text("未命名专辑", "Untitled album").to_string()
        } else {
            album.title.clone()
        };
        let edited = self.album_info.details(album).is_some();
        Some(
            div()
                .id(("album:row", first))
                .role(gpui::Role::Button)
                .aria_label(crate::ui_format!("编辑 {title} · {}", "Edit {title} · {}", album.artist))
                .tab_index(0)
                .w_full()
                .h(px(58.))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(8.))
                .rounded(px(RadiusScale::CONTROL))
                .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                .feedback_radius(p.accent, false, self.reduced, RadiusScale::CONTROL)
                .cursor_pointer()
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.edit_album_info(first, cx);
                }))
                .child(Self::collection_artwork(
                    self.album_cover_of(&album.indices),
                    42.,
                    p,
                ))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(p.text))
                                .child(title),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(rgb(p.text_muted))
                                .child(parts.join(" · ")),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(if edited { p.accent } else { p.text_muted }))
                        .child(if edited { crate::i18n::text("已补充", "Edited") } else { crate::i18n::text("编辑", "Edit") }),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn render_album_info(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let m = self.metrics();
        let width = (self.vw - 32.).clamp(306., 538.);
        let inner = width - 2. * m.card_padding - 4.;
        let slim = inner < 405.;
        let focus = self.focus.get("album.info.dialog", cx);
        let mut modal = Dialog::<Self>::new("album:sheet".into(), crate::i18n::text("专辑资料", "Album details"), &focus)
            .reduced_motion(self.reduced)
            .width(width)
            .backed_glass(
                GlassSheet::new("album.info.glass".into(), GlassTier::Popover)
                    .material(SurfaceMaterial::DewFrost)
                    .backdrop(self.surface_backdrop(false)),
            )
            .on_close(|s, _, cx| s.close_album_info(cx));
        let button = |id, text, style, enabled, handler, cx: &mut Context<Self>| {
            self.album_info_button(id, text, style, enabled, handler, cx)
        };
        let body = div().w_full().flex().flex_col().gap(px(12.));
        match &self.album_info.sheet {
            Some(Sheet::Browse {
                search,
                matches,
                scroll,
            }) => {
                let matches = matches.clone();
                let count = matches.len();
                let total = self.album_shelf.len();
                search.update(cx, |field, cx| {
                    field.set_palette(p, cx);
                    field.set_surface(SurfaceMaterial::DewFrost, self.reduced, cx);
                    field.set_width(inner, cx);
                });
                let list = if count == 0 {
                    let msg = if total == 0 {
                        crate::i18n::text("曲库暂无专辑，请先添加音乐文件夹", "Your library has no albums. Add a music folder first.")
                    } else {
                        crate::i18n::text("没有匹配的专辑", "No albums found")
                    };
                    div()
                        .h(px(108.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.))
                        .text_color(rgb(p.text_muted))
                        .child(msg)
                        .into_any_element()
                } else {
                    uniform_list(
                        "album:matches",
                        count,
                        cx.processor(move |s, range: Range<usize>, _, cx| {
                            range
                                .filter_map(|i| s.album_info_row(*matches.get(i)?, cx))
                                .collect()
                        }),
                    )
                    .track_scroll(scroll)
                    .w_full()
                    .h(px((self.vh - 152.)
                        .clamp(100., 308.)
                        .min(58. * count as f32)))
                    .into_any_element()
                };
                modal = modal
                    .content(body.child(search.clone()).child(list))
                    .action(button(
                        "album:close",
                        crate::i18n::text("完成", "Done"),
                        Primary,
                        true,
                        Self::close_album_info,
                        cx,
                    ));
            }
            Some(Sheet::Edit(e)) => {
                let album = self.album_for_editor();
                let enabled = album.is_some()
                    && !e.busy
                    && !self.album_info.damaged
                    && !e.title.trim().is_empty();
                let status = if self.album_info.damaged {
                    crate::i18n::text("本地资料文件读取失败，已停止写入以保护原数据", "Can’t read local metadata. Saving is disabled to protect your data.")
                } else if album.is_none() {
                    crate::i18n::text("专辑已发生变动，请返回列表重新选择", "This album changed. Select it again.")
                } else if e.title.trim().is_empty() {
                    crate::i18n::text("请先在编辑标签中填写专辑名，避免合并无关歌曲", "Enter an album title in Edit tags to avoid merging unrelated tracks.")
                } else {
                    &e.status
                };
                let blank = e.title.trim().is_empty();
                let count = album.map_or(0, |a| a.indices.len());
                let cover = e
                    .picture
                    .as_ref()
                    .map(|pic| pic.preview.clone())
                    .or_else(|| {
                        let a = album?;
                        if e.art.is_some() {
                            self.album_cover_of(&a.indices)
                        } else {
                            self.original_album_cover(&a.indices)
                        }
                    });
                let header = div()
                    .w_full()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.))
                    .p(px(10.))
                    .rounded(px(RadiusScale::TILE))
                    .bg(rgb(p.surface))
                    .child(Self::collection_artwork(
                        cover,
                        if slim { 74. } else { 92. },
                        p,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .flex_col()
                            .min_w_0()
                            .gap(px(5.))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child(if blank {
                                        crate::i18n::text("未命名专辑", "Untitled album").into()
                                    } else {
                                        e.title.clone()
                                    }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(rgb(p.text_muted))
                                    .child(crate::ui_format!("{}  ·  {count} 首", "{}  ·  {count} tracks", e.artist)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(4.))
                                    .items_center()
                                    .child(
                                        Button::new(
                                            "album:pick".into(),
                                            if slim { crate::i18n::text("选图", "Browse") } else { crate::i18n::text("选择封面", "Choose cover") },
                                        )
                                        .variant(Tinted)
                                        .leading_icon(IconSource::builtin(IconKind::Image), 13.)
                                        .disabled(!enabled || self.album_info.saving)
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            cx.stop_propagation();
                                            s.choose_album_cover(cx);
                                        }))
                                        .into_animated_element(p, m, self.reduced),
                                    )
                                    .child(button(
                                        "album:fill",
                                        if slim { crate::i18n::text("补全", "Fill") } else { crate::i18n::text("本地补全", "Fill from tags") },
                                        Ghost,
                                        enabled,
                                        Self::read_album_info,
                                        cx,
                                    )),
                            ),
                    );
                let label = |i: usize, text: &str, w: f32, cx: &mut Context<Self>| {
                    e.fields[i].update(cx, |field, cx| {
                        field.set_width(w, cx);
                        field.set_palette(p, cx);
                        field.set_surface(SurfaceMaterial::DewFrost, self.reduced, cx);
                    });
                    div()
                        .w(px(w))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .flex_none()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(p.text_muted))
                                .child(text.to_owned()),
                        )
                        .child(e.fields[i].clone())
                };
                let year_w = (inner * 0.36).clamp(98., 150.);
                let fields = div()
                    .flex()
                    .gap(px(12.))
                    .w_full()
                    .flex_none()
                    .child(label(0, crate::i18n::text("发行年份", "Year"), year_w, cx))
                    .child(label(1, crate::i18n::text("流派", "Genre"), inner - year_w - 12., cx));
                let body = body
                    .child(header)
                    .child(fields)
                    .child(label(2, crate::i18n::text("唱片公司", "Label"), inner, cx))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(6.))
                            .flex_none()
                            .child(button(
                                "album:reset",
                                crate::i18n::text("恢复原始资料", "Restore originals"),
                                Ghost,
                                enabled,
                                Self::reset_album_info,
                                cx,
                            ))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgb(p.text_muted))
                                    .child(status.to_owned()),
                            ),
                    );
                modal = modal
                    .content(
                        div()
                            .id("album:scroll")
                            .w_full()
                            .max_h(px((self.vh - 90.).clamp(120., 398.)))
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .action(button(
                        "album:browse",
                        if slim { crate::i18n::text("列表", "Albums") } else { crate::i18n::text("其他专辑", "Other albums") },
                        Ghost,
                        true,
                        Self::open_album_info,
                        cx,
                    ))
                    .action(button(
                        "album:cancel",
                        crate::i18n::text("取消", "Cancel"),
                        Ghost,
                        true,
                        Self::close_album_info,
                        cx,
                    ))
                    .action(button(
                        "album:save",
                        if self.album_info.saving {
                            crate::i18n::text("保存中…", "Saving…")
                        } else {
                            crate::i18n::text("保存", "Save")
                        },
                        Primary,
                        enabled,
                        Self::save_album_info,
                        cx,
                    ));
            }
            None => return div().into_any_element(),
        }
        modal.into_element(p, m, cx).into_any_element()
    }
}
