use super::*;
use crate::d3d11::{D3D11Target, GpuContext, create_staging_tex2d, create_uav};
use forma_material::{SurfaceMaterial, SurfaceMaterialConfig};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;

mod porcelain;

const W: u32 = 160;
const H: u32 = 96;
const RECT: [f32; 4] = [0., 0., W as f32, H as f32];

struct Fixture {
    gpu: GpuContext,
    pass: SurfacePass<usize>,
    image: Arc<usize>,
    target: D3D11Target,
}

impl Fixture {
    fn new() -> Option<Self> {
        let Some(gpu) = GpuContext::new() else {
            eprintln!("Skipping native material test, D3D11 unavailable");
            return None;
        };
        let d = &gpu.device;
        let pass = SurfacePass::new(d).expect("surface shaders");
        let format = DXGI_FORMAT_R8G8B8A8_UNORM;
        let tex = create_tex2d(
            d,
            W,
            H,
            format,
            (D3D11_BIND_RENDER_TARGET | D3D11_BIND_UNORDERED_ACCESS).0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )
        .unwrap();
        let target = D3D11Target {
            width: W,
            height: H,
            uav: create_uav(d, &tex).unwrap(),
            tex,
            staging: create_staging_tex2d(d, W, H, format).unwrap(),
        };
        Some(Self {
            gpu,
            pass,
            target,
            image: Arc::new(usize::MAX),
        })
    }

    fn render(&mut self, p: SurfaceParams, source: Option<(usize, &[u8])>) -> Vec<u8> {
        if let Some((id, _)) = source
            && id != *self.image
        {
            self.image = Arc::new(id);
        }
        self.render_pass(|pass, ctx, owner| {
            let source = source.map(|(_, bgra)| Backdrop {
                owner,
                size: [W, H],
                bgra,
            });
            pass.draw(ctx, p, source);
        })
    }

    fn render_pass(
        &mut self,
        draw: impl FnOnce(&mut SurfacePass<usize>, &DeviceContext, &Arc<usize>),
    ) -> Vec<u8> {
        let ctx = self.gpu.ctx.lock().unwrap();
        let mut view = None;
        unsafe {
            self.gpu
                .device
                .CreateRenderTargetView(&self.target.tex, None, Some(&mut view))
                .unwrap();
            ctx.ClearRenderTargetView(view.as_ref().unwrap(), &[0.; 4]);
            ctx.OMSetRenderTargets(Some(&[view]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: W as f32,
                Height: H as f32,
                MaxDepth: 1.,
                ..Default::default()
            }]));
        }
        draw(&mut self.pass, &ctx, &self.image);
        unsafe { ctx.OMSetRenderTargets(None, None) };
        self.target.readback(&ctx).expect("surface readback")
    }
}

fn params(family: SurfaceMaterial, light: bool) -> SurfaceParams {
    configured_params(SurfaceMaterialConfig::new(family), light)
}

fn configured_params(config: SurfaceMaterialConfig, light: bool) -> SurfaceParams {
    let mut p = SurfaceParams::new(config, light, 1., 22., RECT, [-0.5, -0.866, 0.]);
    p.screen[..3].copy_from_slice(&[W as f32, H as f32, 1.]);
    p.rect = RECT;
    p.crop = RECT;
    p
}

fn pixel(frame: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((x + W * y) * 4) as usize;
    frame[i..i + 4].try_into().unwrap()
}

#[test]
fn recessed_controls_occlude_the_upper_wall_and_preserve_swatch_colour() {
    let Some(mut f) = Fixture::new() else { return };
    let mut draw = |profile| {
        let mut p = SurfaceParams::inset(profile, 1.25, 12.);
        p.screen[..3].copy_from_slice(&[W as f32, H as f32, 1.]);
        p.rect = RECT;
        p.crop = RECT;
        assert_eq!(p.stage, [0.; 4]);
        f.render(p, None)
    };
    for light in [true, false] {
        let off = draw(SurfaceInset::choice(light, 0., 0.));
        assert!(off.chunks_exact(4).all(|p| p[3] == 0));
        let down = draw(SurfaceInset::choice(light, 0.9, 0.));
        let top = pixel(&down, W/2, 1);
        let bottom = pixel(&down, W/2, H-1);
        let centre = pixel(&down, W/2, H/2);
        assert!(top[3] > centre[3] && bottom[0] > top[0] + 40, "{top:?} {bottom:?} {centre:?}");
        assert_eq!(pixel(&down, 0, 0)[3], 0);
        let sample = draw(SurfaceInset::sample(light, 0.9, 0.));
        assert!(pixel(&sample, W/2, 1)[3] > 35);
        assert_eq!(pixel(&sample, W/2, H/2)[3], 0);
        assert!(pixel(&sample, 1, H/2)[0] < pixel(&sample, W-1, H/2)[0]);
    }
}

#[test]
fn mounted_samples_keep_colour_and_reverse_the_lit_edge_at_latch() {
    let Some(mut f) = Fixture::new() else { return };
    let wall = [118, 142, 161, 255].repeat((W * H) as usize);
    let edge = |frame: &[u8], y: u32| {
        let [r, g, b, _] = pixel(frame, W / 2, y);
        (r as f32 + 2. * g as f32 + b as f32) * 0.25
    };
    for family in SurfaceMaterial::CHOICES {
        for light in [true, false] {
            let [up, latched, held] = [0., forma_material::Porcelain::LATCH, 1.].map(|depth| {
                let config = SurfaceMaterialConfig::new(family).with_sample(depth, 0.);
                f.render(configured_params(config, light), Some((1, &wall)))
            });
            // Compare the same optical band on both faces. The first
            // pixel is the grazing ridge and the next two are the bevel.
            let band = |frame: &[u8], far: bool| {
                (0..3).map(|y| edge(frame, if far { H - 1 - y } else { y })).sum::<f32>() / 3.
            };
            let top = band(&up, false);
            let bottom = band(&up, true);
            let down = band(&latched, false);
            let reflected = band(&latched, true);
            assert!(top > down + 6., "{family:?} light={light}, {top} -> {down}");
            assert!(reflected > down + 6., "{family:?} light={light}, {down} / {reflected}");
            assert!(top > bottom, "{family:?} light={light}, {top} / {bottom}");
            for frame in [&latched, &held] {
                assert_eq!(pixel(frame, 0, 0)[3], 0);
                for x in [W / 4, W / 2, 3 * W / 4] {
                    assert_eq!(pixel(&up, x, H / 2), pixel(frame, x, H / 2));
                }
            }
        }
    }
}

#[test]
fn a_single_cropped_superellipse_obeys_parent_opacity_and_highlights_the_lit_edge() {
    let Some(mut f) = Fixture::new() else { return };
    let mut p = params(SurfaceMaterial::PrismLiquid, false);
    p.screen[2] = 0.5;
    p.crop[2] = 140.;
    let frame = f.render(p, None);
    assert_eq!(pixel(&frame, 0, 0)[3], 0);
    assert_eq!(pixel(&frame, 146, 48)[3], 0);
    assert!(pixel(&frame, 5, 5)[3] > 70, "continuous corner");
    assert!((84..=94).contains(&pixel(&frame, 80, 48)[3]));
    let top = pixel(&frame, 80, 0);
    let bottom = pixel(&frame, 80, H - 1);
    assert!(top[1] > bottom[1] + 18, "top={top:?} bottom={bottom:?}");
}

#[test]
fn every_family_holds_contrast_on_extreme_frames_in_both_themes() {
    let Some(mut f) = Fixture::new() else { return };
    for light in [false, true] {
        let bg = if light { 0 } else { 255 };
        let bytes = [bg, bg, bg, 255].repeat((W * H) as usize);
        for family in SurfaceMaterial::ALL {
            let p = params(family, light);
            for src in [None, Some((light as usize, bytes.as_slice()))] {
                let frame = f.render(p, src);
                for x in (10..W - 10).step_by(3) {
                    for y in (10..H - 10).step_by(3) {
                        let [r, g, b, a] = pixel(&frame, x, y);
                        let v = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
                        let luma = bg as f32 + (v - bg as f32) * a as f32 / 255.;
                        assert!(
                            if light { luma >= 168. } else { luma <= 103. },
                            "{family:?} light={light} sampled={} at ({x},{y}) {luma}",
                            src.is_some()
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn opaque_text_panels_keep_muted_ink_readable_on_black_and_white() {
    let Some(mut f) = Fixture::new() else { return };
    fn luminance(rgb: [f32; 3]) -> f32 {
        let [r, g, b] = rgb.map(|c| {
            let v = c / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }
    // Editor metadata uses the lower-contrast ControlPalette::text_muted.
    for (light, ink) in [(false, [138., 145., 155.]), (true, [93., 100., 110.])] {
        let fg = luminance(ink);
        for desktop in [0u8, 255] {
            let bytes = [desktop, desktop, desktop, 255].repeat((W * H) as usize);
            for (alpha, strength, reading) in [
                (0.96, 0.26, 0.),
                (0.98, 0.28, 0.),
                (0.98, 0.22, 0.),
                (0.96, 1., 0.),
                (0.98, 1., 0.),
                (0., 1., 1.),
            ] {
                for family in SurfaceMaterial::ALL {
                    let config = SurfaceMaterialConfig::new(family)
                        .with_readability(reading)
                        .with_optics_intensity(strength);
                    let config = if alpha > 0. { config.with_body_opacity(alpha) } else { config };
                    let p = configured_params(config, light);
                    for source in [None, Some((desktop as usize, bytes.as_slice()))] {
                        let pixels = f.render(p, source);
                        for y in (10..H - 10).step_by(4) {
                            for x in (10..W - 10).step_by(4) {
                                let [r, g, b, a] = pixel(&pixels, x, y);
                                let bg = luminance([r, g, b].map(|c| {
                                    desktop as f32 + (c as f32 - desktop as f32) * a as f32 / 255.
                                }));
                                let ratio = (bg.max(fg) + 0.05) / (bg.min(fg) + 0.05);
                                assert!(
                                    ratio >= 4.5,
                                    "{family:?} light={light}, desktop={desktop}, alpha={alpha}, sampled={}, ratio={ratio}",
                                    source.is_some()
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn liquid_lens_tracks_opacity_without_flattening_the_edge_or_losing_the_frame() {
    let Some(mut f) = Fixture::new() else { return };
    // A sharp transition close to the rounded side, with a uniform middle.
    let wall: Vec<u8> = (0..W*H).flat_map(|i| {
        if i % W < 9 { [18, 25, 32, 255] } else { [201, 153, 38, 255] }
    }).collect();
    for mat in [SurfaceMaterial::PrismLiquid, SurfaceMaterial::DichroicOpal] {
        for light in [true, false] {
            let params = |a, r, h| configured_params(
                SurfaceMaterialConfig::new(mat).with_liquid_glass(a, r, h), light,
            );
            let center = |buf: &[u8]| pixel(buf, W / 2, H / 2);
            for opacity in [0., 0.25, 0.5, 1.] {
                let frame = f.render(params(opacity, 1., 0.), None);
                assert!(center(&frame)[3].abs_diff((opacity*255.).round() as u8) <= 1);
            }
            let rim = f.render(params(0., 1., 1.), None);
            assert!(pixel(&rim, W / 2, 0)[3] > 120);
            assert!(center(&rim)[3] < 10);
            let plain = f.render(params(0., 0., 0.), Some((5, &wall)));
            let bent = f.render(params(0., 1.5, 0.), Some((5, &wall)));
            assert_eq!(center(&plain), [38, 153, 201, 255]);
            assert_eq!(center(&plain), center(&bent));

            let composed = configured_params(
                SurfaceMaterialConfig::new(mat)
                    .with_liquid_glass(0.22, 1.5, 0.)
                    .with_backdrop_mix(0., 0.62),
                light,
            );
            let live = f.render(composed, Some((5, &wall)));
            assert!(center(&live)[3].abs_diff(56) <= 1);
            assert!((1..9).any(|x| pixel(&live, x, H / 2)[3] > 100));
            assert!((1..9).any(|x| pixel(&plain, x, H/2)[1].abs_diff(pixel(&bent, x, H/2)[1]) > 25));
        }
    }
}

#[test]
fn lens_bends_the_source_at_the_lip_while_preserving_the_centre() {
    let Some(mut f) = Fixture::new() else { return };
    let mut p = params(SurfaceMaterial::PrismLiquid, false);
    let mut bytes = Vec::new();
    for _ in 0..H {
        for x in 0..W {
            let c = if x < 8 || x >= W / 2 { 100 } else { 0 };
            bytes.extend_from_slice(&[c, c, c, 255]);
        }
    }
    let a = f.render(p, Some((75, &bytes)));
    p.lens[0] = 0.;
    let b = f.render(p, Some((75, &bytes)));
    let change = |x| pixel(&a, x, 48)[1].abs_diff(pixel(&b, x, 48)[1]);
    assert!(change(80) <= 2);
    assert!((2..8).any(|x| change(x) >= 12));
}

#[test]
fn a_new_bgra_frame_reuses_the_upload_and_an_invalid_frame_falls_back_cleanly() {
    let Some(mut f) = Fixture::new() else { return };
    let p = params(SurfaceMaterial::PrismLiquid, false);
    let red = [0, 0, 144, 255].repeat((W * H) as usize);
    let blue = [144, 0, 0, 255].repeat((W * H) as usize);
    let a = f.render(p, Some((1, &red)));
    let tex = f.pass.sources[0].texture.clone();
    let b = f.render(p, Some((2, &blue)));
    assert_eq!(f.pass.sources[0].texture, tex);
    assert!(pixel(&a, 80, 48)[0] > pixel(&b, 80, 48)[0] + 30);
    assert!(pixel(&b, 80, 48)[2] > pixel(&a, 80, 48)[2] + 30);
    assert_eq!(f.render(p, Some((3, &[1, 2, 3]))), f.render(p, None));
}

#[test]
fn reading_panels_block_desktop_letters_inside_the_bevel_but_keep_the_glass() {
    let Some(mut f) = Fixture::new() else { return };
    let centre = |frame: &[u8]| pixel(frame, W / 2, H / 2);
    let clear = [0, 0, 0, 0].repeat((W * H) as usize);
    let warm = [35, 70, 190, 255].repeat((W * H) as usize);
    let cool = [190, 70, 35, 255].repeat((W * H) as usize);
    for material in SurfaceMaterial::CHOICES {
        for light in [true, false] {
            let config = SurfaceMaterialConfig::new(material).with_readability(1.);
            let p = configured_params(config, light);
            let frame = f.render(p, None);
            let alpha = centre(&frame)[3];
            assert!(alpha >= 254, "{material:?}, light={light}, alpha={alpha}");
            assert!(pixel(&frame, W / 2, 1)[3] < alpha);
            assert_eq!(centre(&f.render(p, Some((1, &clear)))), centre(&frame));
            let mini = configured_params(config.with_body_opacity(0.55), light);
            assert!(centre(&f.render(mini, None))[3].abs_diff(140) <= 1);
            if material != SurfaceMaterial::CeramicMatte {
                let a = centre(&f.render(p, Some((2, &warm))));
                let b = centre(&f.render(p, Some((3, &cool))));
                assert_eq!((a[3], b[3]), (255, 255));
                assert!(a[0] > b[0] && a[2] < b[2], "{material:?}: {a:?} vs {b:?}");
            }
        }
    }
}

#[test]
fn transparent_pixels_expose_the_same_desktop_as_an_unbacked_plate() {
    let Some(mut f) = Fixture::new() else { return };
    let p = params(SurfaceMaterial::DewFrost, false);
    let clear = [0, 0, 0, 0].repeat((W * H) as usize);
    let a = f.render(p, None);
    let b = f.render(p, Some((33, &clear)));
    assert_eq!(pixel(&a, 80, 48), pixel(&b, 80, 48));
}

#[test]
fn an_opal_reflection_moves_with_input_and_stays_still_without_it() {
    let Some(mut f) = Fixture::new() else { return };
    let p = params(SurfaceMaterial::DichroicOpal, false);
    let mut directed = p;
    directed.lighting = [0.42, -0.90, 0.86, 1.];
    let a = f.render(p, None);
    let b = f.render(directed, None);
    let c = f.render(p, None);
    let delta = pixel(&a, 80, 48)
        .into_iter()
        .zip(pixel(&b, 80, 48))
        .map(|(a, b)| a.abs_diff(b))
        .max()
        .unwrap();
    assert!(
        delta >= 5,
        "opal colour should shift visibly, delta={delta}"
    );
    assert!(a == c, "colour and grain must stay stationary after input");
}

#[test]
fn ceramic_ignores_the_frame_and_frost_diffuses_detail() {
    let Some(mut f) = Fixture::new() else { return };
    let stripes: Vec<u8> = (0..W * H)
        .flat_map(|i| {
            let c = if (i % W) % 8 >= 4 { 96 } else { 8 };
            [c, c, c, 255]
        })
        .collect();
    f.render(
        params(SurfaceMaterial::CeramicMatte, false),
        Some((11, &stripes)),
    );
    assert!(f.pass.sources.is_empty());
    let detail = |pixels: Vec<u8>| {
        (40..120)
            .map(|x| pixel(&pixels, x, 48)[1].abs_diff(pixel(&pixels, x + 4, 48)[1]) as u32)
            .sum::<u32>()
    };
    let prism = f.render(
        params(SurfaceMaterial::PrismLiquid, false),
        Some((11, &stripes)),
    );
    let dew = f.render(
        params(SurfaceMaterial::DewFrost, false),
        Some((11, &stripes)),
    );
    assert!(detail(dew) * 3 < detail(prism));
}

#[test]
fn two_live_sources_do_not_replace_each_other_across_sizes_or_video_updates() {
    let Some(mut f) = Fixture::new() else { return };
    let ctx = f.gpu.ctx.lock().unwrap();
    let wallpaper = Arc::new(11);
    let mut video = Arc::new(12);
    let data = [32u8; 64];
    let mut upload = |owner: &Arc<usize>, size: [u32; 2]| {
        let n = (size[0] * size[1] * 4) as usize;
        f.pass
            .upload(
                &ctx,
                Backdrop {
                    owner,
                    size,
                    bgra: &data[..n],
                },
            )
            .unwrap()
    };
    let static_view = upload(&wallpaper, [4, 4]);
    let video_view = upload(&video, [4, 4]);
    assert_ne!(
        video_view, static_view,
        "same-sized live sources need separate storage"
    );
    for frame in 13..19 {
        assert_eq!(upload(&wallpaper, [4, 4]), static_view);
        video = Arc::new(frame);
        assert_eq!(
            upload(&video, [4, 4]),
            video_view,
            "same-sized video must reuse storage"
        );
    }
    video = Arc::new(20);
    let resized = upload(&video, [4, 2]);
    assert_ne!(video_view, resized);
    for _ in 0..4 {
        assert_eq!(upload(&wallpaper, [4, 4]), static_view);
        assert_eq!(upload(&video, [4, 2]), resized);
    }
}

#[test]
fn cache_evicts_the_least_recently_used_live_image() {
    let Some(mut f) = Fixture::new() else { return };
    let ctx = f.gpu.ctx.lock().unwrap();
    let a = Arc::new(1);
    let b = Arc::new(2);
    let c = Arc::new(3);
    let mut upload = |owner: &Arc<usize>| {
        f.pass
            .upload(
                &ctx,
                Backdrop {
                    owner,
                    size: [1, 1],
                    bgra: &[0; 4],
                },
            )
            .unwrap()
    };
    let first = upload(&a);
    let second = upload(&b);
    assert_eq!(upload(&a), first);
    assert_eq!(upload(&c), second, "the older view is recycled");
    assert_eq!(upload(&a), first);
    assert_eq!(f.pass.sources.len(), 2);
}

#[test]
fn unbacked_plates_release_expired_textures_but_keep_other_live_sources() {
    let Some(mut f) = Fixture::new() else { return };
    let wallpaper = Arc::new(73);
    let stage = Arc::new(74);
    {
        let ctx = f.gpu.ctx.lock().unwrap();
        for image in [&wallpaper, &stage] {
            f.pass
                .upload(
                    &ctx,
                    Backdrop {
                        owner: image,
                        size: [1, 1],
                        bgra: &[22, 44, 66, 255],
                    },
                )
                .unwrap();
        }
    }
    drop(stage);
    f.render(params(SurfaceMaterial::CeramicMatte, false), None);
    assert_eq!(f.pass.sources.len(), 1);
    assert_eq!(f.pass.sources[0].owner.as_ptr(), Arc::as_ptr(&wallpaper));
    drop(wallpaper);
    f.render(params(SurfaceMaterial::DewFrost, false), None);
    assert!(f.pass.sources.is_empty());
}

#[test]
fn video_only_reuses_one_allocation_and_cache_bytes_are_bounded() {
    let Some(mut f) = Fixture::new() else { return };
    let ctx = f.gpu.ctx.lock().unwrap();
    let size = [2560, 1800];
    let data = vec![0; size[0] * size[1] * 4];
    let size = size.map(|v| v as u32);
    let mut image = Arc::new(0);
    let mut upload = |owner: &Arc<usize>| {
        f.pass
            .upload(
                &ctx,
                Backdrop {
                    owner,
                    size,
                    bgra: &data,
                },
            )
            .unwrap()
    };
    let first = upload(&image);
    image = Arc::new(1);
    assert_eq!(upload(&image), first);
    let other = Arc::new(2);
    assert_eq!(upload(&other), first);
    assert_eq!(f.pass.sources.len(), 1);
}
