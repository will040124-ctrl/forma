//! One active source drives the account UI. A source change discards that
//! generation's catalogue, without dropping other providers' playback sessions.
use super::*;
#[cfg(test)]
mod tests;
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::{
    runtime::Runtime,
    sync::{mpsc as queue, watch},
    task::JoinHandle,
    time::{Instant, timeout, timeout_at},
};

const NETWORK: Duration = Duration::from_secs(12);
const QR_LIFETIME: Duration = Duration::from_secs(180);

#[derive(Clone)]
struct Scope {
    generation: u64,
    events: mpsc::Sender<Evt>,
}

impl Scope {
    fn emit(&self, event: Evt) {
        let _ = self.events.send(Evt::Scoped {
            generation: self.generation,
            event: Box::new(event),
        });
    }

    fn error(&self, text: &str) {
        self.emit(Evt::Error(text.to_owned()));
    }
}

// Scoped to the active provider and account. An empty response is authoritative,
// whereas a timeout should only leave the affected part of the shelf stale.
#[derive(Default)]
struct Shelf {
    owner: Option<String>,
    personal: Option<Vec<Collection>>,
    feed: folia_omni::RadioFeed,
}

impl Shelf {
    fn bind(&mut self, owner: &str) -> bool {
        let changed = self.owner.as_deref().is_some_and(|id| id != owner);
        if changed {
            *self = Self::default();
        }
        self.owner = Some(owner.to_owned());
        changed
    }

    fn entries(&self) -> impl Iterator<Item = &Collection> {
        self.personal.iter().flatten().chain(&self.feed.recommended)
    }

    fn update(
        &mut self,
        playlists: Option<Vec<Collection>>,
        feed: Option<folia_omni::RadioFeed>,
    ) -> String {
        let mut note = if let Some(items) = playlists {
            let count = items.len();
            self.personal = Some(items);
            crate::ui_format!("{} · 已同步 {count} 张歌单", "{} · Playlists synced · {count}",
                chrono::Local::now().format("%H:%M")
            )
        } else if let Some(previous) = &self.personal {
            crate::ui_format!("歌单同步失败，保留上次的 {} 张", "Sync failed. Kept {} saved playlists.", previous.len())
        } else {
            crate::i18n::text("歌单同步失败，请重试", "Playlist sync failed. Try again.").to_owned()
        };
        if let Some(mut current) = feed {
            if current.partial {
                note.push_str(crate::i18n::text(" · 部分推荐未更新", " · Some recommendations are out of date"));
                if current.daily_songs.is_empty() {
                    current.daily_songs = std::mem::take(&mut self.feed.daily_songs);
                }
                if current.personal_fm.is_empty() {
                    current.personal_fm = std::mem::take(&mut self.feed.personal_fm);
                }
                if current.recommended.is_empty() {
                    current.recommended = std::mem::take(&mut self.feed.recommended);
                }
            }
            self.feed = current;
        } else {
            note.push_str(crate::i18n::text(" · 推荐未更新", " · Recommendations are out of date"));
        }
        note
    }
}

type Collections = Arc<Mutex<Shelf>>;

fn collection_key(c: &Collection) -> String {
    format!("list:{}", c.wall_id())
}

pub(super) struct SourceWorker {
    omni: Arc<Omni>,
    provider: String,
    scope: Scope,
    cache: Collections,
    covers: Arc<Semaphore>,
    job: Option<JoinHandle<()>>,
    collection: Option<JoinHandle<()>>,
    polls: Option<queue::Sender<()>>,
    // A logout must survive a switch. Only a new sign-in or restore on the
    // same service waits for its previous session to be cleared.
    closing: HashMap<String, watch::Receiver<()>>,
}

impl SourceWorker {
    pub(super) fn new(omni: Arc<Omni>, events: mpsc::Sender<Evt>, covers: Arc<Semaphore>) -> Self {
        Self {
            omni,
            provider: String::new(),
            scope: Scope {
                generation: 0,
                events,
            },
            cache: Collections::default(),
            covers,
            job: None,
            collection: None,
            polls: None,
            closing: HashMap::new(),
        }
    }

    pub(super) fn provider(&self) -> &str {
        &self.provider
    }

    pub(super) fn handle(
        &mut self,
        rt: &Runtime,
        provider: String,
        generation: u64,
        action: SourceAction,
    ) -> bool {
        if generation < self.scope.generation
            || (provider != self.provider
                && !matches!(action, SourceAction::Select | SourceAction::StartQr))
        {
            return false;
        }
        if action == SourceAction::Poll {
            if generation != self.scope.generation {
                return false;
            }
            // At most one extra tick can accumulate behind a slow request.
            if let Some(q) = &self.polls {
                let _ = q.try_send(());
            }
            return true;
        }
        if let Some(job) = self.job.take() {
            job.abort();
            // This is the dedicated command thread; wait only for cancellation,
            // never for a network reply. No old poll can persist a new session
            // after the next generation begins.
            let _ = rt.block_on(job);
        }
        if self.polls.take().is_some() {
            let _ = self.omni.cancel_login(&self.provider);
        }
        if action != SourceAction::Sync
            && let Some(task) = self.collection.take()
        {
            task.abort();
        }
        self.provider.clone_from(&provider);
        self.scope.generation = generation;
        let scope = self.scope.clone();
        if action != SourceAction::Sync {
            self.cache = Collections::default();
        }
        if action == SourceAction::CancelQr {
            return true;
        }
        if provider.is_empty() {
            scope.emit(Evt::SignedOut);
            return true;
        }
        let omni = self.omni.clone();
        if !omni.providers().iter().any(|&(id, _)| id == provider) {
            scope.error(crate::i18n::text("此版本未安装该音源", "This source isn’t installed in this build"));
            return true;
        }
        self.closing.retain(|_, gate| gate.has_changed().is_ok());
        let closing = self.closing.get(&provider).cloned();
        if action == SourceAction::Logout {
            if closing.is_some() {
                scope.error(crate::i18n::text("正在退出此音源，请稍后重试", "Signing out of this source. Try again shortly."));
                return true;
            }
            // Delete the durable credential before any network wait. Removing
            // an account and immediately closing the app must not resurrect it.
            if omni.forget_session(&provider).is_err() {
                scope.error(crate::i18n::text("系统凭据未能清除，请稍后重试", "Couldn’t remove saved credentials. Try again."));
                return true;
            }
            let (done, gate) = watch::channel(());
            self.closing.insert(provider.clone(), gate);
            rt.spawn(async move {
                let _done = done;
                let logout = omni.logout(&provider);
                tokio::pin!(logout);
                if timeout(NETWORK, &mut logout).await.is_err() {
                    scope.emit(Evt::SignedOut);
                    scope.error(crate::i18n::text("本机登录已清除，平台退出请求仍在等待响应", "Signed out on this device. Waiting for the service to confirm."));
                    // The NetEase provider releases its in-memory token after
                    // its request finishes, including on transport failures.
                    let _ = logout.await;
                } else {
                    scope.emit(Evt::SignedOut);
                }
            });
            return true;
        }
        let polls = if action == SourceAction::StartQr {
            let (tx, rx) = queue::channel(1);
            self.polls = Some(tx);
            Some(rx)
        } else {
            None
        };
        let cache = self.cache.clone();
        let covers = self.covers.clone();
        self.job = Some(rt.spawn(async move {
            if let Some(mut gate) = closing
                && timeout(NETWORK, gate.changed()).await.is_err()
            {
                scope.error(crate::i18n::text("此音源仍在退出，请稍后重试", "Still signing out. Try again shortly."));
                return;
            }
            if let Some(polls) = polls {
                if !login(&omni, &provider, &scope, polls).await {
                    let _ = omni.cancel_login(&provider);
                    return;
                }
            } else if action == SourceAction::Select {
                match omni.restore_session(&provider) {
                    Ok(true) => {}
                    Ok(false) => {
                        scope.emit(Evt::SignedOut);
                        return;
                    }
                    Err(_) => {
                        scope.error(crate::i18n::text("未能读取系统中保存的登录信息，请重新扫码", "Couldn’t read saved credentials. Scan the code again."));
                        return;
                    }
                }
            }
            sync_home(&omni, &provider, cache, &scope, covers).await;
        }));
        true
    }

    pub(super) fn open_collection(&mut self, rt: &Runtime, key: String) {
        if let Some(task) = self.collection.take() {
            task.abort();
        }
        let collection = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entries()
            .find(|c| c.provider == self.provider && collection_key(c) == key)
            .cloned();
        let Some(c) = collection else {
            self.scope.emit(Evt::Songs {
                key,
                songs: Err(crate::i18n::text("歌单已更新，请重新选择", "Playlist updated. Select it again.").into()),
            });
            return;
        };
        let omni = self.omni.clone();
        let scope = self.scope.clone();
        self.collection = Some(rt.spawn(async move {
            let songs = match timeout(Duration::from_secs(24), omni.collection_detail(&c)).await {
                Ok(Ok(detail)) => Ok(detail
                    .tracks
                    .iter()
                    .filter_map(song)
                    .filter(|track| track.provider == c.provider)
                    .collect()),
                Ok(Err(_)) => Err(crate::i18n::text("无法打开歌单，请检查登录状态", "Can’t open playlist. Check your sign-in status.").into()),
                Err(_) => Err(crate::i18n::text("读取歌单超时，请重试", "Playlist request timed out. Try again.").into()),
            };
            scope.emit(Evt::Songs { key, songs });
        }));
    }

    pub(super) fn like(&self, rt: &Runtime, provider: String, id: String, liked: bool) {
        if provider != self.provider || !valid_online_id(&provider, &id) {
            self.scope.error(crate::i18n::text("请先切换到歌曲所属的音源", "Switch to this track’s source first"));
            return;
        }
        let omni = self.omni.clone();
        let scope = self.scope.clone();
        rt.spawn(async move {
            let online = OnlineId {
                provider,
                id: id.clone(),
            };
            let ok = matches!(
                timeout(NETWORK, omni.like_song(&online, liked)).await,
                Ok(Ok(()))
            );
            scope.emit(Evt::LikeResult { id, liked, ok });
        });
    }
}

async fn login(omni: &Omni, provider: &str, scope: &Scope, mut polls: queue::Receiver<()>) -> bool {
    let mut qr = match timeout(NETWORK, omni.login_qr(provider)).await {
        Ok(Ok(qr)) if qr.width > 0 && qr.browser.is_none() && !qr.key.is_empty() => qr,
        Ok(Ok(_)) => {
            scope.error(crate::i18n::text("此平台未返回可用的扫码登录方式", "This service did not provide a sign-in code"));
            return false;
        }
        Ok(Err(e)) => {
            scope.error(&crate::ui_format!("未取得登录码 · {}，请稍后刷新", "Couldn’t get a sign-in code · {}. Refresh to retry.", issue(&e)));
            return false;
        }
        Err(_) => {
            scope.error(crate::i18n::text("获取登录二维码超时，请刷新重试", "Sign-in request timed out. Refresh the QR code."));
            return false;
        }
    };
    // The UI only needs the rendered matrix. Never expose session keys or
    // untrusted provider errors in events, logs or persisted preferences.
    let key = std::mem::take(&mut qr.key);
    scope.emit(Evt::Qr(qr));
    let deadline = Instant::now() + QR_LIFETIME;
    let mut failures = 0;
    loop {
        match timeout_at(deadline, polls.recv()).await {
            Ok(Some(())) => {}
            Ok(None) => return false,
            Err(_) => {
                scope.emit(Evt::State(LoginState::Expired));
                return false;
            }
        }
        let state = match timeout_at(
            deadline.min(Instant::now() + NETWORK),
            omni.check_login(provider, &key),
        )
        .await
        {
            Ok(Ok(state)) => state,
            _ if Instant::now() >= deadline => LoginState::Expired,
            _ if failures < 2 => {
                failures += 1;
                continue;
            }
            _ => LoginState::Failed {
                code: -1,
                message: None,
            },
        };
        failures = 0;
        match state {
            LoginState::Confirmed => {
                let saved = omni.save_session(provider).is_ok();
                scope.emit(Evt::State(LoginState::Confirmed));
                if !saved {
                    scope.error(crate::i18n::text("已登录，但本机未能保存凭据", "Signed in, but credentials couldn’t be saved on this device"));
                }
                return true;
            }
            LoginState::Waiting | LoginState::Scanned => scope.emit(Evt::State(state)),
            LoginState::Expired => {
                scope.emit(Evt::State(LoginState::Expired));
                return false;
            }
            LoginState::Failed { code, .. } => {
                scope.emit(Evt::State(LoginState::Failed {
                    code,
                    message: None,
                }));
                return false;
            }
        }
    }
}

async fn sync_home(
    omni: &Omni,
    provider: &str,
    cache: Collections,
    scope: &Scope,
    covers: Arc<Semaphore>,
) {
    let account = match timeout(NETWORK, omni.account(provider)).await {
        Ok(Ok(Some(account))) => account,
        Ok(Ok(None) | Err(OmniError::SignedOut)) => {
            *cache.lock().unwrap_or_else(|e| e.into_inner()) = Shelf::default();
            scope.emit(Evt::SignedOut);
            return;
        }
        Ok(Err(_)) => {
            scope.error(crate::i18n::text("无法读取在线账号，请检查网络或重新同步", "Couldn’t load your account. Check your connection and sync again."));
            return;
        }
        Err(_) => {
            scope.error(crate::i18n::text("同步账号超时，请稍后重试", "Account sync timed out. Try again later."));
            return;
        }
    };
    if cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .bind(&account.id)
    {
        scope.emit(Evt::AccountChanged);
    }
    scope.emit(Evt::Account {
        nickname: account.nickname,
        vip: account.vip,
    });
    let (playlists, feed, likes) = tokio::join!(
        timeout(NETWORK, omni.user_playlists(provider, &account.id)),
        timeout(NETWORK, omni.radio_feed(provider, 12)),
        timeout(NETWORK, omni.liked_song_ids(provider)),
    );
    let (sync_note, daily, fm, collections) = {
        let mut shelf = cache.lock().unwrap_or_else(|e| e.into_inner());
        let mut seen = std::collections::HashSet::new();
        let mut playlists = playlists.ok().and_then(Result::ok);
        if let Some(items) = &mut playlists {
            items.retain(|c| c.provider == provider && seen.insert(c.wall_id()));
        }
        let sync_note = shelf.update(playlists, feed.ok().and_then(Result::ok));
        let daily = shelf
            .feed
            .daily_songs
            .iter()
            .filter_map(song)
            .filter(|track| track.provider == provider)
            .collect::<Vec<_>>();
        let fm = if provider == "netease" {
            fm_songs(&shelf.feed.personal_fm)
        } else {
            vec![]
        };
        seen.clear();
        let collections = shelf
            .entries()
            .filter(|c| c.provider == provider && seen.insert(c.wall_id()))
            .cloned()
            .collect::<Vec<_>>();
        (sync_note, daily, fm, collections)
    };

    let mut lists = Vec::new();
    for (tracks, name, kind, key) in [
        (&daily, "每日推荐", ListKind::Daily, "daily"),
        (&fm, FM_TITLE, ListKind::Radar, "radar"),
    ] {
        if let Some(track) = tracks.first() {
            lists.push(OnlineList {
                name: name.into(),
                count: (kind == ListKind::Daily).then_some(tracks.len() as u32),
                kind,
                cover_key: key.into(),
                cover_url: track.cover_url.clone(),
            });
        }
    }
    for c in &collections {
        lists.push(OnlineList {
            name: c.name.clone(),
            count: c.track_count,
            kind: ListKind::Playlist,
            cover_key: collection_key(c),
            cover_url: c.cover_url.clone(),
        });
    }
    let want = lists
        .iter()
        .filter_map(|list| Some((list.cover_key.clone(), list.cover_url.clone()?)))
        .take(32)
        .collect::<Vec<_>>();
    scope.emit(Evt::Home {
        sync_note,
        daily,
        fm,
        lists,
    });
    if let Ok(Ok(Some(ids))) = likes {
        scope.emit(Evt::LikedIds(ids.into_iter().collect()));
    }

    for (key, url) in want {
        if let Ok(Ok(cover)) = timeout(NETWORK, omni.fetch_cover(&url, 256)).await
            && let Some(image) = decode_cover(cover, &covers, |path| {
                crate::visual::load_cover_file(path, 256)
            })
            .await
        {
            scope.emit(Evt::Cover { key, url, image });
        }
    }
}
