use super::*;
use forma_material::{Porcelain, PorcelainShape};

// Preserve the baked atlas layout without making forma-gpu depend on the
// window crate's PNG. Unused texels are neutral, flat and transparent.
fn calibration() -> Vec<u8> {
    let [w, h] = FIELD_SIZE.map(|n| n as usize);
    let mut field = [192, 128, 128, 0].repeat(w * h);
    let mut fill = |x: usize, y: usize, width: usize, height: usize, light: u8| {
        let row = [light, 128, 128, 255].repeat(width);
        for j in y..y + height {
            let start = 4 * (j * w + x);
            field[start..start + row.len()].copy_from_slice(&row);
        }
    };
    // The atlas compands light *after* averaging. Describe the fake light
    // loss in display levels, then encode it just like the physical samples.
    let shadow = |loss: f32| 192 - (loss * 192.).sqrt().round() as u8;
    // Seven command depths, then the two ends of both switch tracks.
    for depth in 0..7 {
        fill(512, depth * 112, 224, 112, shadow(depth as f32 * 16.));
    }
    for i in [0, 32, 33, 65] {
        let x = i % 6 * 168;
        let y = 784 + i / 6 * 88;
        fill(x, y, 168, 88, shadow(47.));
        let centre = if i % 33 == 0 { 44 } else { 124 };
        fill(
            x + centre - 24,
            y + 24,
            48,
            40,
            if i < 33 { 192 } else { shadow(80.) },
        );
    }
    fill(0, 0, 512, 112, 192);
    for i in 0..49 {
        let loss = if i == 42 { 110. } else { 0. };
        fill((i % 32) * 32, 1752 + (i / 32) * 112, 32, 112, shadow(loss));
    }
    field
}

fn control(shape: PorcelainShape, depth: f32) -> PorcelainParams {
    let mut p = PorcelainParams::new(Porcelain::new(shape, depth, 0., 1.), true, [0.; 2]);
    p.screen = [W as f32, H as f32, 1., 1.];
    p.rect = RECT;
    p.crop = RECT;
    p
}

// Average an interior patch, away from the antialiased silhouette.
fn mean(frame: &[u8], x: u32, channel: usize) -> u32 {
    (H / 2 - 4..H / 2 + 4)
        .flat_map(|y| (x - 4..x + 4).map(move |i| pixel(frame, i, y)[channel] as u32))
        .sum::<u32>()
        / 64
}

#[test]
fn invalid_calibration_can_retry_and_one_upload_serves_all_key_depths() {
    let Some(mut f) = Fixture::new() else { return };
    let mut key = control(PorcelainShape::Command, 0.);
    let empty = f.render_pass(|pass, ctx, _| {
        assert!(!pass.draw_porcelain(ctx, key, |_| None));
        assert!(!pass.draw_porcelain(ctx, key, |_| Some(vec![0; 4])));
    });
    assert!(empty.chunks_exact(4).all(|px| px[3] == 0));

    let mut field = Some(calibration());
    let mut draw = |p| {
        f.render_pass(|pass, ctx, _| {
            assert!(pass.draw_porcelain(ctx, p, |_| Some(field.take().expect("reloaded field"))));
        })
    };
    key.screen[2] = 0.5;
    key.crop = [48., 24., 64., 48.];
    let cropped = draw(key);
    assert!((126..=129).contains(&mean(&cropped, 80, 3)));
    for y in 0..H {
        for x in 0..W {
            if !(48..112).contains(&x) || !(24..72).contains(&y) {
                assert_eq!(pixel(&cropped, x, y)[3], 0, "outside crop at ({x}, {y})");
            }
        }
    }
    let [up, mid, down] =
        [0., 0.5, 1.].map(|depth| mean(&draw(control(PorcelainShape::Command, depth)), 80, 0));
    assert!(
        up > mid + 10 && mid > down + 10,
        "key light {up} {mid} {down}"
    );
}

#[test]
fn switch_moves_the_thumb_and_keeps_the_live_backdrop() {
    let Some(mut f) = Fixture::new() else { return };
    let wall = [94, 122, 168, 255].repeat((W * H) as usize);
    f.render(
        params(SurfaceMaterial::PrismLiquid, false),
        Some((1, &wall)),
    );
    let texture = f.pass.sources[0].texture.clone();
    let mut field = Some(calibration());
    for (position, thumb, channel) in [(0., 48, 112), (1., 112, 48)] {
        let [up, down] = [0., 1.].map(|depth| {
            let p = control(PorcelainShape::Switch { position }, depth);
            f.render_pass(|pass, ctx, _| {
                assert!(pass.draw_porcelain(ctx, p, |_| field.take()));
            })
        });
        let head = mean(&up, thumb, 0);
        assert!(head > mean(&up, channel, 0) + 15, "thumb at {position}");
        assert!(mean(&down, thumb, 3) > 245);
        assert!(head > mean(&down, thumb, 0) + 10, "press at {position}");
    }
    assert_eq!(f.pass.sources.len(), 1);
    assert_eq!(f.pass.sources[0].texture, texture);
}

#[test]
fn a_neighbour_only_casts_light_into_the_shared_seam() {
    let Some(mut f) = Fixture::new() else { return };
    let mut field = Some(calibration());
    let mut draw = |first, depth| {
        let mut p = control(PorcelainShape::Segment { first, last: false }, 0.);
        p.set_neighbours([depth, 0.]);
        f.render_pass(|pass, ctx, _| {
            assert!(pass.draw_porcelain(ctx, p, |_| field.take()));
        })
    };
    let up = draw(false, 0.);
    let down = draw(false, 1.);
    assert!(mean(&up, 4, 0) > mean(&down, 4, 0) + 12);
    assert_eq!(mean(&up, 80, 0), mean(&down, 80, 0));
    // After wrapping there is no adjacent key to the left.
    assert_eq!(draw(true, 0.), draw(true, 1.));
}

#[test]
fn each_finish_uses_its_own_calibration_only_once() {
    let Some(mut f) = Fixture::new() else { return };
    let mut loads = [0; 2];
    for light in [true, true, false, true, false] {
        let mut p = PorcelainParams::new(
            Porcelain::new(PorcelainShape::Command, 0., 0., 1.),
            light,
            [0.; 2],
        );
        p.screen = [W as f32, H as f32, 1., 1.];
        p.rect = RECT;
        p.crop = RECT;
        let frame = f.render_pass(|pass, ctx, _| {
            assert!(pass.draw_porcelain(ctx, p, |finish| {
                assert_eq!(finish, light);
                loads[usize::from(light)] += 1;
                let neutral = if light { 192 } else { 96 };
                Some([neutral, 128, 128, 255].repeat((FIELD_SIZE[0] * FIELD_SIZE[1]) as usize))
            }));
        });
        let level = mean(&frame, 80, 0);
        assert!((if light { 210..=240 } else { 40..=60 }).contains(&level));
    }
    assert_eq!(loads, [1, 1]);
}
