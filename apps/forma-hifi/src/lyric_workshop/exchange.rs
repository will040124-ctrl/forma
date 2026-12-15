use super::*;
use gpui::{PathPromptOptions, Window};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
pub(super) enum Export {
    Lrc,
    Ttml,
    Scene,
}

pub(super) fn stamp(t: f64) -> String {
    let ms = (t.max(0.) * 1000.).round() as u64;
    format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

fn lrc(lyrics: &LoadedLyrics) -> String {
    let mut out = String::new();
    for l in &lyrics.lines {
        if l.text == folia_core::INTERLUDE_TEXT && l.song_part.is_none() {
            continue;
        }
        let _ = write!(out, "[{}]", stamp(l.start));
        if lyrics.word_timed {
            for (a, _, text) in glyph_clock(l) {
                let _ = write!(out, "<{}>{}", stamp(a), text);
            }
            let _ = write!(out, "<{}>", stamp(l.end));
        } else {
            out.push_str(&l.text);
        }
        out.push('\n');
    }
    out
}

fn xml(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn span(out: &mut String, start: f64, end: f64, text: &str) {
    if text.trim().is_empty() {
        out.push_str(text);
        return;
    }
    let _ = write!(
        out,
        r#"<span begin="{start:.3}s" end="{end:.3}s">{}</span>"#,
        xml(text)
    );
}

fn alternatives(out: &mut String, tr: Option<&str>, rom: Option<&str>) {
    for (role, value) in [("x-translation", tr), ("x-roman", rom)] {
        if let Some(text) = value {
            let _ = write!(out, r#"<span ttm:role="{role}">{}</span>"#, xml(text));
        }
    }
}

fn ttml(lyrics: &LoadedLyrics) -> String {
    let mut out = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xmlns:itunes="http://music.apple.com/lyric-ttml-internal">
<body>
"#,
    );
    let mut group = None;
    for l in &lyrics.lines {
        if l.text == folia_core::INTERLUDE_TEXT && l.song_part.is_none() {
            continue;
        }
        let part = l
            .song_part
            .as_deref()
            .unwrap_or(if l.is_chorus { "Chorus" } else { "" });
        let block = Some((l.block_index, part));
        if group != block {
            if group.is_some() {
                out.push_str("</div>\n");
            }
            out.push_str("<div");
            if !part.is_empty() {
                let _ = write!(out, r#" itunes:song-part="{}""#, xml(part));
            }
            out.push_str(">\n");
            group = block;
        }
        let _ = write!(out, r#"<p begin="{:.3}s" end="{:.3}s""#, l.start, l.end);
        if let Some(id) = &l.agent_id {
            let _ = write!(out, r#" ttm:agent="{}""#, xml(id));
        }
        out.push('>');
        if lyrics.word_timed {
            for (a, b, t) in glyph_clock(l) {
                span(&mut out, a, b, &t);
            }
        } else {
            out.push_str(&xml(&l.text));
        }
        alternatives(
            &mut out,
            l.translation.as_deref(),
            l.romanization.as_deref(),
        );
        for bg in &l.background_vocals {
            let _ = write!(
                out,
                r#"<span ttm:role="x-bg" begin="{:.3}s" end="{:.3}s""#,
                bg.start, bg.end
            );
            if let Some(id) = &bg.agent_id {
                let _ = write!(out, r#" ttm:agent="{}""#, xml(id));
            }
            out.push('>');
            if bg.words.is_empty() {
                out.push_str(&xml(&bg.text));
            }
            for w in &bg.words {
                span(&mut out, w.start, w.end, &w.text);
            }
            alternatives(
                &mut out,
                bg.translation.as_deref(),
                bg.romanization.as_deref(),
            );
            out.push_str("</span>");
        }
        if l.background_vocals.is_empty() && !l.background.is_empty() {
            out.push_str(r#"<span ttm:role="x-bg">"#);
            for (a, b, t) in &l.background {
                span(&mut out, *a, *b, t);
            }
            out.push_str("</span>");
        }
        out.push_str("</p>\n");
    }
    if group.is_some() {
        out.push_str("</div>\n");
    }
    out.push_str("</body>\n</tt>\n");
    out
}

// A shareable file contains no audio paths, lyrics or user identifiers.
// Framing is applied only when the recipient uses the same sequence of lines.
#[derive(Serialize, Deserialize)]
struct Arrangement {
    format: String,
    scene: SavedScene,
    element: MadElement,
    text_sha256: String,
    shots: Vec<Option<Framing>>,
}

fn fingerprint(lyrics: &LoadedLyrics) -> String {
    let mut h = Sha256::new();
    for l in &lyrics.lines {
        h.update(l.text.trim().as_bytes());
        h.update([0]);
    }
    format!("{:x}", h.finalize())
}

impl Arrangement {
    fn new(d: &Draft) -> Self {
        Self {
            format: "forma.scene/1".into(),
            scene: d.scene.clone(),
            element: d.element,
            text_sha256: fingerprint(&d.lyrics),
            shots: d.lyrics.lines.iter().map(|l| l.framing).collect(),
        }
    }

    fn apply(self, d: &mut Draft) -> bool {
        d.scene = self.scene;
        d.element = self.element;
        d.edit_scene = true;
        let same =
            self.shots.len() == d.lyrics.lines.len() && self.text_sha256 == fingerprint(&d.lyrics);
        if same
            && d.lyrics
                .lines
                .iter()
                .map(|l| l.framing)
                .ne(self.shots.iter().copied())
        {
            for (line, shot) in Arc::make_mut(&mut d.lyrics)
                .lines
                .iter_mut()
                .zip(self.shots)
            {
                line.framing = shot;
            }
        }
        same
    }
}

enum Import {
    Lyrics(SavedLyrics),
    Scene(Arrangement),
}

#[cfg(test)]
mod tests {
    use super::super::tests::sample;
    use super::*;

    #[test]
    fn ttml_and_lrc_roundtrip_without_overwriting_files() {
        let lyrics = sample();
        let temp = tempfile::tempdir().unwrap();
        for (ext, text) in [("lrc", lrc(&lyrics)), ("ttml", ttml(&lyrics))] {
            let p = temp.path().join(format!("roundtrip.{ext}"));
            create(&p, text.as_bytes()).unwrap();
            assert!(create(&p, b"do not overwrite").is_err());
            let Import::Lyrics(result) = read(&p).unwrap() else {
                panic!()
            };
            let line = &result.lyrics.lines[0];
            assert!(result.lyrics.word_timed);
            assert_eq!(line.text, "风起");
            assert_eq!(line.words[1].0, 2.);
            if ext == "ttml" {
                assert_eq!(line.translation.as_deref(), Some("Rise & soar"));
                assert_eq!(line.background_vocals[0].agent_id.as_deref(), Some("v2"));
                assert!(line.is_chorus);
            }
        }
    }

    #[test]
    fn arrangements_share_direction_without_lyrics_or_misplacing_other_versions() {
        let lyric = sample();
        let mut source = Draft {
            lyrics: Arc::new(lyric.clone()),
            element: MadElement::Orbit,
            ..Default::default()
        };
        Arc::make_mut(&mut source.lyrics).lines[0].framing = Some(Framing::Close);
        let text = serde_json::to_string(&Arrangement::new(&source)).unwrap();
        assert!(!text.contains("风起"));
        let mut target = Draft {
            lyrics: Arc::new(lyric),
            ..Default::default()
        };
        assert!(
            serde_json::from_str::<Arrangement>(&text)
                .unwrap()
                .apply(&mut target)
        );
        assert_eq!(target.lyrics.lines[0].framing, Some(Framing::Close));
        let l = &mut Arc::make_mut(&mut target.lyrics).lines[0];
        l.text = "另一版本".into();
        l.framing = None;
        assert!(
            !serde_json::from_str::<Arrangement>(&text)
                .unwrap()
                .apply(&mut target)
        );
        assert_eq!(target.lyrics.lines[0].framing, None);
        assert_eq!(target.element, MadElement::Orbit);
    }
}

fn read(path: &Path) -> Result<Import, String> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return crate::lyric_sources::import_file(path).map(Import::Lyrics);
    }
    let mut bytes = vec![];
    let limit = 2 * 1024 * 1024;
    File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|_| "无法打开配置文件")?;
    if bytes.len() as u64 > limit {
        return Err("配置文件过大".into());
    }
    let data: Arrangement = serde_json::from_slice(&bytes).map_err(|_| "无法识别此演出配置")?;
    if data.format != "forma.scene/1" || data.scene.performance.version > 2 {
        return Err("不支持此编排版本".into());
    }
    Ok(Import::Scene(data))
}

fn create(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut f = tempfile::NamedTempFile::new_in(path.parent().ok_or("无效的输出目录")?)
        .map_err(|_| "无法写入目录")?;
    f.write_all(bytes)
        .and_then(|_| f.as_file().sync_all())
        .map_err(|_| "导出失败")?;
    f.persist_noclobber(path).map_err(|err| {
        if err.error.kind() == std::io::ErrorKind::AlreadyExists {
            "文件已经存在，请换一个名称"
        } else {
            "不能创建文件"
        }
    })?;
    Ok(())
}

impl AppState {
    pub(super) fn workshop_import(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.workshop.serial = self.workshop.serial.wrapping_add(1);
        let serial = self.workshop.serial;
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择歌词或演出配置".into()),
        });
        cx.spawn_in(w, async move |weak, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { read(&path) })
                .await;
            let _ = weak.update(cx, |s, cx| {
                if s.workshop.serial != serial || !s.workshop_matches() {
                    return;
                }
                let a = &mut s.workshop;
                match result {
                    Ok(Import::Lyrics(saved)) => {
                        a.tab = Tab::Compare;
                        a.imported = Some(saved.clone());
                        a.reference = Some(saved);
                        a.message = "已载入对照栏，点「用此版」开始校准".into();
                    }
                    Ok(Import::Scene(config)) => {
                        a.remember_draft();
                        a.tab = Tab::Direct;
                        let same = config.apply(&mut a.draft);
                        a.message = if same {
                            "已载入演出与分镜"
                        } else {
                            "歌词不匹配，仅载入演出主题"
                        }
                        .into();
                    }
                    Err(error) => a.message = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn workshop_export(
        &mut self,
        format: Export,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let a = &self.workshop;
        let draft = a.draft.clone();
        let serial = a.serial;
        let ext = match format {
            Export::Lrc => "lrc",
            Export::Ttml => "ttml",
            Export::Scene => "json",
        };
        let title: String = a
            .title
            .chars()
            .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
            .take(56)
            .collect();
        let name = format!("{} - Forma.{ext}", title.trim());
        let dir = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(w, async move |weak, cx| {
            let Ok(Ok(Some(mut path))) = rx.await else {
                return;
            };
            if !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(ext))
            {
                path.as_mut_os_string().push(format!(".{ext}"));
            }
            let result = cx
                .background_executor()
                .spawn(async move {
                    let bytes = match format {
                        Export::Lrc => lrc(&draft.lyrics).into_bytes(),
                        Export::Ttml => ttml(&draft.lyrics).into_bytes(),
                        Export::Scene => serde_json::to_vec_pretty(&Arrangement::new(&draft))
                            .map_err(|_| "无法生成演出配置")?,
                    };
                    create(&path, &bytes)
                })
                .await;
            let _ = weak.update(cx, |s, cx| {
                if s.workshop.serial == serial {
                    s.workshop.message = match result {
                        Ok(()) => format!("已导出 {}", ext.to_uppercase()),
                        Err(e) => e,
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
