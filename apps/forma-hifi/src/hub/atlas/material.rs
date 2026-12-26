use super::*;
use crate::visual::rgba_vec_to_render_image;
use std::sync::Arc;

pub(super) struct Sheet {
    pub world: World,
    pub coast: terrain::Shore,
    pub print: Option<(Arc<gpui::RenderImage>, bool)>,
    pub revision: u64,
    pub tag_revision: u64,
    pub tagged: bool,
    pub(super) analyzed: usize,
    /// Stable vocabulary IDs. Resolve labels when painting so changing the
    /// interface language never leaves old text on a completed map.
    pub captions: Vec<Vec<usize>>,
}

fn captions(world: &World, index: Option<&tags::Index>) -> Vec<Vec<usize>> {
    let Some(index) = index else {
        return Vec::new();
    };
    // Compute per-island evidence on the map worker. A single outlier in
    // a large cluster must not be presented as the whole island's genre.
    let mut counts = vec![0usize; index.tags.len()];
    let mut scores = vec![0f32; index.tags.len()];
    world
        .regions
        .iter()
        .map(|region| {
            let mut used = Vec::new();
            for &song in &region.members {
                for (rank, mark) in index.row(song).iter().enumerate() {
                    if counts[mark.id] == 0 {
                        used.push(mark.id);
                    }
                    counts[mark.id] += 1;
                    let boost = if rank == 0 { 1.28 } else { 1. };
                    scores[mark.id] += boost * mark.source.weight();
                }
            }
            used.sort_unstable_by(|&l, &r| {
                scores[r]
                    .total_cmp(&scores[l])
                    .then(counts[r].cmp(&counts[l]))
                    .then(l.cmp(&r))
            });
            let labels = used
                .iter()
                .copied()
                .filter(|&id| counts[id] * 3 >= region.members.len())
                .take(3)
                .collect();
            for id in used {
                counts[id] = 0;
                scores[id] = 0.;
            }
            labels
        })
        .collect()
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
        for old in self.atlas.retired.drain(..) {
            cx.drop_image(old, None);
        }
        let cloud = self.atlas.cloud.clone();
        let tagged = cloud.is_none() && self.atlas.filters.tagged;
        let rev = if cloud.is_some() {
            0
        } else {
            self.sonic.revision()
        };
        let size = if let Some(c) = &cloud {
            c.songs.len()
        } else if tagged {
            self.atlas.filters.count(self.tracks.len())
        } else {
            self.atlas_analysis_counts().0
        };
        if size == 0
            && (tagged || !self.sonic.busy() || self.sonic.paused() || self.tracks.is_empty())
        {
            self.atlas.layers.waiting = false;
            self.atlas.finish_blend();
        }
        if size == 0
            || self.atlas.working
            || self.atlas.drag.is_some()
            || self.atlas.naming.is_some()
            || self.atlas.tagging.is_some()
        {
            return;
        }
        let day = self.theme_light;
        #[cfg(windows)]
        let raster = self.atlas.gpu.failed.get() || self.atlas.software;
        #[cfg(not(windows))]
        let raster = true;
        let busy = cloud.is_none()
            && (self.sonic.pending() > 0 || self.sonic.classifying())
            && !self.sonic.paused();
        let tag_revision = if cloud.is_none() {
            self.atlas.tag_revision
        } else {
            0
        };
        let analyzed = self.sonic.indices().len() + self.sonic.classified();
        if let Some(sheet) = &self.atlas.sheet {
            let redraw = raster && sheet.print.as_ref().is_none_or(|(_, d)| *d != day);
            // The size of a tag map stays constant as its unlabelled group
            // shrinks. Use progress through both analyses to pace redrawing.
            let step = (sheet.analyzed / 2).clamp(12, 512);
            let hold = busy
                && analyzed.saturating_sub(sheet.analyzed) < step
                && !(sheet.analyzed == 0 && analyzed >= 4);
            let current = sheet.revision == rev && sheet.tag_revision == tag_revision;
            if !redraw
                && !self.atlas.rebuild
                && (current || hold || self.atlas.exploring() || self.atlas.crossing())
            {
                return;
            }
        } else if !tagged
            && self.sonic.pending() > 0
            && busy
            && size < 12
            && !self.atlas.rebuild
            && !self.atlas.layers.waiting
            && self.atlas.layers.outgoing.is_none()
        {
            return;
        }
        let tag_index = self.atlas.filters.index.clone();
        let preferred = tag_index
            .as_ref()
            .map(|i| self.atlas.filters.preferred(i))
            .unwrap_or_default();
        let tracks: Vec<_> = if cloud.is_some() {
            Vec::new()
        } else if tagged {
            let entry = |song| world::Entry {
                song,
                p: self.sonic.profile(song).unwrap_or_default(),
                genre: None,
            };
            match &self.atlas.filters.scope {
                Some(scope) => scope.iter().copied().map(entry).collect(),
                None => (0..self.tracks.len()).map(entry).collect(),
            }
        } else {
            self.sonic
                .indices()
                .iter()
                .copied()
                .filter(|&song| self.atlas.filters.includes(song))
                .filter_map(|song| {
                    Some(world::Entry {
                        song,
                        p: self.sonic.profile(song)?,
                        genre: tag_index.as_ref().and_then(|tags| {
                            tags.primary(song).map(|id| tags.tags[id].key.clone())
                        }),
                    })
                })
                .collect()
        };
        self.atlas.working = true;
        let ticket = self.atlas.ticket.clone();
        let worker = cx.background_executor().spawn(async move {
            let vocabulary = cloud.as_ref().map(|c| c.tags()).or(tag_index.as_deref());
            let world = if let Some(c) = &cloud {
                c.world()
            } else if let Some(index) = tag_index.as_deref().filter(|_| tagged) {
                World::tagged(tracks, index, &preferred)
            } else {
                World::build(tracks)
            };
            let captions = captions(&world, vocabulary);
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
                    tag_revision,
                    analyzed,
                    tagged,
                    captions,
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
                    || a.tagging.is_some()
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
                if !s.reduced
                    && !a.crossing()
                    && a.sheet.as_ref().is_some_and(|old| {
                        old.tag_revision != sheet.tag_revision
                            || old.world.count != sheet.world.count
                    })
                {
                    a.keep_paper();
                }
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
