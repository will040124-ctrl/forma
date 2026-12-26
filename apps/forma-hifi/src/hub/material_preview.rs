//! Interactive material review. The launcher has already selected a temporary
//! profile with no media controls or tray integration. The optional control
//! review provides only local, silent PCM clips under that profile.
use super::*;
use forma_ui::SurfaceMaterial;

impl AppState {
    pub(crate) fn preview_relief_tracks(
        &mut self,
        directory: &std::path::Path,
        cx: &mut Context<Self>,
    ) -> std::io::Result<()> {
        self.scan_rx = None;
        self.tracks = silent_controls(directory)?;
        self.rebuild_local_shelves();
        self.selected = Some(1);
        self.engine.command(forma_audio::Command::LoadPaused {
            path: self.tracks[1].path.clone(),
            position: 8.,
        });
        cx.notify();
        Ok(())
    }

    pub(crate) fn preview_materials(
        &mut self,
        light: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_preview(light, false, w, cx);
    }

    /// Share the normal glass renderer and layout. Only the wallpaper used
    /// by this temporary, silent review differs from the colour test.
    pub(crate) fn prepare_preview(
        &mut self,
        light: bool,
        neutral: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.theme_light = light;
        forma_gpui::prepare_porcelain(light, cx);
        self.desktop_backdrop = false;
        self.backdrop_image = Some(wallpaper(light, neutral));
        for target in SurfaceTarget::ALL {
            if target != SurfaceTarget::Canvas {
                self.surfaces.set(target, SurfaceMaterial::DichroicOpal);
            }
        }
        self.open_sound_preferences(w, cx);
        self.pick_preference(2, cx);
        self.settings_surface = SurfaceTarget::Settings;
        cx.notify();
    }
}

// Three real seekable clips exercise both neighbours and the transport
// without an audio device, a decoder mock or any media outside the preview.
fn silent_controls(directory: &std::path::Path) -> std::io::Result<Vec<forma_library::Track>> {
    use std::io::Write;
    std::fs::create_dir_all(directory)?;
    ["晨光", "浮影", "夜航"]
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let path = directory.join(format!("{}.wav", index + 1));
            let mut file = std::fs::File::create_new(&path)?;
            const RATE: u32 = 44_100;
            let bytes = (42 + index as u32 * 6) * RATE * 2;
            file.write_all(b"RIFF")?;
            file.write_all(&(36 + bytes).to_le_bytes())?;
            // PCM, mono, 16-bit samples.
            file.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
            file.write_all(&RATE.to_le_bytes())?;
            file.write_all(&(2 * RATE).to_le_bytes())?;
            file.write_all(b"\x02\0\x10\0data")?;
            file.write_all(&bytes.to_le_bytes())?;
            file.set_len(44 + u64::from(bytes))?;
            drop(file);
            let mut track = forma_library::read_track(&path).map_err(std::io::Error::other)?;
            track.title = name.to_owned();
            track.album = "Forma".to_owned();
            track.artist = crate::i18n::text("按键体验 · 静音", "Controls · Silent").to_owned();
            track.track_no = index as u32 + 1;
            Ok(track)
        })
        .collect()
}

#[test]
fn control_review_creates_only_silence_and_will_not_replace_existing_files() {
    let tmp = tempfile::tempdir().unwrap();
    let tracks = silent_controls(tmp.path()).unwrap();
    assert_eq!(tracks.len(), 3);
    for (index, track) in tracks.iter().enumerate() {
        assert_eq!(track.path.parent(), Some(tmp.path()));
        assert!((track.duration - (42. + index as f64 * 6.)).abs() < 0.05);
        let file = std::fs::read(&track.path).unwrap();
        assert!(file[44..].iter().all(|&b| b == 0));
    }
    assert!(silent_controls(tmp.path()).is_err());
}

// A real wallpaper feed, sampled and blurred by the same path as imported art.
// Broad cool and warm bands keep the transmission visible behind both panels.
fn wallpaper(light: bool, neutral: bool) -> std::sync::Arc<gpui::RenderImage> {
    let image = image::RgbaImage::from_fn(1240, 820, |x, y| {
        let (x, y) = (x as f32 / 1240., y as f32 / 820.);
        if neutral {
            // Oblique daylight across warm stone. Penumbras widen away
            // from the window, leaving a cooler indirect reflection below.
            let edge = |t: f32, width: f32| {
                let u = (0.5 + t / width).clamp(0., 1.);
                u * u * (3. - 2. * u)
            };
            let a = x + 0.39 * y;
            let width = 0.044 + 0.11 * y;
            let sun = edge(a - 0.16, width) - edge(a - 0.57, width)
                + edge(a - 0.63, width) - edge(a - 0.94, width);
            let warmth = sun * (1.0 - 0.67 * y) + 0.18 * (1. - y);
            let value = 171. - 21. * y - 17. * x + 42. * warmth;
            let gain = if light { 1.0 } else { 0.33 };
            let rgb = [value + 16. * warmth, value + 4., value + 7. - 19. * warmth]
                .map(|v| (v * gain) as u8);
            return image::Rgba([rgb[0], rgb[1], rgb[2], 255]);
        }
        let wave = (x * 7. + y * 3.).sin() * 0.15 + y;
        let warm = (1. - (wave - 0.52).abs() * 3.4).max(0.);
        let sky = (1.0 - y) * (1. - warm);
        let gain = if light { 1. } else { 0.61 };
        let rgb = [
            60. + warm * 181. + sky * 68.,
            90. + warm * 92. + sky * 115.,
            146. + warm * 24. + sky * 96.,
        ]
        .map(|v| (v * gain) as u8);
        image::Rgba([rgb[0], rgb[1], rgb[2], 255])
    });
    crate::visual::rgba_vec_to_render_image(image.into_raw(), 1240, 820).unwrap()
}
