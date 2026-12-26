//! Compiled account adapters and the user's selection. No credentials,
//! QR payloads, or custom JS are stored in this preference file.
use crate::i18n::text as tr;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub(crate) struct Adapter {
    pub id: &'static str,
    pub name: &'static str,
    pub short: &'static str,
    pub mark: &'static str,
    pub color: u32,
}
impl Adapter {
    pub(crate) fn display_name(self) -> &'static str {
        tr(
            self.name,
            match self.id {
                "netease" => "NetEase Cloud Music",
                "qq" => "QQ Music",
                "kugou" => "KuGou Music",
                "bodian" => "Bodian Music",
                "qishui" => "Qishui Music",
                _ => self.name,
            },
        )
    }
    pub(crate) fn display_short(self) -> &'static str {
        tr(
            self.short,
            match self.id {
                "netease" => "NetEase",
                "qq" => "QQ Music",
                "kugou" => "KuGou",
                "bodian" => "Bodian",
                "qishui" => "Qishui",
                _ => self.short,
            },
        )
    }
}

pub(crate) const CATALOG: [Adapter; 5] = [
    Adapter {
        id: "netease",
        name: "网易云音乐",
        short: "网易云",
        mark: "云",
        color: 0xc44e48,
    },
    Adapter {
        id: "qq",
        name: "QQ 音乐",
        short: "QQ 音乐",
        mark: "Q",
        color: 0x218961,
    },
    Adapter {
        id: "kugou",
        name: "酷狗音乐",
        short: "酷狗",
        mark: "K",
        color: 0x4478bc,
    },
    Adapter {
        id: "bodian",
        name: "波点音乐",
        short: "波点",
        mark: "波",
        color: 0x258684,
    },
    Adapter {
        id: "qishui",
        name: "汽水音乐",
        short: "汽水",
        mark: "汽",
        color: 0x675ab9,
    },
];

pub(crate) fn find(id: &str) -> Option<Adapter> {
    CATALOG.into_iter().find(|a| a.id == id)
}
/// Keep historical download paths independent of the current UI language.
pub(crate) fn storage_name(id: &str) -> &'static str {
    find(id).map_or("在线音乐", |a| a.name)
}

pub fn name(id: &str) -> &'static str {
    find(id).map_or(tr("在线音乐", "Online music"), Adapter::display_name)
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Clone)]
#[serde(default)]
pub(crate) struct Selection {
    pub relay: bool,
    pub richer_lyrics: bool,
    pub combined_search: bool,
    pub added: Vec<String>,
    /// When enabled, added is the user's priority order, independent of login.
    pub ordered: bool,
    pub active: String,
}
impl Default for Selection {
    fn default() -> Self {
        Self {
            relay: true,
            richer_lyrics: true,
            combined_search: true,
            added: vec!["netease".into()],
            ordered: false,
            active: "netease".into(),
        }
    }
}
impl Selection {
    pub fn load(profile: Option<&Path>) -> Self {
        let Some(mut saved) = profile
            .and_then(|dir| std::fs::read(dir.join("music-sources.json")).ok())
            .and_then(|data| serde_json::from_slice::<Self>(&data).ok())
        else {
            return Self::default();
        };
        let mut seen = std::collections::HashSet::new();
        saved
            .added
            .retain(|id| find(id).is_some() && seen.insert(id.clone()));
        saved.reconcile();
        saved
    }
    pub fn providers(&self) -> Vec<String> {
        // Login restoration expects the current account first.
        let mut list = self.added.clone();
        list.sort_by_key(|s| s != &self.active);
        list
    }
    pub fn ranked(&self) -> Vec<String> {
        if self.ordered {
            self.added.clone()
        } else {
            self.providers()
        }
    }
    pub fn priority(&self, provider: &str) -> usize {
        if !self.ordered && provider == self.active {
            return 0;
        }
        self.added
            .iter()
            .position(|id| id == provider)
            .map_or(usize::MAX, |i| i + 1)
    }
    pub fn raise(&mut self, provider: &str) -> bool {
        let Some(i) = self
            .ranked()
            .iter()
            .position(|id| id == provider)
            .filter(|&i| i > 0)
        else {
            return false;
        };
        self.move_to(provider, i - 1)
    }
    /// Freeze the order currently shown, without switching the signed-in source.
    pub fn move_to(&mut self, provider: &str, destination: usize) -> bool {
        let mut order = self.ranked();
        let Some(index) = order.iter().position(|id| id == provider) else {
            return false;
        };
        if destination >= order.len() || (index == destination && self.ordered) {
            return false;
        }
        let source = order.remove(index);
        order.insert(destination, source);
        self.added = order;
        self.ordered = true;
        true
    }
    pub fn search_targets(&self, single: Option<&str>) -> Vec<String> {
        if let Some(p) = single.filter(|p| self.added.iter().any(|s| s == p)) {
            return vec![p.into()];
        }
        self.ranked()
    }
    pub fn lyric_targets(&self) -> Vec<String> {
        if self.richer_lyrics {
            self.providers()
        } else {
            self.providers().into_iter().take(1).collect()
        }
    }
    fn reconcile(&mut self) {
        if !self.added.contains(&self.active) {
            self.active = self.added.first().cloned().unwrap_or_default();
        }
    }
    pub fn select(&mut self, id: &str) -> bool {
        if find(id).is_none() || id == self.active {
            return false;
        }
        if !self.added.iter().any(|s| s == id) {
            self.added.push(id.into());
        }
        self.active = id.into();
        true
    }
    pub fn remove_active(&mut self) {
        self.added.retain(|s| s != &self.active);
        self.reconcile();
    }
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.flush()?;
        file.persist(dir.join("music-sources.json"))
            .map_err(|e| e.error)?;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Disconnect {
    Logout,
    Remove,
}

#[derive(Default)]
pub(crate) enum SyncStatus {
    #[default]
    Idle,
    Loading,
    Complete(String),
}

impl SyncStatus {
    pub fn running(&self) -> bool {
        matches!(self, Self::Loading)
    }

    pub fn note(&self) -> Option<&str> {
        match self {
            Self::Idle => None,
            Self::Loading => Some(tr("正在同步歌单…", "Syncing playlists…")),
            Self::Complete(note) => Some(note),
        }
    }
}

#[derive(Default)]
pub(crate) enum CollectionLoad {
    #[default]
    Ready,
    Loading,
    Failed(String),
}

#[derive(Default)]
pub(crate) struct Sources {
    pub selection: Selection,
    /// In-memory labels from this process only. Never persist an account name.
    pub last_account: std::collections::HashMap<String, String>,
    pub generation: u64,
    pub confirm: Option<Disconnect>,
    pub pending: Option<Disconnect>,
    pub message: Option<String>,
    pub sync: SyncStatus,
    pub collection_key: Option<String>,
    pub collection_load: CollectionLoad,
    pub plugins: crate::source_plugins::Snapshot,
    pub pending_file: Option<PathBuf>,
    pub removing_plugin: Option<String>,
    pub plugin_busy: bool,
    pub waiting_for_code: bool,
}
impl Sources {
    pub fn load(profile: Option<&Path>) -> Self {
        Self {
            selection: Selection::load(profile),
            ..Self::default()
        }
    }
    pub fn next_generation(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }
    pub fn active(&self) -> &str {
        &self.selection.active
    }
    pub fn current(&self) -> Option<Adapter> {
        find(self.active())
    }
    pub fn name(&self) -> &'static str {
        self.current()
            .map_or(tr("未添加音源", "No sources"), Adapter::display_name)
    }
    pub fn note_account(&mut self, nickname: &str) {
        let id = self.active().to_string();
        self.last_account.insert(id, nickname.to_owned());
    }
    pub fn account_label(&self, id: &str) -> Option<String> {
        self.last_account.get(id).map(|nickname| {
            if nickname.trim().is_empty() {
                tr("已登录", "Signed in").into()
            } else {
                crate::ui_format!("上次登录 · {nickname}", "Last account · {nickname}")
            }
        })
    }
    pub fn scan_hint(&self) -> String {
        let app = if self.active() == "qishui" {
            tr("抖音", "Douyin")
        } else {
            self.name()
        };
        crate::ui_format!("请用{app} App 扫码", "Scan with the {app} app")
    }
    pub fn short(&self) -> &'static str {
        self.current()
            .map_or(tr("在线", "Online"), Adapter::display_short)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinning_or_lowering_a_source_preserves_the_active_account_and_other_ranks() {
        let mut selection = Selection::default();
        selection.select("qq");
        selection.select("kugou");
        assert!(selection.move_to("kugou", 0));
        assert!(selection.ordered);
        assert!(!selection.move_to("kugou", 0));
        assert!(selection.move_to("qq", 0));
        assert_eq!(selection.ranked(), ["qq", "kugou", "netease"]);
        assert!(selection.move_to("kugou", 2));
        assert_eq!(selection.ranked(), ["qq", "netease", "kugou"]);
        assert_eq!(selection.providers(), ["kugou", "qq", "netease"]);
        assert!(!selection.move_to("bodian", 0));
        assert!(!selection.move_to("qq", 3));
        assert_eq!(selection.active, "kugou");
    }

    #[test]
    fn manual_priority_survives_login_changes_without_switching_accounts() {
        let root = tempfile::tempdir().unwrap();
        let mut s = Selection::default();
        s.select("qq");
        s.select("kugou");
        assert!(s.raise("netease"));
        assert_eq!(s.providers()[0], "kugou");
        s.select("qq");
        s.save(root.path()).unwrap();
        let s = Selection::load(Some(root.path()));
        assert_eq!(s.providers()[0], "qq");
        assert_eq!(s.search_targets(None), ["netease", "kugou", "qq"]);
        assert_eq!(s.search_targets(Some("qq")), ["qq"]);
        assert!(s.priority("netease") < s.priority("qq"));
    }
    #[test]
    #[ignore = "live anonymous service availability, no keyring or confirmation"]
    fn anonymous_adapter_probe() {
        let tmp = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            use tokio::time::{Duration, timeout};
            let omni = std::sync::Arc::new(
                folia_omni::Omni::new(tmp.path().to_owned(), "forma-temporary-probe".into())
                    .unwrap(),
            );
            let mut tasks = Vec::new();
            for a in CATALOG {
                let omni = omni.clone();
                tasks.push(tokio::spawn(async move {
                    let limit = Duration::from_secs(14);
                    let qr = match timeout(limit, omni.login_qr(a.id)).await {
                        Ok(Ok(q))
                            if q.width >= 21
                                && q.modules.len() == q.width * q.width
                                && !q.key.is_empty()
                                && q.browser.is_none() =>
                        {
                            "ready"
                        }
                        Ok(Ok(_)) => "unsupported",
                        Ok(Err(error)) => crate::netease::issue(&error),
                        Err(_) => "timeout",
                    };
                    let _ = omni.cancel_login(a.id);
                    let results = match timeout(limit, omni.search(a.id, "夜曲", 4, 0)).await {
                        Ok(Ok(page)) => {
                            assert!(page.items.iter().all(|t| {
                                t.online.as_ref().is_some_and(|o| o.provider == a.id)
                            }));
                            if page.items.is_empty() {
                                "empty"
                            } else {
                                "ready"
                            }
                        }
                        Ok(Err(error)) => crate::netease::issue(&error),
                        Err(_) => "timeout",
                    };
                    println!("{} qr={} search={}", a.id, qr, results);
                }));
            }
            for task in tasks {
                task.await.unwrap();
            }
        });
    }
    #[test]
    fn first_launch_keeps_legacy_provider_and_explicit_empty_stays_empty() {
        let temp = tempfile::tempdir().unwrap();
        let load = || Selection::load(Some(temp.path()));
        let mut settings = load();
        assert_eq!(settings.active, "netease");
        assert!(!settings.select("unknown"));
        assert!(settings.select("qq"));
        assert!(settings.select("netease"));
        assert_eq!(settings.added, ["netease", "qq"]);
        settings.save(temp.path()).unwrap();
        assert_eq!(settings, load());
        settings.remove_active();
        assert_eq!(settings.active, "qq");
        settings.remove_active();
        settings.save(temp.path()).unwrap();
        assert!(load().active.is_empty() && load().added.is_empty());
    }
    #[test]
    fn catalog_tracks_real_adapters_and_deduplicates_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let omni = folia_omni::Omni::new(tmp.path().to_owned(), "forma-test".into()).unwrap();
        for a in CATALOG {
            assert!(
                omni.platforms().iter().any(|p| p.available && p.id == a.id),
                "{}",
                a.id
            );
        }
        Selection {
            active: "x".into(),
            added: vec!["kugou".into(), "x".into(), "kugou".into()],
            ..Default::default()
        }
        .save(tmp.path())
        .unwrap();
        let clean = Selection::load(Some(tmp.path()));
        assert_eq!(clean.active, "kugou");
        assert_eq!(clean.added, ["kugou"]);
    }
}
