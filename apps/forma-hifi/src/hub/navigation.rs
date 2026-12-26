//! Shared timing for navigation. Critical damping keeps card bounds and masks
//! on the same path when the destination changes in the middle of a frame.
use forma_ui::{MotionPreset, MotionValue};

pub(crate) const PRESET: MotionPreset = MotionPreset::Precision;

pub(crate) fn transition(from: f32) -> MotionValue {
    // A critically damped response to bounded targets stays inside the
    // original range while retaining momentum on mid-flight reversals.
    MotionValue::new(from, PRESET).with_critical_damping()
}

/// Ignore the idle interval when restarting a spring. Allow sustained 30 Hz
/// rendering to keep real time, but limit one-off long frames on fast screens.
pub(crate) fn frame_step(elapsed: f32, animated: bool, cadence: &mut f32) -> f32 {
    if !animated || elapsed > 0.05 {
        return *cadence;
    }
    let limit = (2. * *cadence).clamp(1. / 45., 1. / 30.);
    *cadence = (*cadence * 0.85 + elapsed * 0.15).clamp(1. / 240., 1. / 30.);
    elapsed.min(limit)
}

#[cfg(test)]
mod timing {
    use super::*;

    #[test]
    fn redirect_keeps_both_position_and_velocity_on_the_first_frame() {
        let mut mix = transition(0.);
        mix.retarget(1.);
        mix.step(0.055);
        let motion = (mix.value(), mix.velocity());
        assert!(motion.1 > 0.);
        mix.retarget(0.);
        assert_eq!((mix.value(), mix.velocity()), motion);
        mix.step(0.06);
        assert!(mix.velocity() < 0.);
    }

    #[test]
    fn animation_clock_handles_idle_restarts_and_sustained_slow_frames() {
        let mut cadence = 1. / 180.;
        let fast = cadence;
        assert_eq!(frame_step(0.04, false, &mut cadence), fast);
        assert_eq!(frame_step(0.3, true, &mut cadence), fast);
        assert_eq!(frame_step(0.04, true, &mut cadence), 1. / 45.);
        for hz in [30, 60, 120, 180, 240] {
            let dt = 1. / hz as f32;
            let mut cadence = dt;
            let mut spring = transition(0.);
            spring.retarget(1.);
            for _ in 0..hz / 5 {
                spring.step(frame_step(dt, true, &mut cadence));
            }
            let mut reference = transition(0.);
            reference.retarget(1.);
            reference.step(0.2);
            assert!((spring.value() - reference.value()).abs() < 0.0001);
        }
    }

    #[test]
    fn navigation_is_bounded_at_different_refresh_rates() {
        for hz in [30, 60, 90, 120, 144, 180, 240] {
            let mut t = transition(0.);
            let dt = 1. / hz as f32;
            t.retarget(1.);
            for _ in 0..(hz / 5) {
                let last = t.value();
                t.step(dt);
                assert!((last..=1.).contains(&t.value()));
            }
            assert!(t.value() > 0.91);
            for target in [0., 1., 0.] {
                let last = t.value();
                t.retarget(target);
                assert_eq!(last, t.value());
                for _ in 0..(hz / 10) {
                    t.step(dt);
                    assert!((0.0..=1.).contains(&t.value()));
                }
                assert!((t.value() - target).abs() < (last - target).abs());
            }
            t.set_reduced(true);
            assert_eq!(t.value(), 0.);
            assert!(!t.step(dt));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{AppState, WorkspacePreset};
    use gpui::{AppContext, Context, TestAppContext};
    use std::path::PathBuf;

    fn run(cx: &mut TestAppContext, test: impl FnOnce(&mut AppState, &mut Context<AppState>)) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/hifi-testlib");
        let app = cx.new(|cx| AppState::new(cx, root));
        app.update(cx, |state, cx| {
            state.vw = 1200.;
            state.vh = 620.;
            state.reduced = false;
            state.hub_tick(0.016, cx);
            test(state, cx);
        });
    }

    fn frames(s: &mut AppState, cx: &mut Context<AppState>, n: usize) {
        for _ in 0..n {
            s.hub_tick(1. / 60., cx);
        }
    }

    #[gpui::test]
    fn neighbours_recede_while_still_visible_and_restore_their_bounds(cx: &mut TestAppContext) {
        run(cx, |s,cx| {
            frames(s, cx, 100);
            let origin = s.visual_card_rect(0);
            s.open_canvas_page(1, cx);
            frames(s, cx, 3);
            let other = s.visual_card_rect(0);
            assert!(s.entity_fade(0) > 0.05);
            assert!(other[2] < origin[2] && other[2] > origin[2] * 0.92);
            assert!(other[0] + other[2] * 0.5 > origin[0] + origin[2] * 0.5);
            assert!(s.navigate_back(cx));
            assert_eq!(s.visual_card_rect(0), other);
            frames(s,cx,100);
            assert_eq!(s.visual_card_rect(0), origin);
        });
    }

    #[gpui::test]
    fn switching_pages_keeps_the_departing_song_list_and_its_scroll(cx: &mut TestAppContext) {
        run(cx, |s, cx| {
            frames(s, cx, 90);
            s.library_nav.songs = true;
            s.open_canvas_page(1, cx);
            frames(s, cx, 90);
            let scroll = s.library_nav.scroll.0.clone();
            s.open_canvas_page(0, cx);
            assert!(s.show_song_surface());
            assert!(!s.library_nav.songs);
            frames(s, cx, 3);
            assert!(s.show_song_surface());
            s.library_nav.songs = true;
            s.open_canvas_page(1, cx);
            frames(s, cx, 90);
            assert!(s.show_song_surface());
            assert!(std::rc::Rc::ptr_eq(&s.library_nav.scroll.0, &scroll));
            s.open_canvas_page(0, cx);
            frames(s, cx, 90);
            assert!(!s.show_song_surface());
        });
    }

    #[gpui::test]
    fn direct_page_change_keeps_the_previous_surface_until_the_next_one_arrives(cx: &mut TestAppContext) {
        run(cx, |s,cx| {
            frames(s,cx,90);
            s.open_canvas_page(1,cx);
            frames(s,cx,90);
            let shown = s.visual_card_rect(1);
            s.open_canvas_page(0,cx);
            assert_eq!(s.visual_card_rect(1), shown);
            assert_eq!(s.entity_fade(1), 1.);
            assert_eq!(s.entity_fade(0), 0.);
            frames(s,cx,4);
            let turn = (s.visual_card_rect(1), s.entity_fade(1), s.visual_card_rect(0), s.entity_fade(0));
            assert!(turn.1 < 1. && turn.1 > 0. && turn.3 > 0.);
            assert!((turn.1 + turn.3 - 1.).abs() < 0.001);
            s.open_canvas_page(1,cx);
            assert_eq!((s.visual_card_rect(1), s.entity_fade(1), s.visual_card_rect(0), s.entity_fade(0)), turn);
            frames(s,cx,90);
            assert_eq!(s.visual_card_rect(1), s.page_rect());
            assert_eq!(s.entity_fade(0), 0.);
            s.open_canvas_page(0,cx);
            frames(s,cx,3);
            let at_back = s.visual_card_rect(0);
            assert!(s.navigate_back(cx));
            assert_eq!(s.visual_card_rect(0), at_back);
            frames(s,cx,90);
            assert_eq!(s.page_owner(), None);
            for i in 0..super::super::ENTITY_COUNT {
                assert_eq!(s.visual_card_rect(i), s.projected_card_at_camera_target(i));
            }
            s.reduced = true;
            s.open_canvas_page(0,cx);
            frames(s,cx,1);
            s.open_canvas_page(1,cx);
            frames(s,cx,1);
            assert_eq!(s.entity_fade(0), 0.);
            assert_eq!(s.visual_card_rect(1), s.page_rect());
        });
    }

    #[gpui::test]
    fn back_during_detail_exit_returns_to_overview(cx: &mut TestAppContext) {
        run(cx, |s, cx| {
            s.hub_album = Some(0);
            s.open_canvas_page(1, cx);
            frames(s, cx, 90);
            assert_eq!(s.pl_mix.value(), 1.);
            assert!(s.navigate_back(cx));
            frames(s, cx, 5);
            assert!(s.pl_mix.value() > 0.);
            assert!(s.navigate_back(cx));
            assert!(!s.hub_page_open);
            frames(s, cx, 90);
            assert_eq!(s.page_owner(), None);
            assert!(s.hub_album.is_none());
            assert_eq!(s.pl_mix.value(), 0.);
        });
    }

    #[gpui::test]
    fn clicking_the_returning_card_reverses_from_the_current_frame(cx: &mut TestAppContext) {
        run(cx, |s, cx| {
            for index in [1, 2] {
                s.open_canvas_page(index, cx);
                frames(s, cx, 42);
                s.navigate_back(cx);
                frames(s, cx, 5);
                let [x, y, w, h] = s.visual_card_rect(index);
                let before = s.page_progress();
                s.hub_click([x + w * 0.5, y + h * 0.5], cx);
                assert!(s.hub_page_open);
                assert_eq!(s.visual_card_rect(index), [x, y, w, h]);
                // The card first brakes in its old direction, then turns.
                frames(s, cx, 5);
                assert!(s.page_progress() > before);
                frames(s, cx, 90);
                assert_eq!(s.visual_card_rect(index), s.page_rect());
                s.navigate_back(cx);
                frames(s, cx, 90);
            }
        });
    }

    #[gpui::test]
    fn workspace_reversal_does_not_brake_the_player_card_to_a_stop(cx: &mut TestAppContext) {
        run(cx, |s, cx| {
            let viewport = [1310., 760.];
            let player = |s: &AppState| s.hub_layout(viewport).cards[2];
            s.set_workspace_preset(WorkspacePreset::Studio, cx);
            s.workspace_tick(0.034, cx);
            let before = player(s);
            s.workspace_tick(0.001, cx);
            let at_turn = player(s);
            s.set_workspace_preset(WorkspacePreset::Listening, cx);
            s.workspace_tick(0., cx);
            assert_eq!(player(s), at_turn);
            s.workspace_tick(0.001, cx);
            let after = player(s);
            let mut moving = false;
            for axis in 0..4 {
                let forward = at_turn[axis] - before[axis];
                if forward.abs() > 0.05 {
                    moving = true;
                    let ratio = (after[axis] - at_turn[axis]) / forward;
                    assert!((0.80..1.1).contains(&ratio), "axis {axis}, velocity ratio {ratio}");
                }
            }
            assert!(moving);
            for preset in [WorkspacePreset::Focus, WorkspacePreset::Studio, WorkspacePreset::Listening] {
                s.set_workspace_preset(preset, cx);
                s.workspace_tick(1. / 144., cx);
            }
            s.reduced = true;
            s.workspace_tick(0., cx);
            let layout = super::super::layout::HubLayout::for_viewport_with(
                viewport, WorkspacePreset::Listening, &s.workspace_layout,
            );
            assert_eq!(s.hub_layout(viewport).cards, layout.cards);
        });
    }

    #[gpui::test]
    fn workspace_redirects_a_page_without_waiting_for_the_camera(cx: &mut TestAppContext) {
        run(cx, |s, cx| {
            s.open_canvas_page(1, cx);
            frames(s, cx, 14);
            s.set_workspace_preset(WorkspacePreset::Studio, cx);
            frames(s, cx, 1);
            assert_eq!(s.workspace_preset, WorkspacePreset::Studio);
            assert!(!s.hub_page_open);
            frames(s, cx, 4);
            s.set_workspace_preset(WorkspacePreset::Focus, cx);
            frames(s, cx, 5);
            s.set_workspace_preset(WorkspacePreset::Listening, cx);
            frames(s, cx, 90);
            assert_eq!(s.workspace_preset, WorkspacePreset::Listening);
            assert!(s.page_owner().is_none());
            assert!(!s.hub_returning);
            for i in 0..super::super::ENTITY_COUNT {
                assert_eq!(s.visual_card_rect(i), s.projected_card_at_camera_target(i));
            }
        });
    }

    #[gpui::test]
    fn resizing_during_a_page_reversal_lands_on_the_new_origin(cx: &mut TestAppContext) {
        run(cx, |s, cx| {
            s.open_canvas_page(2, cx);
            frames(s, cx, 7);
            s.navigate_back(cx);
            frames(s, cx, 3);
            s.vw = 640.;
            s.vh = 284.;
            frames(s, cx, 65);
            assert_eq!(s.page_owner(), None);
            assert_eq!(s.visual_card_rect(2), s.projected_card_at_camera_target(2));
            s.open_canvas_page(2, cx);
            frames(s, cx, 3);
            s.reduced = true;
            frames(s, cx, 1);
            assert_eq!(s.visual_card_rect(2), s.page_rect());
            s.navigate_back(cx);
            frames(s, cx, 2);
            assert!(s.page_owner().is_none());
        });
    }

    #[gpui::test]
    fn lyrics_shortcut_preserves_the_track_queue_and_scroll_origin(cx: &mut TestAppContext) {
        use crate::state::{QueueTrack, QueuedTrack};
        run(cx, |s, cx| {
            let selected = s.selected;
            s.snap.position = 65.25;
            s.manual_queue.push_back(QueuedTrack {
                id: 771,
                track: QueueTrack::Local("queued.flac".into(), None),
            });
            let original = s.visual_card_rect(2);
            s.toggle_player_lyrics(cx);
            frames(s, cx, 5);
            assert!(s.lyrics_view);
            let before = s.lyrics_mix.value();
            let speed = s.lyrics_mix.velocity();
            assert!((0.0..1.0).contains(&before));
            s.toggle_player_lyrics(cx);
            assert_eq!(s.lyrics_mix.value(), before);
            assert_eq!(s.lyrics_mix.velocity(), speed);
            frames(s, cx, 1);
            assert!(s.lyrics_mix.velocity() < speed);
            frames(s, cx, 4);
            assert!(s.lyrics_mix.velocity() < 0.);
            assert!(s.lyrics_mix.value() < before);
            s.toggle_player_lyrics(cx);
            frames(s, cx, 45);
            assert!(s.hub_playback_stage_open());
            assert_eq!(s.play_card_lyrics_mix(), 1.);
            assert!(s.navigate_back(cx));
            frames(s, cx, 60);
            assert_eq!(s.visual_card_rect(2), original);
            s.activate_canvas_card(2, cx);
            frames(s, cx, 45);
            assert_eq!(s.play_card_lyrics_mix(), 0.);
            assert_eq!(s.selected, selected);
            assert_eq!(s.snap.position, 65.25);
            assert_eq!(s.manual_queue.len(), 1);
            assert_eq!(s.manual_queue[0].id, 771);
        });
    }

    #[gpui::test]
    fn lyrics_opened_from_the_player_returns_to_its_cover_first(cx: &mut TestAppContext) {
        run(cx, |s, cx| {
            s.show_player_face(false, cx);
            frames(s, cx, 54);
            s.show_player_face(true, cx);
            frames(s, cx, 35);
            assert!(s.player_showing_lyrics());
            assert!(s.navigate_back(cx));
            frames(s, cx, 40);
            assert!(s.hub_playback_stage_open());
            assert!(!s.lyrics_view);
            assert!(s.navigate_back(cx));
            frames(s, cx, 60);
            assert!(!s.hub_page_open);
        });
    }

    #[gpui::test]
    fn lyrics_shortcut_returns_to_the_originating_page_after_resize(cx: &mut TestAppContext) {
        run(cx, |s, cx| {
            for page in [1, 0, 3, super::super::RECOMMENDATIONS] {
                s.open_canvas_page(page, cx);
                frames(s, cx, 80);
                s.toggle_player_lyrics(cx);
                frames(s, cx, 70);
                assert!(s.hub_playback_stage_open());
                s.vw = if s.vw > 800. { 640. } else { 1200. };
                s.vh = if s.vh > 500. { 284. } else { 620. };
                frames(s, cx, 2);
                assert!(s.navigate_back(cx));
                frames(s, cx, 70);
                assert_eq!(s.page_owner(), Some(page));
                assert_eq!(s.visual_card_rect(page), s.page_rect());
                assert!(s.hub_album.is_none());
                assert!(s.hub_playlist.is_none());
                assert!(s.navigate_back(cx));
                frames(s, cx, 70);
                assert_eq!(s.page_owner(), None);
            }
        });
    }

    #[gpui::test]
    fn shortcut_return_to_a_playlist_can_be_reversed(cx: &mut TestAppContext) {
        run(cx, |s, cx| {
            s.hub_playlist = Some(1);
            s.open_canvas_page(super::super::RECOMMENDATIONS, cx);
            frames(s, cx, 70);
            s.show_player_face(true, cx);
            frames(s, cx, 70);
            assert!(s.navigate_back(cx));
            frames(s, cx, 5);
            s.show_player_face(true, cx);
            frames(s, cx, 70);
            assert!(s.hub_playback_stage_open());
            assert!(s.navigate_back(cx));
            frames(s, cx, 70);
            assert_eq!(s.page_owner(), Some(super::super::RECOMMENDATIONS));
            assert_eq!(s.hub_playlist, Some(1));
            assert_eq!(s.pl_mix.value(), 1.);
        });
    }

    #[gpui::test]
    fn direct_lyrics_can_return_to_an_album_with_reduced_motion(cx: &mut TestAppContext) {
        run(cx, |s, cx| {
            s.reduced = true;
            s.hub_album = Some(0);
            s.open_canvas_page(1, cx);
            frames(s, cx, 1);
            s.show_player_face(true, cx);
            frames(s, cx, 1);
            assert_eq!(s.play_card_lyrics_mix(), 1.);
            assert!(s.hub_play_handoff.is_none());
            assert!(s.navigate_back(cx));
            frames(s, cx, 1);
            assert_eq!(s.page_owner(), Some(1));
            assert_eq!(s.hub_album, Some(0));
            assert_eq!(s.pl_mix.value(), 1.);
        });
    }
}
