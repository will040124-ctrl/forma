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
    Draft,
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
        if lyrics.word_timed && !l.words.is_empty() {
            // Two consecutive timestamps represent a silent gap. Avoid
            // extending a preceding word all the way to the next onset.
            let mut cursor = 0;
            let mut last = None;
            if let Some(ranges) =
                editing::word_ranges(&l.text, l.words.iter().map(|w| w.2.as_str()))
            {
                for (range, (start, end, _)) in ranges.iter().zip(&l.words) {
                    if let Some(time) = last
                        && (time != *start || cursor != range.start)
                    {
                        let _ = write!(out, "<{}>", stamp(time));
                    }
                    out.push_str(&l.text[cursor..range.start]);
                    let _ = write!(out, "<{}>{}", stamp(*start), &l.text[range.clone()]);
                    cursor = range.end;
                    last = Some(*end);
                }
                out.push_str(&l.text[cursor..]);
            } else {
                for (a, b, text) in glyph_clock(l) {
                    let _ = write!(out, "<{}>{}", stamp(a), text);
                    last = Some(b);
                }
            }
            let _ = write!(out, "<{}>", stamp(last.unwrap_or(l.end)));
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
        out.push_str(&xml(text));
        return;
    }
    // Some formats put the separator inside the timed token. Keep it
    // outside the span so adjacent Latin words stay distinct on import.
    let trimmed = text.trim();
    let prefix = text.len() - text.trim_start().len();
    out.push_str(&xml(&text[..prefix]));
    let _ = write!(
        out,
        r#"<span begin="{start}s" end="{end}s">{}</span>"#,
        xml(trimmed)
    );
    out.push_str(&xml(&text[prefix + trimmed.len()..]));
}

// The parser keeps separators in the line, often outside the timed spans.
// Rebuild that exact sequence for each voice. Concatenating bg.words loses
// spaces, while exporting the display clock destroys syllable boundaries.
fn voice<'a>(
    out: &mut String,
    text: &str,
    words: impl Iterator<Item = (f64, f64, &'a str)> + Clone,
) {
    let Some(ranges) = editing::word_ranges(text, words.clone().map(|(_, _, value)| value)) else {
        out.push_str(&xml(text));
        return;
    };
    let mut cursor = 0;
    for (range, (start, end, _)) in ranges.into_iter().zip(words) {
        out.push_str(&xml(&text[cursor..range.start]));
        span(out, start, end, &text[range.clone()]);
        cursor = range.end;
    }
    out.push_str(&xml(&text[cursor..]));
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
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" xml:space="preserve">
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
        let _ = write!(out, r#"<p begin="{}s" end="{}s""#, l.start, l.end);
        if let Some(id) = &l.agent_id {
            let _ = write!(out, r#" ttm:agent="{}""#, xml(id));
        }
        out.push('>');
        if lyrics.word_timed {
            voice(
                &mut out,
                &l.text,
                l.words.iter().map(|w| (w.0, w.1, w.2.as_str())),
            );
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
                r#"<span ttm:role="x-bg" begin="{}s" end="{}s""#,
                bg.start, bg.end
            );
            if let Some(id) = &bg.agent_id {
                let _ = write!(out, r#" ttm:agent="{}""#, xml(id));
            }
            out.push('>');
            voice(
                &mut out,
                &bg.text,
                bg.words.iter().map(|w| (w.start, w.end, w.text.as_str())),
            );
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
            d.edit_lyrics = true;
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

// A draft is a data-only snapshot of the parsed lyrics. It contains neither
// a reference to the original file nor a scene that could alter playback
// on import. It enters the same comparison flow as a normal lyric file.
const DRAFT_FORMAT: &str = "forma.lyrics/1";
const DRAFT_LIMIT: u64 = 8 * 1024 * 1024;
const SCENE_LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct LyricDraft {
    format: String,
    lyrics: Arc<LoadedLyrics>,
}

fn checked_times(lyrics: &LoadedLyrics) -> Result<(), String> {
    // Keep simultaneous voices and intentional overlaps. A backing part
    // is allowed to start before the lead or finish after it.
    let span = |start: f64, end: f64| {
        start.is_finite()
            && end.is_finite()
            && 0. <= start
            && start <= end
            && end <= f64::from(u32::MAX) / 1000.
    };
    if lyrics.lines.is_empty() || lyrics.lines.iter().all(|l| l.text.trim().is_empty()) {
        return Err(crate::i18n::text(
            "文件中没有可显示的歌词",
            "This file contains no displayable lyrics.",
        )
        .into());
    }
    if lyrics.lines.windows(2).any(|p| p[0].start > p[1].start)
        || lyrics.lines.iter().any(|l| {
            !span(l.start, l.end)
                || l.words
                    .iter()
                    .chain(&l.background)
                    .any(|(a, b, _)| !span(*a, *b))
                || l.background_vocals
                    .iter()
                    .any(|v| !span(v.start, v.end) || v.words.iter().any(|w| !span(w.start, w.end)))
        })
    {
        return Err(crate::i18n::text(
            "歌词时间无效，请检查时间范围和行序",
            "Invalid timing. Check the time ranges and line order.",
        )
        .into());
    }
    Ok(())
}

fn draft_bytes(lyrics: &Arc<LoadedLyrics>) -> Result<Vec<u8>, String> {
    checked_times(lyrics)?;
    let data = LyricDraft {
        format: DRAFT_FORMAT.into(),
        lyrics: lyrics.clone(),
    };
    let bytes = serde_json::to_vec(&data)
        .map_err(|_| crate::i18n::text("无法生成歌词草稿", "Can’t create a lyric draft."))?;
    if bytes.len() as u64 > DRAFT_LIMIT {
        return Err(crate::i18n::text("歌词草稿超过 8 MB", "Lyric draft exceeds 8 MB.").into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::super::tests::sample;
    use super::*;

    fn placeholders() -> LoadedLyrics {
        crate::lyrics_page::from_parsed(folia_lyrics::parse_file(
            "ttml",
            r#"<tt xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div song-part="Verse">
            <p begin="1s" end="3s" ttm:agent="v1"><span begin="1s" end="1.75s">AA</span> <span begin="2s" end="3s">BB</span><span ttm:role="x-translation">T &amp; T</span><span ttm:role="x-roman">R</span><span ttm:role="x-bg" begin="0.5s" end="3s" ttm:agent="v2"><span begin="0.5s" end="1.125s">X</span> <span begin="1.5s" end="3s">Y</span><span ttm:role="x-translation">T2</span><span ttm:role="x-roman">R2</span></span></p>
            </div></body></tt>"#,
            "",
        ))
    }

    #[test]
    fn interchange_preserves_whitespace_word_groups_and_silent_gaps() {
        let source = placeholders();
        let original = &source.lines[0];
        for (ext, body) in [("lrc", lrc(&source)), ("ttml", ttml(&source))] {
            let parsed = crate::lyrics_page::from_parsed(folia_lyrics::parse_file(ext, &body, ""));
            let line = &parsed.lines[0];
            assert_eq!(line.text, "AA BB");
            assert_eq!(line.words, original.words);
            if ext == "ttml" {
                assert_eq!(line.background_vocals[0].text, "X Y");
                assert_eq!(line.background_vocals, original.background_vocals);
                assert_eq!(line.translation, original.translation);
                assert_eq!(line.romanization, original.romanization);
            }
        }
        let mut padded = source.clone();
        padded.lines[0].words[0].2.push(' ');
        let restored =
            crate::lyrics_page::from_parsed(folia_lyrics::parse_file("ttml", &ttml(&padded), ""));
        assert_eq!(restored.lines[0].words, original.words);
    }

    #[test]
    fn draft_reimports_with_exact_voice_times_and_framing_but_no_scene() {
        let mut source = placeholders();
        source.lines[0].framing = Some(Framing::Left);
        source.lines[0].words[0].1 = 1.1234567890123457;
        let source = Arc::new(source);
        let bytes = draft_bytes(&source).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("x.lyrics.json");
        create(&file, &bytes).unwrap();
        assert!(create(&file, b"{}").is_err());
        let Import::Lyrics(saved) = read(&file).unwrap() else {
            panic!()
        };
        assert_eq!(saved.label, "x.lyrics.json");
        assert_eq!(
            serde_json::to_vec(&source).unwrap(),
            serde_json::to_vec(&saved.lyrics).unwrap()
        );
        let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data.as_object().unwrap().len(), 2);
        assert_eq!(data["format"], DRAFT_FORMAT);
        assert!(data.get("lyrics").is_some());
    }

    #[test]
    fn invalid_draft_versions_ranges_and_oversize_files_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.json");
        let mut data = LyricDraft {
            format: "forma.lyrics/99".into(),
            lyrics: Arc::new(placeholders()),
        };
        std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        assert!(read(&path).is_err());
        data.format = DRAFT_FORMAT.into();
        Arc::make_mut(&mut data.lyrics).lines[0].background_vocals[0].words[0].end = -1.;
        std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        assert!(read(&path).is_err());
        assert!(draft_bytes(&data.lyrics).is_err());
        File::create(&path)
            .unwrap()
            .set_len(DRAFT_LIMIT + 1)
            .unwrap();
        assert!(read(&path).is_err());
        let mut malformed = placeholders();
        malformed.lines[0].start = f64::NAN;
        assert!(checked_times(&malformed).is_err());
        let mut unsorted = placeholders();
        unsorted.lines.push(LoadedLine {
            start: 0.5,
            end: 2.,
            text: "Z".into(),
            ..Default::default()
        });
        assert!(checked_times(&unsorted).is_err());
    }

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
        let saved = crate::lyric_sources::import_file(path)?;
        checked_times(&saved.lyrics)?;
        return Ok(Import::Lyrics(saved));
    }
    let mut bytes = vec![];
    File::open(path)
        .and_then(|f| f.take(DRAFT_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| {
            crate::i18n::text("无法打开草稿或配置文件", "Can’t open draft or scene file.")
        })?;
    if bytes.len() as u64 > DRAFT_LIMIT {
        return Err(crate::i18n::text("歌词草稿超过 8 MB", "Lyric draft exceeds 8 MB.").into());
    }
    #[derive(Deserialize)]
    struct Header {
        format: String,
    }
    let unknown = crate::i18n::text("无法识别草稿或演出配置", "Unknown draft or scene format.");
    let header: Header = serde_json::from_slice(&bytes).map_err(|_| unknown)?;
    if header.format == DRAFT_FORMAT {
        let draft: LyricDraft = serde_json::from_slice(&bytes).map_err(|_| unknown)?;
        checked_times(&draft.lyrics)?;
        return Ok(Import::Lyrics(SavedLyrics {
            label: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            lyrics: draft.lyrics,
        }));
    }
    if header.format != "forma.scene/1" {
        return Err(unknown.into());
    }
    if bytes.len() as u64 > SCENE_LIMIT {
        return Err(crate::i18n::text("配置文件过大", "Scene file too large").into());
    }
    let data: Arrangement = serde_json::from_slice(&bytes)
        .map_err(|_| crate::i18n::text("无法识别此演出配置", "Unknown scene format"))?;
    if data.format != "forma.scene/1" || data.scene.performance.version > 2 {
        return Err(
            crate::i18n::text("不支持此编排版本", "Unsupported arrangement version").into(),
        );
    }
    Ok(Import::Scene(data))
}

fn create(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut f = tempfile::NamedTempFile::new_in(path.parent().ok_or(crate::i18n::text(
        "无效的输出目录",
        "Invalid destination folder",
    ))?)
    .map_err(|_| crate::i18n::text("无法写入目录", "Folder isn’t writable"))?;
    f.write_all(bytes)
        .and_then(|_| f.as_file().sync_all())
        .map_err(|_| crate::i18n::text("导出失败", "Export failed"))?;
    f.persist_noclobber(path).map_err(|err| {
        if err.error.kind() == std::io::ErrorKind::AlreadyExists {
            crate::i18n::text(
                "文件已经存在，请换一个名称",
                "File already exists. Use a new name.",
            )
        } else {
            crate::i18n::text("不能创建文件", "Can’t create the file")
        }
    })?;
    Ok(())
}

impl AppState {
    pub(super) fn workshop_import(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.workshop.finish_text(cx) {
            return;
        }
        self.workshop.serial = self.workshop.serial.wrapping_add(1);
        let serial = self.workshop.serial;
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                crate::i18n::text(
                    "选择歌词、歌词草稿或演出配置",
                    "Choose lyrics, a draft or a scene",
                )
                .into(),
            ),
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
                if !a.finish_text(cx) {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Import::Lyrics(saved)) => {
                        a.tab = Tab::Compare;
                        a.imported = Some(saved.clone());
                        a.reference = Some(saved);
                        a.message = crate::i18n::text(
                            "已载入对照栏，点「用此版」开始校准",
                            "Ready for comparison. Select “Use this” to edit.",
                        )
                        .into();
                    }
                    Ok(Import::Scene(config)) => {
                        a.remember_draft();
                        a.tab = Tab::Direct;
                        let same = config.apply(&mut a.draft);
                        a.message = if same {
                            crate::i18n::text("已载入演出与分镜", "Scene and shots loaded")
                        } else {
                            crate::i18n::text(
                                "歌词不匹配，仅载入演出主题",
                                "Lyrics don’t match. Only the scene was loaded.",
                            )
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
        if !matches!(format, Export::Scene) && !self.workshop.finish_text(cx) {
            return;
        }
        let a = &self.workshop;
        let draft = a.draft.clone();
        let serial = a.serial;
        let ext = match format {
            Export::Lrc => "lrc",
            Export::Ttml => "ttml",
            Export::Scene => "json",
            Export::Draft => "json",
        };
        let title: String = a
            .title
            .chars()
            .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
            .take(56)
            .collect();
        let name = match format {
            Export::Draft => format!("{} - Forma.lyrics.json", title.trim()),
            Export::Scene => format!("{} - Forma.scene.json", title.trim()),
            _ => format!("{} - Forma.{ext}", title.trim()),
        };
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
                        Export::Draft => draft_bytes(&draft.lyrics)?,
                        Export::Lrc => lrc(&draft.lyrics).into_bytes(),
                        Export::Ttml => ttml(&draft.lyrics).into_bytes(),
                        Export::Scene => serde_json::to_vec_pretty(&Arrangement::new(&draft))
                            .map_err(|_| {
                                crate::i18n::text("无法生成演出配置", "Can’t create scene file")
                            })?,
                    };
                    create(&path, &bytes)
                })
                .await;
            let _ = weak.update(cx, |s, cx| {
                if s.workshop.serial == serial {
                    s.workshop.message = match result {
                        Ok(()) if matches!(format, Export::Draft) => {
                            crate::i18n::text("已导出歌词草稿", "Lyric draft exported.").into()
                        }
                        Ok(()) => crate::ui_format!("已导出 {}", "Exported {}", ext.to_uppercase()),
                        Err(e) => e,
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
