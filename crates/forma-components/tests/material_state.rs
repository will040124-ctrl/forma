use std::time::Duration;

use forma_components::{MaterialState, MaterialSurfaceState};
use forma_gpui::MaterialSurface;
use forma_material::{AetherPreset, AetherQuality, InteractionSpecs, MaterialSpec, SurfaceRect};
use gpui::{
    Context, Entity, Render, TestAppContext, Window, WindowHandle, div, prelude::*, px, size,
};

const W: usize = 64;

fn scene() -> Vec<u8> {
    let mut pixels = vec![0u8; W * W * 4];
    for y in 0..W {
        for x in 0..W {
            let band = (((x as f32 / W as f32) * 6.0).sin() * 0.5 + 0.5) * 80.0;
            let ridge = if (x + y) % 17 < 3 { 70.0 } else { 0.0 };
            let v = (35.0 + band + ridge).min(255.0) as u8;
            let i = (y * W + x) * 4;
            pixels[i] = v;
            pixels[i + 1] = v.saturating_add(14);
            pixels[i + 2] = v.saturating_add(28);
            pixels[i + 3] = 255;
        }
    }
    pixels
}

struct Host {
    material: Entity<MaterialSurface>,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        let material = cx.new(|_| {
            MaterialSurface::new(
                scene(),
                W,
                W,
                MaterialSpec::preset(AetherPreset::Lumen, AetherQuality::Standard),
                6.0,
                SurfaceRect::new(0.0, 0.0, W as f32, W as f32),
            )
        });
        Self { material }
    }
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size(px(W as f32)).child(self.material.clone())
    }
}

fn frame_hash(host_material: &Entity<MaterialSurface>, cx: &mut TestAppContext) -> u64 {
    cx.read(|app| {
        let image = host_material.read(app).image().expect("material image");
        let bytes = image.as_bytes(0).expect("frame bytes");
        let mut hash = 0xcbf29ce484222325u64;
        for byte in bytes.iter().step_by(7) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash
    })
}

fn advance(window: &WindowHandle<Host>, cx: &mut TestAppContext) {
    for _ in 0..24 {
        std::thread::sleep(Duration::from_millis(16));
        window
            .update(cx, |_, window, cx| {
                window.simulate_next_frame(cx);
            })
            .unwrap();
    }
}

#[gpui::test]
fn hover_press_focus_change_rendered_material(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(W as f32 + 16.0), px(W as f32 + 16.0)), |_, cx| {
        Host::new(cx)
    });
    cx.run_until_parked();

    let material = window
        .update(cx, |host, _, _| host.material.clone())
        .unwrap();
    let idle_hash = frame_hash(&material, cx);
    assert_ne!(idle_hash, 0);

    let state = MaterialState::new(
        material.clone(),
        InteractionSpecs::from_preset(AetherPreset::Lumen, AetherQuality::Standard),
    );
    let mut previous = idle_hash;
    for (next_state, label) in [
        (MaterialSurfaceState::Hover, "hover"),
        (MaterialSurfaceState::Press, "press"),
        (MaterialSurfaceState::Focus, "focus"),
        (MaterialSurfaceState::Idle, "idle"),
    ] {
        window
            .update(cx, |_, _, cx| state.animate(next_state, cx))
            .unwrap();
        advance(&window, cx);
        let next = frame_hash(&material, cx);
        assert_ne!(previous, next, "{label} must change the material output");
        previous = next;
    }
    assert_eq!(frame_hash(&material, cx), previous);
}