use super::*;
use folia_omni::{
    Account, AudioSource, BoxFuture, CollectionDetail, ExploreSection, LoginCode, Page, Provider,
    ProviderLyrics, QrContent, RadioFeed,
};

// No external endpoints or keyring entries are used by this fixture.
struct Probe(&'static str);

impl Provider for Probe {
    fn id(&self) -> &'static str {
        self.0
    }
    fn display_name(&self) -> &'static str {
        self.0
    }
    fn login_code(&self) -> BoxFuture<'_, Result<LoginCode, OmniError>> {
        Box::pin(async move {
            Ok(LoginCode {
                key: self.0.into(),
                content: QrContent::Url(format!("https://example.invalid/{}", self.0)),
            })
        })
    }
    fn check_login<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<LoginState, OmniError>> {
        Box::pin(async move {
            assert_eq!(key, self.0);
            Ok(LoginState::Scanned)
        })
    }
    fn account(&self) -> BoxFuture<'_, Result<Option<Account>, OmniError>> {
        Box::pin(async move {
            Ok(Some(Account {
                id: "42".into(),
                nickname: self.0.into(),
                avatar_url: None,
                vip: false,
            }))
        })
    }
    fn user_playlists<'a>(
        &'a self,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(async move {
            Ok(vec![Collection {
                provider: self.0.into(),
                id: "42".into(),
                kind: CollectionKind::Playlist,
                name: self.0.into(),
                track_count: Some(1),
                cover_url: None,
                creator: None,
                description: None,
                owned: true,
            }])
        })
    }
    fn collection_detail<'a>(
        &'a self,
        _: &'a Collection,
    ) -> BoxFuture<'a, Result<CollectionDetail, OmniError>> {
        Box::pin(async { Err(OmniError::Unavailable) })
    }
    fn radio_feed(&self, _: u32) -> BoxFuture<'_, Result<RadioFeed, OmniError>> {
        Box::pin(async { Err(OmniError::Unavailable) })
    }
    fn search_songs<'a>(
        &'a self,
        _: &'a str,
        _: u32,
        _: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        unreachable!()
    }
    fn audio_source<'a>(
        &'a self,
        _: &'a OnlineId,
        _: AudioQuality,
    ) -> BoxFuture<'a, Result<AudioSource, OmniError>> {
        unreachable!()
    }
    fn lyrics<'a>(
        &'a self,
        _: &'a OnlineId,
    ) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        unreachable!()
    }
    fn logout(&self) -> BoxFuture<'_, Result<(), OmniError>> {
        unreachable!()
    }
    fn session(&self) -> Option<String> {
        unreachable!()
    }
    fn restore_session(&self, _: &str) -> Result<(), OmniError> {
        unreachable!()
    }
    fn set_subscribed<'a>(
        &'a self,
        _: &'a Collection,
        _: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        unreachable!()
    }
    fn favorite_albums(&self) -> BoxFuture<'_, Result<Vec<Collection>, OmniError>> {
        unreachable!()
    }
    fn explore(&self) -> BoxFuture<'_, Result<Vec<ExploreSection>, OmniError>> {
        unreachable!()
    }
    fn sized_cover(&self, _: &str, _: u32) -> Option<String> {
        None
    }
}

#[test]
fn login_generation_owns_poll_key_and_catalogue() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let omni = Omni::with_providers(
        dir.path().into(),
        "forma-offline-unit-test".into(),
        vec![Box::new(Probe("qq")), Box::new(Probe("kugou"))],
    )
    .unwrap();
    let (tx, rx) = mpsc::channel();
    let mut worker = SourceWorker::new(Arc::new(omni), tx, Arc::new(Semaphore::new(1)));
    let event = |expected| {
        let Evt::Scoped { generation, event } = rx.recv_timeout(Duration::from_secs(4)).unwrap()
        else {
            panic!("unscoped account event")
        };
        assert_eq!(generation, expected);
        *event
    };
    let mut cover_keys = vec![];
    for (name, generation) in [("qq", 1), ("kugou", 3)] {
        assert!(worker.handle(&rt, name.into(), generation, SourceAction::StartQr));
        assert!(matches!(event(generation),Evt::Qr(qr) if qr.width > 0 && qr.key.is_empty()));
        assert!(!worker.handle(&rt, name.into(), generation - 1, SourceAction::Poll));
        assert!(worker.handle(&rt, name.into(), generation, SourceAction::Poll));
        assert!(matches!(event(generation), Evt::State(LoginState::Scanned)));
        assert!(worker.handle(&rt, name.into(), generation + 1, SourceAction::CancelQr));
        assert!(!worker.handle(&rt, name.into(), generation, SourceAction::Poll));
        assert!(worker.handle(&rt, name.into(), generation + 1, SourceAction::Sync));
        assert!(matches!(event(generation+1),Evt::Account{nickname,..} if nickname == name));
        let Evt::Home { lists, fm, .. } = event(generation + 1) else {
            panic!("expected home")
        };
        assert!(fm.is_empty());
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].name, name);
        cover_keys.push(lists[0].cover_key.clone());
    }
    assert_ne!(cover_keys[0], cover_keys[1]);
    assert!(!worker.handle(&rt, "qq".into(), 5, SourceAction::Logout));
    assert!(worker.handle(&rt, String::new(), 6, SourceAction::Select));
    assert!(matches!(event(6), Evt::SignedOut));
    assert!(worker.cache.lock().unwrap().entries().next().is_none());
}

#[test]
fn online_ids_cannot_escape_provider_directories() {
    for bad in [
        "", "..", "../track", "C:temp", "/home", r"x\y", "NUL", "com1", "AUX", "a.mp3", "abc:ads",
    ] {
        assert!(!valid_online_id("qq", bad));
    }
    assert!(!valid_online_id("../qq", "42"));
    assert!(valid_online_id("qq", "abc-123-MediaMid"));
    assert!(valid_online_id("kugou", "ABC-42-142"));
    assert_ne!(local_album_id("qq", "42"), local_album_id("kugou", "42"));
    let library = std::path::Path::new("Music");
    assert_eq!(
        download_root(library, "netease", "专辑"),
        library.join("网易云专辑")
    );
    assert_ne!(
        download_root(library, "qq", "单曲"),
        download_root(library, "kugou", "单曲")
    );
}

#[test]
fn playback_retains_plugin_metadata_and_distinguishes_duplicate_ids() {
    let mut song = OnlineSong {
        provider: "qq".into(),
        id: "42".into(),
        album_id: Some("001".into()),
        title: "海岸".into(),
        artist: "歌手".into(),
        album: "专辑".into(),
        duration: 120.,
        cover_url: None,
    };
    let t = song.as_track();
    assert_eq!(t.title, song.title);
    assert_eq!(t.artist.as_deref(), Some("歌手"));
    assert_eq!(t.online_info.unwrap().album_id, "001");
    song.provider = "kugou".into();
    assert_ne!(song.as_track().id, t.id);
}

#[test]
fn sync_distinguishes_failure_empty_response_and_account_change() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let items = rt.block_on(Probe("qq").user_playlists("42")).unwrap();
    let mut shelf = Shelf::default();
    assert!(!shelf.bind("42"));
    assert!(shelf.update(None, None).contains("请重试"));
    let feed = RadioFeed {
        recommended: items.clone(),
        ..Default::default()
    };
    let note = shelf.update(Some(items.clone()), Some(feed));
    assert!(note.contains("已同步 1 张"));
    let partial = RadioFeed {
        partial: true,
        ..Default::default()
    };
    assert!(
        shelf
            .update(None, Some(partial))
            .contains("保留上次的 1 张")
    );
    assert_eq!(shelf.personal.as_ref(), Some(&items));
    assert_eq!(shelf.feed.recommended, items);
    assert!(!shelf.bind("42"));
    shelf.update(Some(Vec::new()), None);
    assert!(shelf.personal.as_ref().unwrap().is_empty());
    assert_eq!(shelf.feed.recommended, items);
    shelf.update(None, Some(RadioFeed::default()));
    assert!(shelf.entries().next().is_none());
    shelf.update(Some(items), None);
    assert!(shelf.bind("77"));
    assert!(shelf.personal.is_none() && shelf.entries().next().is_none());
}
