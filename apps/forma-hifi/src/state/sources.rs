use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netease::{Evt, Worker};
    use gpui::TestAppContext;
    use std::sync::mpsc;

    #[gpui::test]
    fn scoped_source_search_never_switches_accounts_or_forwards_a_local_query(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
        app.update(cx, |s, cx| {
            s.sources.selection.select("qq");
            s.search = "private local query".into();
            s.search_input.update(cx, |field, cx| field.set_query("private local query", cx));
            s.search_source("not-added", cx);
            assert!(!s.search_open);
            assert_eq!(s.search, "private local query");
            let generation = s.sources.generation;
            s.search_source("netease", cx);
            assert_eq!(s.sources.active(), "qq");
            assert_eq!(s.sources.generation, generation);
            assert_eq!(s.results.single.as_deref(), Some("netease"));
            assert_eq!(s.search_scope, SearchScope::Online);
            assert!(s.search.is_empty() && s.search_input.read(cx).value().is_empty());
        });
    }

    #[gpui::test]
    fn sync_rebinds_details_and_ignores_late_errors(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
        let (tx, requests) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let (playback, _) = mpsc::channel();
        let home = |keys: &[&str]| Evt::Home {
            sync_note: "已同步".into(),
            daily: Vec::new(),
            fm: Vec::new(),
            lists: keys
                .iter()
                .map(|&key| netease::OnlineList {
                    cover_key: key.into(),
                    name: format!("歌单 {key}"),
                    count: None,
                    kind: netease::ListKind::Playlist,
                    cover_url: None,
                })
                .collect(),
        };
        app.update(cx, |s, cx| {
            s.netease = Some(Worker::fixture(tx, playback, rx));
            events.send(home(&["a", "b"])).unwrap();
            s.pump_netease(0., cx);
            s.refresh_login(cx);
            s.refresh_login(cx);
            assert!(matches!(requests.try_recv(), Ok(Req::Source { action: SourceAction::Sync, .. })));
            assert!(requests.try_recv().is_err() && s.sources.sync.running());
            s.hub_playlist = Some(1);
            s.sources.collection_key = Some("b".into());
            events.send(home(&["b", "a"])).unwrap();
            events
                .send(Evt::Songs {
                    key: "a".into(),
                    songs: Err("过时错误".into()),
                })
                .unwrap();
            s.pump_netease(0., cx);
            assert_eq!(s.hub_playlist, Some(0));
            assert_eq!(s.online_title, "歌单 b");
            assert!(matches!(s.sources.collection_load, CollectionLoad::Loading));
            assert!(matches!(requests.try_recv(), Ok(Req::OpenCollection(key)) if key == "b"));
            events
                .send(Evt::Songs {
                    key: "b".into(),
                    songs: Err("超时".into()),
                })
                .unwrap();
            s.pump_netease(0., cx);
            assert!(matches!(&s.sources.collection_load, CollectionLoad::Failed(error) if error == "超时"));
            assert!(s.login_confirmed && s.sources.message.is_none());
            s.request_collection();
            assert!(matches!(s.sources.collection_load, CollectionLoad::Loading));
            assert!(matches!(requests.try_recv(), Ok(Req::OpenCollection(key)) if key == "b"));
            events.send(home(&["a"])).unwrap();
            let song = crate::catalog::fixture("netease", "1", "留声", "南", 140.);
            events
                .send(Evt::Songs {
                    key: "b".into(),
                    songs: Ok(vec![song]),
                })
                .unwrap();
            s.pump_netease(0., cx);
            assert!(s.hub_playlist.is_none() && s.online_songs.is_empty());
            assert!(s.sources.collection_key.is_none());
        });
    }

    #[gpui::test]
    fn switch_cancel_and_remove_respect_session_boundaries(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
        let (tx, requests) = mpsc::channel();
        let (answer, rx) = mpsc::channel();
        let (playback, _) = mpsc::channel();
        let event = |generation, e| {
            answer
                .send(Evt::Scoped {
                    generation,
                    event: Box::new(e),
                })
                .unwrap()
        };
        let expect = |name: &str, action: SourceAction| {
            let Req::Source {
                provider,
                generation,
                action: actual,
            } = requests.try_recv().expect("provider command")
            else {
                panic!("expected source action");
            };
            assert_eq!(actual, action);
            assert_eq!(name, provider);
            generation
        };
        app.update(cx, |s, cx| {
            s.netease = Some(Worker::fixture(tx, playback, rx));
            s.restore_online_session(
                netease::OnlineSong {
                    provider: "netease".into(),
                    id: "42".into(),
                    title: "夏日".into(),
                    artist: "测试".into(),
                    album: String::new(),
                    album_id: None,
                    duration: 60.,
                    cover_url: None,
                },
                0.,
                cx,
            );
            s.liked_online_ids.insert("42".to_owned());
            s.select_source("qq", cx);
            let first = expect("qq", SourceAction::Select);
            assert_eq!(s.online_queue[0].provider, "netease");
            assert!(!s.current_platform_like(Some("netease"), "42"));
            event(
                0,
                Evt::Account {
                    nickname: "stale".into(),
                    vip: true,
                },
            );
            event(first, Evt::SignedOut);
            s.pump_netease(0., cx);
            assert!(!s.login_confirmed && s.online_home.is_none());
            s.open_login(cx);
            let attempt = expect("qq", SourceAction::StartQr);
            s.close_login(cx);
            let cancel = expect("qq", SourceAction::CancelQr);
            assert!(cancel > attempt && attempt > first);
            event(
                attempt,
                Evt::Account {
                    nickname: "cancelled".into(),
                    vip: true,
                },
            );
            s.pump_netease(0., cx);
            assert!(!s.login_confirmed && s.online_home.is_none());
            s.open_login(cx);
            let fresh = expect("qq", SourceAction::StartQr);
            event(
                fresh,
                Evt::Account {
                    nickname: "new".into(),
                    vip: false,
                },
            );
            s.pump_netease(0., cx);
            assert_eq!(s.online_home.as_ref().unwrap().nickname, "new");
            s.close_login(cx);
            s.disconnect_source(Disconnect::Logout, cx);
            assert!(requests.try_recv().is_err());
            s.disconnect_source(Disconnect::Logout, cx);
            event(expect("qq", SourceAction::Logout), Evt::SignedOut);
            s.pump_netease(0., cx);
            assert_eq!(s.sources.active(), "qq");
            assert!(s.sources.last_account.is_empty() && !s.login_confirmed);
            s.disconnect_source(Disconnect::Remove, cx);
            s.disconnect_source(Disconnect::Remove, cx);
            event(expect("qq", SourceAction::Logout), Evt::SignedOut);
            s.pump_netease(0., cx);
            expect("netease", SourceAction::Select);
            assert_eq!(s.sources.selection.added, ["netease"]);
            assert_eq!(s.online_queue[0].id, "42");
        });
    }
}
use crate::music_sources::{Disconnect, Sources};
use crate::netease::{Req, SourceAction};
use crate::source_plugins::Command;

impl AppState {
    pub(super) fn source_worker(library: &std::path::Path, sources: &Sources) -> netease::Worker {
        let dir = app_profile_dir()
            .map(|p| p.join("source-plugins"))
            .unwrap_or_default();
        netease::spawn(
            library.join(".forma-online"),
            sources.selection.providers(),
            dir,
        )
    }

    pub(crate) fn search_source(&mut self, provider: &str, cx: &mut Context<Self>) {
        if self.sources.pending.is_some()
            || !self.sources.selection.added.iter().any(|id| id == provider)
        {
            return;
        }
        // Do not send a previous (possibly local) search to a different service.
        self.search.clear();
        self.search_input.update(cx, |field, cx| field.set_query("", cx));
        self.open_search_from(false, cx);
        self.search_scope = SearchScope::Online;
        self.results.single = Some(provider.to_owned());
        self.search_changed(cx);
    }
    pub(crate) fn persist_sources(&mut self) {
        if let Some(dir) = app_profile_dir() {
            if self.sources.selection.save(&dir).is_err() {
                self.sources.message = Some(crate::i18n::text("本次更改仅在当前窗口生效，音源设置未能保存", "Source settings couldn’t be saved. Changes apply only to this window.").into());
            }
        }
    }
    pub(crate) fn change_source_priority(&mut self, provider: Option<&str>, cx: &mut Context<Self>) {
        if self.sources.pending.is_some() {
            return;
        }
        if let Some(id) = provider {
            if !self.sources.selection.raise(id) {
                return;
            }
        } else {
            self.sources.selection.ordered = false;
        }
        self.priority_changed(cx);
    }
    pub(crate) fn position_source(&mut self, provider: &str, destination: usize, cx: &mut Context<Self>) {
        if self.sources.pending.is_none() && self.sources.selection.move_to(provider, destination) {
            self.priority_changed(cx);
        }
    }
    fn priority_changed(&mut self, cx: &mut Context<Self>) {
        self.persist_sources();
        self.studio.favorites_changed();
        if self.search_open && self.results.single.is_none() {
            self.search_generation = self.search_generation.wrapping_add(1);
            self.commit_search(cx);
        }
        cx.notify();
    }
    fn send_source(&mut self, action: SourceAction) {
        let generation = self.sources.generation;
        self.login_send(Req::Source {
            provider: self.sources.active().to_owned(),
            generation,
            action,
        });
    }
    pub(crate) fn request_collection(&mut self) {
        let Some(key) = self.sources.collection_key.clone() else {
            return;
        };
        self.sources.collection_load = CollectionLoad::Loading;
        self.online_status = crate::i18n::text("正在加载歌单…", "Loading playlist…").into();
        if !self
            .netease
            .as_ref()
            .is_some_and(|worker| worker.tx.send(Req::OpenCollection(key)).is_ok())
        {
            self.sources.collection_load = CollectionLoad::Failed(crate::i18n::text("音乐源服务不可用", "Music service unavailable").into());
        }
    }

    pub(super) fn refresh_collection(&mut self) {
        let Some(key) = self.sources.collection_key.as_ref() else {
            return;
        };
        let slot = self
            .online_home
            .as_ref()
            .and_then(|home| home.lists.iter().position(|list| &list.cover_key == key));
        self.rebind_playlist(slot);
        let (Some(home), Some(slot)) = (&self.online_home, slot) else {
            self.sources.collection_key = None;
            self.sources.collection_load = CollectionLoad::Ready;
            self.online_songs.clear();
            self.online_title.clear();
            self.online_sel = None;
            self.browsing_fm = false;
            self.online_open = false;
            self.recommendation_leave = None;
            return;
        };
        let list = &home.lists[slot];
        self.online_title = list.display_name().to_owned();
        self.online_sel = None;
        match list.kind {
            netease::ListKind::Daily => self.online_songs.clone_from(&home.daily),
            netease::ListKind::Radar => self.online_songs.clone_from(&home.fm),
            netease::ListKind::Playlist if self.hub_playlist.is_some() || self.online_open => {
                self.request_collection();
            }
            _ => {}
        }
    }

    pub(super) fn clear_source_views(&mut self) {
        self.cancel_playlist_repair();
        self.sources.sync = SyncStatus::Idle;
        self.sources.collection_key = None;
        self.sources.collection_load = CollectionLoad::Ready;
        self.rebind_playlist(None);
        self.stop_personal_fm();
        self.studio.reset_sources();
        self.online_home = None;
        self.online_songs.clear();
        self.browsing_fm = false;
        self.online_sel = None;
        self.recommendation_leave = None;
        self.online_title.clear();
        self.online_covers.retain(|k, _| k == "now");
        self.liked_online_ids.clear();
        self.login_confirmed = false;
        self.login_qr = None;
        self.sources.waiting_for_code = false;
        self.sources.confirm = None;
        self.sources.message = None;
        self.online_status = if self.sources.active().is_empty() {
            crate::i18n::text("尚未添加音乐源", "No music sources added").into()
        } else {
            crate::ui_format!("登录{}后同步歌单", "Sign in to {} to sync playlists", self.sources.name())
        };
        self.login_status = self.online_status.clone();
        self.search_debounce = None;
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_online.clear();
        self.results.clear();
        self.results.single =
            (!self.sources.selection.combined_search).then(|| self.sources.active().to_owned());
        self.search_loading = false;
        self.search_error = None;
        if matches!(self.search_selected, Some(SearchSelection::Online(_))) {
            self.search_selected = None;
        }
        let lyrics = &mut self.lyric_sources;
        lyrics.search_serial = lyrics.search_serial.wrapping_add(1);
        lyrics.searching = false;
        lyrics.candidates.clear();
        // The queue and current decoder carry provider-qualified IDs. Leave
        // the running song and its actual lyric track alone on a switch.
    }

    fn activate_selection(&mut self, cx: &mut Context<Self>) {
        self.clear_source_views();
        self.persist_sources();
        self.sources.next_generation();
        if self.sources.current().is_some() {
            self.login_status = crate::i18n::text("正在检查登录状态…", "Checking sign-in status…").into();
        }
        self.send_source(SourceAction::Select);
        if self.search_open {
            self.commit_search(cx);
        }
        cx.notify();
    }

    pub(crate) fn select_source(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.sources.pending.is_none() && self.sources.selection.select(id) {
            self.activate_selection(cx);
        }
    }
    pub(crate) fn disconnect_source(&mut self, action: Disconnect, cx: &mut Context<Self>) {
        if self.sources.pending.is_some() || self.sources.active().is_empty() {
            return;
        }
        if self.sources.confirm != Some(action) {
            self.sources.confirm = Some(action);
            cx.notify();
            return;
        }
        self.sources.confirm = None;
        self.sources.pending = Some(action);
        self.cancel_playlist_repair();
        let provider = self.sources.active();
        let _ = self.downloads.pause_matching(|job| job.target.provider() == provider);
        self.sources.next_generation();
        self.login_qr = None;
        self.sources.waiting_for_code = false;
        self.login_status = crate::i18n::text("正在退出账号…", "Signing out…").into();
        self.send_source(SourceAction::Logout);
        cx.notify();
    }
    pub(super) fn signed_out(&mut self, cx: &mut Context<Self>) {
        self.sources
            .last_account
            .remove(&self.sources.selection.active);
        let pending = self.sources.pending.take();
        if pending == Some(Disconnect::Remove) {
            self.sources.selection.remove_active();
            self.activate_selection(cx);
        } else {
            if pending.is_some() || self.login_confirmed || self.online_home.is_some() {
                self.clear_source_views();
                if self.search_open {
                    self.commit_search(cx);
                }
            }
            self.login_confirmed = false;
            self.login_status = if self.sources.active().is_empty() {
                crate::i18n::text("请选择一个音乐源", "Choose a music source").into()
            } else {
                crate::i18n::text("未登录", "Signed out").into()
            };
        }
    }
    pub fn open_login(&mut self, cx: &mut Context<Self>) {
        if self.sources.pending.is_some() {
            return;
        }
        self.login_open = true;
        if !self.login_confirmed
            && self.login_qr.is_none()
            && !self.sources.waiting_for_code
            && !self.sources.active().is_empty()
        {
            self.refresh_login(cx);
        }
        cx.notify();
    }
    pub fn refresh_login(&mut self, cx: &mut Context<Self>) {
        if self.sources.active().is_empty()
            || self.sources.pending.is_some()
            || self.sources.sync.running()
        {
            return;
        }
        self.login_qr = None;
        self.sources.message = None;
        if self.login_confirmed {
            self.sources.sync = SyncStatus::Loading;
            self.send_source(SourceAction::Sync);
        } else {
            self.login_status = crate::i18n::text("正在获取二维码…", "Loading QR code…").into();
            self.sources.waiting_for_code = true;
            self.sources.next_generation();
            self.send_source(SourceAction::StartQr);
        }
        cx.notify();
    }
    pub fn close_login(&mut self, cx: &mut Context<Self>) {
        self.login_open = false;
        if !self.login_confirmed && (self.sources.waiting_for_code || self.login_qr.is_some()) {
            self.sources.next_generation();
            self.send_source(SourceAction::CancelQr);
            self.login_status = crate::i18n::text("未登录", "Signed out").into();
        }
        self.sources.waiting_for_code = false;
        self.login_qr = None;
        cx.notify();
    }
    pub(crate) fn pick_source_plugin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sources.plugin_busy {
            return;
        }
        let selected = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::text("选择本地 LX 脚本", "Choose a local LX script").into()),
        });
        cx.spawn_in(window, async move |weak, cx| {
            let Ok(Ok(Some(paths))) = selected.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = weak.update(cx, |s, cx| {
                s.sources.plugins.message = None;
                s.sources.removing_plugin = None;
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("js"))
                {
                    s.sources.pending_file = Some(path);
                } else {
                    s.sources.pending_file = None;
                    s.sources.plugins.message = Some(crate::i18n::text("请选择 .js 格式的本地 LX 音源插件", "Select an LX source plugin saved as a .js file").into());
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(crate) fn plugin_action(&mut self, action: Command, cx: &mut Context<Self>) {
        if self.sources.plugin_busy {
            return;
        }
        self.sources.plugin_busy = true;
        self.sources.removing_plugin = None;
        self.sources.pending_file = None;
        self.sources.plugins.message = None;
        self.login_send(Req::Plugins(action));
        cx.notify();
    }
    pub(crate) fn current_platform_like(&self, provider: Option<&str>, id: &str) -> bool {
        provider == Some(self.sources.active()) && self.liked_online_ids.contains(id)
    }
}
