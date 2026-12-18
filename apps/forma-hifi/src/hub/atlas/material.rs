use super::*;
use crate::visual::rgba_vec_to_render_image;
use std::sync::Arc;

pub(super) struct Sheet {
    pub world: World,
    pub coast: terrain::Shore,
    pub print: Option<(Arc<gpui::RenderImage>, bool)>,
    pub revision: u64,
}

impl AppState {
    #[cfg(test)]
    pub(crate) fn atlas_paper_ready(&self) -> bool {
        self.atlas.sheet.as_ref().is_some_and(|p| {
            p.print
                .as_ref()
                .is_none_or(|(_, day)| *day == self.theme_light)
                && p.revision == self.sonic.revision()
        })
    }

    pub(super) fn map_snapshot(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.atlas.retired.take() {
            cx.drop_image(old, None);
        }
        let cloud = self.atlas.cloud.clone();
        let rev = if cloud.is_some() {
            0
        } else {
            self.sonic.revision()
        };
        let size = cloud
            .as_ref()
            .map_or_else(|| self.sonic.indices().len(), |c| c.songs.len());
        if size == 0
            || self.atlas.working
            || self.atlas.drag.is_some()
            || self.atlas.naming.is_some()
        {
            return;
        }
        let day = self.theme_light;
        #[cfg(windows)]
        let raster = self.atlas.gpu.failed.get() || self.atlas.software;
        #[cfg(not(windows))]
        let raster = true;
        let busy = cloud.is_none() && self.sonic.pending() > 0 && !self.sonic.paused();
        if let Some(sheet) = &self.atlas.sheet {
            let redraw = raster && sheet.print.as_ref().is_none_or(|(_, d)| *d != day);
            if !redraw
                && (sheet.revision == rev
                    || (!self.atlas.rebuild
                        && (self.atlas.exploring()
                            || (busy && size < sheet.world.count.saturating_mul(2).max(24)))))
            {
                return;
            }
        } else if busy && size < 12 && !self.atlas.rebuild {
            return;
        }
        let tracks: Vec<_> = if cloud.is_some() {
            Vec::new()
        } else {
            self.sonic
                .indices()
                .iter()
                .copied()
                .filter_map(|song| {
                    Some(world::Entry {
                        song,
                        p: self.sonic.profile(song)?,
                        genre: self.effective_genre(song).map(str::to_owned),
                    })
                })
                .collect()
        };
        self.atlas.working = true;
        let ticket = self.atlas.ticket.clone();
        let worker = cx.background_executor().spawn(async move {
            let world = if let Some(c) = cloud {
                c.world()
            } else {
                World::build(tracks)
            };
            let coast = terrain::Shore::new(&world);
            let print = if raster {
                rgba_vec_to_render_image(coast.raster(day), terrain::W as u32, terrain::H as u32)
                    .map(|im| (im, day))
            } else {
                None
            };
            let names = names::Names::load(&world);
            (
                Sheet {
                    world,
                    coast,
                    print,
                    revision: rev,
                },
                names,
            )
        });
        cx.spawn(async move |weak, cx| {
            let (sheet, names) = worker.await;
            let _ = weak.update(cx, |s, cx| {
                let a = &mut s.atlas;
                if !Rc::ptr_eq(&ticket, &a.ticket) {
                    return;
                }
                a.working = false;
                if !a.open
                    || a.drag.is_some()
                    || a.naming.is_some()
                    || (raster && day != s.theme_light)
                {
                    cx.notify();
                    return;
                }
                if a.sheet.as_ref().is_some_and(|old| {
                    !raster || old.print.as_ref().is_some_and(|(_, d)| *d == day)
                }) && a.exploring()
                    && !a.rebuild
                {
                    cx.notify();
                    return;
                }
                if let Some(song) = a.locating
                    && sheet.world.locate(song).is_none()
                    && s.sonic.profile(song).is_some()
                {
                    // This request arrived while an older snapshot was in flight.
                    a.rebuild = true;
                    cx.notify();
                    return;
                }
                a.rebuild = a
                    .locating
                    .is_some_and(|i| sheet.world.locate(i).is_none() && !s.sonic.is_failed(i));
                a.names = names;
                if let Some(old) = a.sheet.replace(Rc::new(sheet))
                    && let Some((img, _)) = &old.print
                {
                    cx.drop_image(img.clone(), None);
                }
                if let Some(song) = a.locating {
                    if a.sheet
                        .as_ref()
                        .and_then(|p| p.world.locate(song))
                        .is_some()
                    {
                        let chosen = std::mem::take(&mut a.choice);
                        a.focus(song);
                        a.choice = chosen;
                    }
                }
                a.hover = None;
                a.over = None;
                a.pack = None;
                cx.notify();
            });
        })
        .detach();
    }
}
