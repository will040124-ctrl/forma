//! forma: local lossless + NetEase online player on the Forma UI library.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hub;
mod lyric_backdrop;
mod lyrics_page;
mod netease;
mod state;
#[cfg(target_os = "windows")]
mod video_backdrop;
mod visual;

use std::path::PathBuf;

use gpui::{
    Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px, size,
};
use state::AppState;

fn main() {
    let mut dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("forma-hifi")
        .join("music");
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--library") {
        if let Some(v) = args.get(i + 1) {
            dir = PathBuf::from(v);
        }
    } else if let Some(saved) = state::saved_library_dir() {
        dir = saved;
    }
    // Keep track paths absolute so persisted sessions stay valid across launches.
    let dir = if dir.is_absolute() {
        dir
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&dir))
            .unwrap_or(dir)
    };
    gpui_platform::application().run(move |cx| {
        let restore = Bounds {
            origin: point(px(24.0), px(8.0)),
            size: size(px(1200.0), px(760.0)),
        };
        let entity = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Maximized(restore)),
                window_min_size: Some(size(px(640.0), px(420.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("forma".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| AppState::new(cx, dir.clone())),
        )
        .expect("open forma window");
        entity.update(cx, |s, window, cx| {
            s.hub_focus.focus(window, cx);
            let app = cx.entity();
            s.search_input.update(cx, |input, _| {
                input.bind_change(app, |this, text, _window, cx| {
                    this.search = text.to_string();
                    this.search_changed(cx);
                });
            });
        });
    });
}
