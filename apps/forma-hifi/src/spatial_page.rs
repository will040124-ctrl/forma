//! Album spatial canvas embedded in the home page: semantic zoom, focus,
//! shared-element detail. Rendering/相机由 SpatialStage 自带时钟推进。

use forma_ui::{
    AetherPreset, AetherQuality, ControlPalette, MaterialSpec, MaterialSurface, MorphRect,
    SpatialCanvas, SpatialItem, SpatialStage, SurfaceRect,
};
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, ElementId, Entity};

use crate::state::AppState;
use crate::visual::clock;

#[derive(Clone)]
pub struct Album {
    pub title: String,
    pub artist: String,
    pub indices: Vec<usize>,
}

pub fn album_groups(tracks: &[forma_library::Track]) -> Vec<Album> {
    let mut out: Vec<Album> = Vec::new();
    for (i, t) in tracks.iter().enumerate() {
        if let Some(a) = out.iter_mut().find(|a| a.title == t.album) {
            a.indices.push(i);
        } else {
            out.push(Album { title: t.album.clone(), artist: t.artist.clone(), indices: vec![i] });
        }
    }
    out
}

const SLOTS: [[f32; 2]; 4] = [[-250.0, -150.0], [250.0, -160.0], [-240.0, 180.0], [260.0, 170.0]];

pub fn build(cx: &mut Context<AppState>, tracks: &[forma_library::Track], palette: ControlPalette, size: [f32; 2], preset: AetherPreset) -> (Entity<SpatialStage>, Vec<Entity<MaterialSurface>>) {
    let groups = album_groups(tracks);
    let mats: Vec<Entity<MaterialSurface>> = groups
        .iter()
        .map(|a| {
            let cover = a.indices.first().and_then(|&i| tracks[i].cover.as_ref());
            let scene = crate::visual::cover_scene(cover, 360, 320, 0x1d222a);
            let spec = MaterialSpec::preset(preset, AetherQuality::Standard);
            cx.new(|_| {
                MaterialSurface::new(scene, 360, 320, spec, 9.0, SurfaceRect::new(0.0, 0.0, 360.0, 320.0))
            })
        })
        .collect();
    let detail_mats = mats.clone();
    let items: Vec<SpatialItem> = groups
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let [x, y] = SLOTS[i % SLOTS.len()];
            SpatialItem::new(i as u64, MorphRect::new(x - 90.0, y - 118.0, 180.0, 236.0))
                .label(a.title.clone())
        })
        .collect();
    let canvas = SpatialCanvas::new(size, 1.0, [0.0, 0.0], 0.5, 2.4);
    let weak = cx.weak_entity();
    let detail_groups = groups.clone();
    let activate_groups = groups.clone();
    let detail_palette = palette;
    let snapshot: Vec<(String, f64)> = tracks.iter().map(|t| (t.title.clone(), t.duration)).collect();
    let stage = cx.new(move |cx| {
        SpatialStage::new(
            cx,
            ElementId::Name("hifi:space".into()),
            canvas,
            items,
            palette,
        )
        .size(size[0], size[1])
        .semantic_zoom([0.7, 1.2, 2.0], 0.06)
        .follow_selection(1.6)
        .selection_scale(1.08)
        .transparent_background(true)
        .on_activate(move |cx, id| {
            let groups = activate_groups.clone();
            let _ = weak.update(cx, |s, cx| {
                if let Some(a) = groups.get(id as usize) {
                    if let Some(&first) = a.indices.first() {
                        s.play_index(first, cx);
                    }
                }
            });
        })
        .detail(move |id, _level| {
            let palette = detail_palette;
            let metrics = forma_ui::ControlMetrics::DEFAULT;
            let Some(a) = detail_groups.get(id as usize) else {
                return div().into_any_element();
            };
            let rows: Vec<AnyElement> = a
                .indices
                .iter()
                .map(|&i| {
                    let t = &snapshot[i];
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .h(px(32.0))
                        .items_center()
                        .child(div().flex_1().text_size(px(metrics.body_size)).text_color(rgb(palette.text)).child(t.0.clone()))
                        .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child(clock(t.1)))
                        .into_any_element()
                })
                .collect();
            div()
                .relative()
                .w(px(360.0))
                .rounded(px(metrics.card_radius))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(palette.border))
                .child(match detail_mats.get(id as usize) {
                    Some(m) => div().absolute().inset_0().child(m.clone()).into_any_element(),
                    None => div().absolute().inset_0().bg(rgb(palette.card)).into_any_element(),
                })
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .p(px(16.0))
                        .child(div().text_size(px(metrics.title_size)).text_color(rgb(palette.text)).child(a.title.clone()))
                        .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child(a.artist.clone()))
                        .children(rows),
                )
                .into_any_element()
        })
    });
    (stage, mats)
}