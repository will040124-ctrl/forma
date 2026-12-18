//! On a cache hit playback must not enumerate the entire download folder.
//! Check the common provider formats directly and keep a single fallback
//! pass for uncommon file types and the old quality-independent names.
use std::path::{Path, PathBuf};

fn valid_stem(stem: &str) -> bool {
    !stem.is_empty() && !stem.contains(['/', '\\', ':', '\0']) && !matches!(stem, "." | "..")
}

fn playable(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
}

pub(super) fn cached_file(dir: &Path, stem: &str) -> Option<PathBuf> {
    cached_or_legacy(dir, stem, None)
}

pub(super) fn cached_or_legacy(dir: &Path, stem: &str, legacy: Option<&str>) -> Option<PathBuf> {
    if !valid_stem(stem) || legacy.is_some_and(|s| !valid_stem(s)) {
        return None;
    }
    // Append instead of with_extension: provider IDs can contain dots.
    for ext in ["flac", "mp3", "m4a", "aac", "ogg", "wav", "opus"] {
        let candidate = dir.join(format!("{stem}.{ext}"));
        if playable(&candidate) {
            return Some(candidate);
        }
    }
    let mut fallback = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name();
        let Some((prefix, ext)) = name.to_str().and_then(|s| s.rsplit_once('.')) else { continue };
        if prefix != stem && Some(prefix) != legacy {
            continue;
        }
        if ext.is_empty() || ext.eq_ignore_ascii_case("part") || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
            continue;
        }
        let path = entry.path();
        if !playable(&path) {
            continue;
        }
        if prefix == stem {
            return Some(path);
        }
        fallback = Some(path);
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    // Keep this module runnable with rustc --test, independent of the online providers.
    struct Cache {
        dir: PathBuf,
        files: Vec<PathBuf>,
        folders: Vec<PathBuf>,
    }

    impl Cache {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            loop {
                let id = NEXT.fetch_add(1, Ordering::Relaxed);
                let dir = std::env::temp_dir().join(format!("forma-lookup-{}-{id}", std::process::id()));
                match fs::create_dir(&dir) {
                    Ok(()) => return Self { dir, files: vec![], folders: vec![] },
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("{e}"),
                }
            }
        }

        fn file(&mut self, name: &str) -> PathBuf {
            use std::io::Write;
            let path = self.dir.join(name);
            let mut file = fs::File::create_new(&path).unwrap();
            self.files.push(path.clone());
            file.write_all(b"fLaC").unwrap();
            path
        }

        fn folder(&mut self, name: &str) -> PathBuf {
            let path = self.dir.join(name);
            fs::create_dir(&path).unwrap();
            self.folders.push(path.clone());
            path
        }
    }

    impl Drop for Cache {
        fn drop(&mut self) {
            for f in &self.files {
                let _ = fs::remove_file(f);
            }
            for d in self.folders.iter().rev() {
                let _ = fs::remove_dir(d);
            }
            let _ = fs::remove_dir(&self.dir);
        }
    }

    #[test]
    fn common_formats_and_dotted_ids_match_the_whole_stem() {
        let mut c = Cache::new();
        for ext in ["flac", "mp3", "m4a", "aac", "ogg", "wav", "opus"] {
            let key = format!("cloud-{ext}.42-lossless");
            let file = c.file(&format!("{key}.{ext}"));
            assert_eq!(cached_file(&c.dir, &key), Some(file));
            assert_eq!(cached_file(&c.dir, &format!("cloud-{ext}")), None);
        }
    }

    #[test]
    fn quality_specific_file_beats_legacy_even_for_uncommon_formats() {
        let mut c = Cache::new();
        for ext in ["flac", "m4a", "alac", "MKA", "mp4"] {
            let stem = format!("cloud-42.{ext}");
            let key = format!("{stem}-lossless");
            let legacy = c.file(&format!("{stem}.mp3"));
            c.file(&format!("{stem}-standard.flac"));
            assert_eq!(cached_or_legacy(&c.dir, &key, Some(&stem)), Some(legacy));
            assert_eq!(cached_file(&c.dir, &key), None);
            let current = c.file(&format!("{key}.{ext}"));
            assert_eq!(cached_or_legacy(&c.dir, &key, Some(&stem)), Some(current));
        }
    }

    #[test]
    fn empty_files_directories_and_incomplete_transfers_are_not_hits() {
        let mut c = Cache::new();
        let key = "cloud-42-high";
        assert_eq!(cached_file(&c.dir.join("absent"), key), None);
        for ext in ["flac", "ape"] {
            let path = c.file(&format!("{key}.{ext}"));
            fs::write(path, []).unwrap();
        }
        c.folder("cloud-42-high.mp3");
        c.folder("cloud-42-high.mka");
        for name in
            ["cloud-42-high.part", "cloud-42-high.123.456.part", "cloud-42-high.a-b", "cloud-42-high", "cloud-42.PART"]
        {
            c.file(name);
            assert_eq!(cached_or_legacy(&c.dir, key, Some("cloud-42")), None);
        }
        let legacy = c.file("cloud-42.m4a");
        assert_eq!(cached_or_legacy(&c.dir, key, Some("cloud-42")), Some(legacy));
    }

    #[test]
    fn preview_and_similar_ids_never_satisfy_a_full_track_request() {
        let mut c = Cache::new();
        for name in
            ["cloud-42-high-preview.flac", "cloud-42-preview.mp3", "cloud-42-high.extra.flac", "cloud-420-high.aac"]
        {
            c.file(name);
        }
        assert_eq!(cached_or_legacy(&c.dir, "cloud-42-high", Some("cloud-42")), None);
        let full = c.file("cloud-42-high.opus");
        assert_eq!(cached_file(&c.dir, "cloud-42-high"), Some(full));
    }

    #[test]
    fn keys_cannot_escape_the_cache_directory() {
        let mut c = Cache::new();
        let dir = c.folder("audio");
        let outside = c.file("escape.flac").with_extension("");
        c.file("audio/safe.flac");
        for bad in ["", ".", "..", "../escape", r"..\escape", "C:escape", "safe\0", outside.to_str().unwrap()] {
            assert_eq!(cached_file(&dir, bad), None);
            assert_eq!(cached_or_legacy(&dir, "safe", Some(bad)), None);
            assert_eq!(cached_or_legacy(&dir, bad, Some("safe")), None);
        }
    }

    #[test]
    #[ignore = "creates 3,200 files for a local warm-cache lookup comparison"]
    fn compare_flac_cache_hits() {
        // v0.6.0 lib.rs cached_file, kept here solely as the timing baseline.
        fn old_cached_file(dir: &Path, stem: &str) -> Option<PathBuf> {
            std::fs::read_dir(dir).ok()?.filter_map(Result::ok).map(|entry| entry.path()).find(|path| {
                path.file_stem().is_some_and(|name| name == stem) && path.extension().is_some_and(|ext| ext != "part")
            })
        }

        const COUNT: usize = 3200;
        const N: usize = 80;
        let mut c = Cache::new();
        let stem = |i: usize| format!("cloud-{i:05}-lossless");
        for i in 0..COUNT {
            c.file(&format!("{}.flac", stem(i)));
        }
        let mut old = Vec::with_capacity(N);
        let mut new = Vec::with_capacity(N);
        for lookup in [old_cached_file as fn(&Path, &str) -> Option<PathBuf>, cached_file] {
            assert!(lookup(&c.dir, &stem(COUNT / 2)).is_some());
        }
        for sample in 0..N {
            let key = stem((sample * 2 + 1) * COUNT / (N * 2));
            let expected = c.dir.join(format!("{key}.flac"));
            let measure = |lookup: fn(&Path, &str) -> Option<PathBuf>| {
                let start = Instant::now();
                let result = lookup(&c.dir, &key);
                let elapsed = start.elapsed();
                assert_eq!(result.as_ref(), Some(&expected));
                elapsed
            };
            if sample % 2 == 0 {
                old.push(measure(old_cached_file));
                new.push(measure(cached_file));
            } else {
                new.push(measure(cached_file));
                old.push(measure(old_cached_file));
            }
        }
        let median = |samples: &mut [Duration]| {
            samples.sort_unstable();
            (samples[N / 2 - 1] + samples[N / 2]) / 2
        };
        let before = median(&mut old);
        let after = median(&mut new);
        println!(
            "{COUNT} FLAC files, {N} warm hits each, median lookup {before:?} -> {after:?} ({:.1}x)",
            before.as_secs_f64() / after.as_secs_f64()
        );
    }
}
