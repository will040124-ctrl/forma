use super::*;

fn source(i: usize) -> CoverSource {
    CoverSource::Embedded(Arc::new(format!("album/{i}.flac").into()))
}

fn art(id: usize, edge: u32) -> Artwork {
    let mut img = image::RgbaImage::new(edge, edge);
    img.as_mut()[..4].copy_from_slice(&(id as u32).to_le_bytes());
    Artwork {
        image: Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
            img
        )])),
        palette: [0x3c6cb0, 0x782a6c, 0x337755],
        fingerprint: id as u64,
    }
}

#[test]
fn hidden_transport_rolls_the_image_budget_without_rendering() {
    let mut cache = LocalArtwork::default();
    let mut released = 0;
    let count = 512;
    for i in 0..count {
        let key = source(i);
        cache.get(&key, true);
        let jobs = cache.take_jobs();
        assert_eq!(jobs.len(), 1);
        cache.finish(0, &key, Some(art(i, COVER_EDGE)), |_| released += 1);
        assert!(cache.image_bytes <= IMAGE_BYTE_LIMIT);
        assert!(cache.cache.contains_key(&key));
    }
    let remaining = IMAGE_BYTE_LIMIT / (COVER_EDGE * COVER_EDGE * 4) as usize;
    assert_eq!(cache.images, remaining);
    assert_eq!(cache.shared.len(), remaining);
    assert_eq!(released, count - remaining);
    assert_eq!(cache.loading, 0);
}

#[test]
fn scrolling_preserves_priority_and_cancels_queued_offscreen_requests() {
    let mut cache = LocalArtwork::default();
    for i in 0..512 {
        for _ in 0..3 {
            cache.get(&source(i), i == 511);
        }
    }
    let first = cache.take_jobs();
    assert_eq!(first.len(), CONCURRENT_LOADS);
    assert!(first[0] == source(511));
    assert_eq!(cache.waiting.len(), 512 - CONCURRENT_LOADS);
    for i in 510..515 {
        cache.get(&source(i), i == 514);
    }
    assert!(cache.take_jobs().is_empty());
    assert_eq!(cache.waiting.len(), 4); // 511 is still being loaded.
    for key in &first {
        cache.finish(0, key, None, |_| panic!());
    }
    for i in 510..515 {
        cache.get(&source(i), i == 514);
    }
    let mut next = Vec::new();
    for _ in 0..4_usize.div_ceil(CONCURRENT_LOADS) {
        let batch = cache.take_jobs();
        assert_eq!(batch.len(), CONCURRENT_LOADS.min(4 - next.len()));
        for key in &batch {
            cache.finish(0, key, None, |_| panic!());
        }
        next.extend(batch);
        for i in 510..515 {
            cache.get(&source(i), i == 514);
        }
    }
    assert!(next == [source(514), source(510), source(512), source(513)]);
    assert!(cache.waiting.is_empty());
    assert!(cache.requested.is_empty());
}

#[test]
fn identical_images_shared_across_files_are_released_once() {
    let mut cache = LocalArtwork::default();
    let a = cache.share(art(1, 8));
    let b = cache.share(art(1, 8));
    let mut collision = art(2, 8);
    collision.fingerprint = a.fingerprint;
    let other = cache.share(collision);
    assert!(Arc::ptr_eq(&a.image, &b.image));
    assert!(!Arc::ptr_eq(&a.image, &other.image));
    assert_eq!(cache.images, 2);
    let mut released = 0;
    cache.release(a, &mut |_| released += 1);
    assert_eq!(released, 0);
    cache.release(b, &mut |_| released += 1);
    cache.release(other, &mut |_| released += 1);
    assert_eq!(released, 2);
    assert!(cache.shared.is_empty());
    assert_eq!(cache.image_bytes, 0);
}

#[test]
fn damaged_thumbnails_are_misses_and_palette_round_trips() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("thumb");
    let original = art(32, 8);
    save_thumb_cache(&file, 8, 8, &original);
    let restored = load_thumb_cache(&file).unwrap();
    assert_eq!(restored.palette, original.palette);
    assert_eq!(restored.image.as_bytes(0), original.image.as_bytes(0));
    let mut data = std::fs::read(&file).unwrap();
    data[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    data[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    std::fs::write(&file, &data).unwrap();
    assert!(load_thumb_cache(&file).is_none());
    std::fs::write(&file, &data[..16]).unwrap();
    assert!(load_thumb_cache(&file).is_none());
}

#[cfg(windows)]
#[gpui::test]
fn missing_original_does_not_hide_a_custom_cover_or_reload_an_evicted_miss(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::AppContext;
    let tmp = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, tmp.path().to_owned()));
    state.update(cx, |s, _| {
        s.scan_rx = None;
        s.tracks = vec![crate::hub::native_preview::demo_track()];
        let chosen = CoverSource::AlbumFile(Arc::new(tmp.path().join("chosen.png")));
        let embedded = source(0);
        let cache = s.local_artwork.get_mut();
        cache
            .index_sources
            .insert(0, (Some(chosen.clone()), None, embedded.clone()));
        cache.get(&embedded, false);
        cache.get(&chosen, true);
        assert_eq!(cache.take_jobs().len(), 2);
        let image = art(42, 8);
        cache.finish(0, &chosen, Some(image.clone()), |_| panic!());
        cache.finish(0, &embedded, None, |_| panic!());
        assert!(s.original_album_cover(&[0]).is_none());
        s.local_artwork.get_mut().cache.remove(&embedded);
        assert!(s.original_album_cover(&[0]).is_none());
        assert!(s.local_artwork.get_mut().take_jobs().is_empty());
        assert_eq!(s.cached_scene_palette(0), Some(image.palette));
        assert!(Arc::ptr_eq(&s.cover_of(0).unwrap(), &image.image));
    });
}

#[test]
fn cache_keeps_the_visible_viewport_then_reclaims_old_pixels() {
    let mut cache = LocalArtwork::default();
    let per_cover = (COVER_EDGE * COVER_EDGE * 4) as usize;
    let budget = IMAGE_BYTE_LIMIT / per_cover;
    let mut released = 0;
    // Simulate a wide viewport. No visible tile may be discarded during a
    // frame, even when there are more tiles than the normal cache budget.
    for i in 0..budget + 3 {
        let artwork = cache.share(art(i, COVER_EDGE));
        cache.cache.insert(source(i), CachedCover {
            status: CoverStatus::Ready(artwork),
            last_used: 0,
        });
    }
    cache.generation = 1;
    cache.evict(|_| released += 1);
    assert_eq!(released, 0);
    cache.generation = 2;
    cache.get(&source(0), true);
    cache.evict(|_| released += 1);
    assert_eq!(released, 3);
    assert_eq!(cache.image_bytes, budget * per_cover);
    assert!(cache.cache.contains_key(&source(0)));
}
