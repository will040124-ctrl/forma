use folia_core::OnlineId;
use folia_omni::Omni;

/// Manual probe: NetEase lyrics availability (network). Run with --ignored.
#[test]
#[ignore]
fn netease_lyrics_available() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let dir = std::env::temp_dir().join("forma-hifi-lyrics-probe");
    std::fs::create_dir_all(&dir).unwrap();
    let omni = Omni::new(dir, "forma-hifi".into()).unwrap();
    let page = rt
        .block_on(omni.search("netease", "藤井風 帰ろう", 1, 0))
        .unwrap();
    let online = page.items[0].online.as_ref().unwrap();
    let id = OnlineId {
        provider: online.provider.clone(),
        id: online.id.clone(),
    };
    match rt.block_on(omni.fetch_lyrics(&id)).unwrap() {
        Some(l) => {
            eprintln!(
                "word_timed={} lines={} translated={} romanized={}",
                l.word_timed,
                l.lines.len(),
                l.lines.iter().filter(|x| x.translation.is_some()).count(),
                l.lines.iter().filter(|x| x.romanization.is_some()).count()
            );
            assert!(!l.lines.is_empty());
        }
        None => panic!("netease returned no lyrics"),
    }
}
