//! A sleeve opens into the liner. Colours follow the selected record even
//! when a different song is playing. All line work is generated on the GPU.
use super::*;
use gpui::{Bounds, point, size};

impl AppState {
    pub(super) fn album_liner(
        &self,
        tracks: &[usize],
        title: &str,
        layout: DetailLayout,
        u: f32,
    ) -> AnyElement {
        let p = self.palette();
        let first = tracks.first().copied();
        let [low, mid, high, _] = sleeve::sleeve_inks(title);
        let [a, b, c] = first
            .and_then(|i| self.cached_scene_palette(i))
            .unwrap_or([low, mid, high]);
        let t = smooth_progress(u, 0.14, 0.94);
        let day = !p.is_dark();
        let mut backing = div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .rounded(px(RadiusScale::SHEET))
            .opacity(t)
            .bg(linear_gradient(
                114.,
                linear_color_stop(color_alpha(a, if day { 72 } else { 138 }), 0.),
                linear_color_stop(color_alpha(b, if day { 6 } else { 22 }), 0.84),
            ));
        if layout.stacked {
            return backing.into_any_element();
        }
        let inset = layout.inset;
        let side = layout.cover;
        let rise = 1. - smooth_progress(t, 0.11, 1.);
        let ink = p.text;
        backing = backing.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    let height = f32::from(bounds.size.height);
                    let width = f32::from(bounds.size.width);
                    let at =
                        |x: f32, y: f32| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
                    // A long fan of fine concentric grooves travelling with the
                    // selected album. They stop under the track column's paper.
                    for k in 0..18 {
                        let v = k as f32 / 17.;
                        let radius = side * (0.35 + 0.29 * v);
                        let x = side * 0.18 - rise * side * 0.15;
                        let y = height - 0.19 * side;
                        let r = px(radius);
                        w.paint_quad(
                            gpui::outline(
                                Bounds::new(at(x - radius, y - radius), size(r * 2., r * 2.)),
                                color_alpha(
                                    if k % 5 == 0 { ink } else { a },
                                    if k % 5 == 0 { 18 } else { 10 },
                                ),
                                Default::default(),
                            )
                            .corner_radii(r),
                        );
                    }
                    let anchor = (side + inset * 1.70).min(width - 4.);
                    w.paint_quad(gpui::fill(
                        Bounds::new(
                            at(anchor, inset),
                            size(px(1.), px((height - inset * 2.).max(0.))),
                        ),
                        color_alpha(ink, 19),
                    ));
                },
            )
            .absolute()
            .inset_0(),
        );
        let track = first.and_then(|i| self.tracks.get(i));
        let meta = track.map(|song| {
            let genre = song.genre.as_deref().filter(|v| !v.trim().is_empty());
            let codec = &song.spec.codec;
            let rate = song.spec.sample_rate as f32 / 1000.;
            let bits = song.spec.bit_depth;
            let mut text = format!("{codec}   /   {rate} kHz");
            if bits > 0 {
                text += &format!("   /   {bits} bit");
            }
            if let Some(genre) = genre {
                text += &format!("   /   {genre}");
            }
            text
        });
        let band = div()
            .absolute()
            .top(px(inset + side + 14. + rise * 18.))
            .left(px(inset))
            .w(px(side))
            .flex()
            .flex_col()
            .gap(px(8.))
            .opacity(smooth_progress(u, 0.46, 0.99))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .children(
                        [a, b, c]
                            .into_iter()
                            .map(|ink| div().size(px(9.)).rounded_full().bg(rgb(ink))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h(px(1.))
                            .mx(px(5.))
                            .bg(color_alpha(p.text, 28)),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_family("Consolas")
                            .text_color(rgb(p.text_muted))
                            .child(format!("FORMA   /   {:02} CUTS", tracks.len())),
                    ),
            )
            .when_some(meta, |d, text| {
                d.child(
                    div()
                        .truncate()
                        .text_color(rgb(p.text_muted))
                        .text_size(px(11.))
                        .child(text),
                )
            });
        backing.child(band).into_any_element()
    }
}
