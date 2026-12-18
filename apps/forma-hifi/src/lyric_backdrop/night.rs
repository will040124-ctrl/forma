//! The renderer lives in the owning GPUI window. A retained scene may
//! reference the layer after minimization, so release its resources explicitly.
use forma_gpu::{
    BlurredBackdrop,
    night::{Frame, Stage},
};
use gpui::{
    AnyElement, Bounds, DirectXSurface, IntoElement, PaintSurface, Pixels, ScaledPixels, canvas,
    prelude::*,
};
use std::{cell::RefCell, fmt, rc::Rc, sync::Arc};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};

#[derive(Default)]
struct State {
    stage: Option<Stage>,
    frame: Option<Frame>,
    dirty: bool,
    failed: bool,
    presented: bool,
    updated: bool,
    glass: Option<Arc<BlurredBackdrop>>,
}

#[derive(Default)]
pub(super) struct Layer(Rc<RefCell<State>>);

impl Layer {
    pub fn active(&self) -> bool {
        let state = self.0.borrow();
        state.frame.is_some() && !state.failed
    }

    pub fn presented(&self) -> bool {
        let state = self.0.borrow();
        state.presented && !state.failed
    }

    pub fn take_update(&self) -> bool {
        std::mem::take(&mut self.0.borrow_mut().updated)
    }

    pub fn submit(&self, frame: Frame) {
        let mut state = self.0.borrow_mut();
        state.frame = Some(frame);
        state.dirty = true;
    }

    pub fn clear(&self) {
        let mut state = self.0.borrow_mut();
        // Avoid driver recompilation on every seek, window restore or
        // switch between the home backdrop and handwritten lyrics.
        let mut stage = state.stage.take().filter(|_| !state.failed);
        if let Some(pipeline) = &mut stage {
            pipeline.release_surfaces();
        }
        *state = State {
            stage,
            ..State::default()
        };
    }

    pub fn failed(&self) -> bool {
        self.0.borrow().failed
    }

    pub fn take_glass(&self) -> Option<Arc<BlurredBackdrop>> {
        self.0.borrow_mut().glass.take()
    }

    pub fn layer(&self, radius: Pixels) -> AnyElement {
        let state = self.0.clone();
        canvas(
            |_, _, _| (),
            move |area, _, win, _| {
                // Even reduced-motion scenes need one more paint to collect
                // the asynchronous glass sample and another to display it.
                if !state.borrow().presented
                    || state
                        .borrow()
                        .stage
                        .as_ref()
                        .is_some_and(Stage::glass_pending)
                {
                    win.request_animation_frame();
                }
                let corner = f32::from(radius) * win.scale_factor();
                win.paint_directx_surface(area, Rc::new(Pass { state, corner }));
            },
        )
        .size_full()
        .into_any_element()
    }
}

struct Pass {
    state: Rc<RefCell<State>>,
    corner: f32,
}

impl fmt::Debug for Pass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Rain window")
    }
}

fn rect(b: Bounds<ScaledPixels>) -> [f32; 4] {
    [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0]
}

impl DirectXSurface for Pass {
    fn draw(
        &self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        viewport: [u32; 2],
        surface: &PaintSurface,
    ) {
        let bounds = rect(surface.bounds);
        if bounds[2] < 1. || bounds[3] < 1. || surface.opacity < 0.001 {
            return;
        }
        let mut state = self.state.borrow_mut();
        let State {
            stage,
            frame,
            dirty,
            failed,
            presented,
            updated,
            glass,
        } = &mut *state;
        let Some(frame) = frame else { return };
        if *failed {
            return;
        }
        if stage.as_ref().is_none_or(|s| !s.belongs_to(device)) {
            *stage = Stage::new(device);
            *dirty = true;
        }
        let Some(stage) = stage else {
            *failed = true;
            return;
        };
        if let Some(small) = stage.poll_glass(ctx) {
            *glass = Some(small);
        }
        if *dirty {
            if stage.render(ctx, frame).is_none() {
                *failed = true;
                return;
            }
            *dirty = false;
            *updated = true;
        }
        stage.present(
            ctx,
            [
                [
                    viewport[0] as f32,
                    viewport[1] as f32,
                    surface.opacity,
                    self.corner,
                ],
                bounds,
                rect(surface.content_mask.bounds),
            ],
        );
        *presented = true;
    }
}
