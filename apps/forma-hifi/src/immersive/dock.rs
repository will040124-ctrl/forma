use super::*;

const HEIGHT: f32 = 64.;
const PADDING: f32 = 12.;

pub(super) struct Dock {
    pub width: f32,
    pub controls: f32,
    width_now: f32,
    height: f32,
    line: f32,
    surface: f32,
}

impl Dock {
    pub fn at(view: f32, fold: f32) -> Self {
        let smooth = |x: f32| {
            let x = x.clamp(0., 1.);
            x * x * (3. - 2. * x)
        };
        let width = (view - 40.).clamp(1., 1000.);
        let collapse = smooth((fold - 0.18) / 0.82);
        Self {
            width,
            controls: 1. - smooth(fold / 0.34),
            width_now: width + (width.min(156.) - width) * collapse,
            height: HEIGHT + (4. - HEIGHT) * collapse,
            line: smooth((fold - 0.25) / 0.23),
            surface: 1. - smooth((fold - 0.72) / 0.28),
        }
    }

    pub fn render(
        self,
        state: &AppState,
        immersive: bool,
        progress: f32,
        row: Option<Div>,
        cx: &mut Context<AppState>,
    ) -> AnyElement {
        let palette = state.palette();
        let material = state.surfaces.get(SurfaceTarget::Dock);
        let mut rail = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w(px(self.width_now))
            .h(px(self.height));
        if self.surface > 0. {
            let surface = GlassSheet::new("forma-dock".into(), GlassTier::Dock)
                .radius(26_f32.min(self.height / 2.))
                .material_config(
                    SurfaceMaterialConfig::new(material)
                        .with_opacity_scale(0.98)
                        .with_optics_intensity(0.35),
                )
                .backdrop(state.surface_backdrop(immersive))
                .background(palette);
            rail = rail.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(self.surface)
                    .child(surface),
            );
        }
        if self.line > 0. {
            rail = rail.child(
                div()
                    .absolute()
                    .w(px(self.width_now.min(156. + self.surface * 98.)))
                    .h(px(4.))
                    .opacity(self.line)
                    .rounded_full()
                    .bg(gpui::rgba((palette.glass_text_muted() << 8) | 0x45))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(rgb(palette.accent))
                            .w(gpui::relative(progress.clamp(0., 1.))),
                    ),
            );
        }
        if let Some(row) = row {
            // Freeze layout until the controls have faded. A shrinking flex row
            // would truncate the track and move buttons under the pointer.
            rail = rail.child(
                row.flex_none()
                    .w(px(self.width))
                    .px(px(PADDING))
                    .opacity(self.controls),
            );
        }
        div()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("dock-focus")
                    .role(Role::Toolbar)
                    .aria_label("播控栏")
                    .track_focus(state.immersive.dock_focus(immersive))
                    .when(
                        !state.reduced
                            && self.controls > 0.
                            && matches!(
                                material,
                                SurfaceMaterial::DichroicOpal | SurfaceMaterial::PrismLiquid
                            ),
                        |dock| {
                            dock.on_mouse_move(
                                cx.listener(|_, _: &gpui::MouseMoveEvent, _, cx| cx.notify()),
                            )
                        },
                    )
                    .child(rail),
            )
            .into_any_element()
    }
}

#[test]
fn dock_collapse_preserves_layout_and_has_no_hidden_controls() {
    for viewport in [640., 920., 1920.] {
        let full = Dock::at(viewport, 0.);
        assert!(full.width <= viewport - 40.);
        assert_eq!((full.controls, full.height, full.line), (1., HEIGHT, 0.));
        let mut last = full;
        for step in 1..=100 {
            let next = Dock::at(viewport, step as f32 / 100.);
            assert!(next.width_now <= last.width_now && next.height <= last.height);
            assert!(next.controls <= last.controls && next.line >= last.line);
            assert!(next.surface <= last.surface);
            assert!(
                next.controls > 0. || next.line > 0.,
                "empty plate at {step}%"
            );
            last = next;
        }
        assert_eq!((last.width_now, last.height, last.line), (156., 4., 1.));
    }
}

#[gpui::test]
fn idle_can_reverse_and_exit_without_leaving_an_invisible_dock(cx: &mut gpui::TestAppContext) {
    let library = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, library.path().to_owned()));
    app.update(cx, |state, _| {
        let stage = &mut state.immersive;
        stage.enabled = true;
        stage.idle = true;
        for _ in 0..5 {
            assert!(stage.tick(1. / 60., false));
        }
        let midway = stage.dock_fold.value();
        assert!(midway > 0. && midway < 1.);
        assert!(stage.wake());
        stage.tick(1. / 60., false);
        assert!(stage.dock_fold.value() < midway);
        for _ in 0..100 {
            stage.tick(1. / 60., false);
        }
        assert_eq!(stage.dock_fold.value(), 0.);
        assert!(!stage.tick(1. / 60., false));
        stage.idle = true;
        stage.tick(1. / 60., true);
        assert_eq!(stage.dock_fold.value(), 1.);
        stage.enabled = false;
        stage.tick(1. / 60., true);
        assert_eq!(stage.dock_fold.value(), 0.);
    });
}
