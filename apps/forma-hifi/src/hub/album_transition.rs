//! Measure both slots during GPUI layout. The image is painted once, above
//! the two clipped cards, so resizing or reversing needs no cached screen coordinates.
use std::{cell::Cell, rc::Rc, sync::Arc};

use forma_ui::{CONTINUOUS_RECT_SMOOTHNESS, paint_squircle_image, paint_squircle_shadow};
use gpui::{
    AnyElement, Bounds, BoxShadow, Div, Pixels, RenderImage, canvas, div, prelude::*, px, rgba,
};

use super::{cover_corner_radius, rect_lerp};

type Slot = Rc<Cell<Option<[f32; 4]>>>;

pub(super) struct AlbumTransition {
    pub song: u64,
    pub artwork: Option<Arc<RenderImage>>,
    pub printed: Option<super::Sleeve>,
    source: Slot,
    player: Slot,
}

fn slot(marker: &Slot, side: f32) -> Div {
    let marker = marker.clone();
    div().relative().size(px(side)).flex_none().child(
        canvas(
            move |bounds: Bounds<Pixels>, _, _| {
                marker.set(Some([
                    bounds.origin.x.into(),
                    bounds.origin.y.into(),
                    bounds.size.width.into(),
                    bounds.size.height.into(),
                ]));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}

impl AlbumTransition {
    pub fn new(song: u64, artwork: Option<Arc<RenderImage>>) -> Self {
        Self {
            song,
            artwork,
            printed: None,
            source: Slot::default(),
            player: Slot::default(),
        }
    }

    pub fn album_slot(&self, side: f32) -> Div {
        slot(&self.source, side)
    }

    pub fn player_slot(&self, side: f32, display: f32) -> Div {
        div()
            .size(px(side))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(slot(&self.player, display))
    }

    pub fn layer(&self, progress: f32) -> Option<AnyElement> {
        let art = self.artwork.clone();
        let print = self.printed;
        if art.is_none() && print.is_none() {
            return None;
        }
        let from = self.source.clone();
        let to = self.player.clone();
        Some(
            canvas(
                |_, _, _| (),
                move |_, _, window, cx| {
                    let (Some(start), Some(end)) = (from.get(), to.get()) else {
                        return;
                    };
                    let [x, y, w, h] = rect_lerp(start, end, progress);
                    let lift = 4.0 * progress * (1.0 - progress);
                    let bounds = Bounds {
                        origin: gpui::point(px(x), px(y - 14.0 * lift)),
                        size: gpui::size(px(w), px(h)),
                    };
                    let radius = cover_corner_radius(w.min(h));
                    let shadow = BoxShadow::new(
                        px(0.0),
                        px(progress * 8.0 + 10.0 * lift),
                        rgba((progress * 35.0 + lift * 25.0) as u32).into(),
                    )
                    .blur_radius(px(10.0 + 14.0 * lift));
                    paint_squircle_shadow(
                        window,
                        bounds,
                        radius,
                        CONTINUOUS_RECT_SMOOTHNESS,
                        &[shadow],
                    );
                    let Some(art) = art else {
                        if let Some(glass) = print {
                            super::sleeve::paint_sleeve(window, bounds, glass, cx);
                        }
                        return;
                    };
                    let image_bounds = gpui::ObjectFit::Cover.get_bounds(bounds, art.size(0));
                    let _ = paint_squircle_image(
                        window,
                        bounds,
                        image_bounds,
                        radius,
                        CONTINUOUS_RECT_SMOOTHNESS,
                        art,
                    );
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }
}
