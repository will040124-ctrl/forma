use super::*;
use serde_json::{Value, json};

fn spec() -> Value {
    json!({
        "version":2, "name":"弦月", "surface":"wall", "duration":40, "seed":12,
        "blocks":[{"min":[2.0,0.,1.],"max":[3.,3.,6.],"material":"metal"}],
        "shots":[
            {"at":0,"material":"basalt","keys":[
                {"at":0, "eye":[0.,1.,-3.], "exposure":0.5, "wind":0.5, "ease":"linear"},
                {"at":20, "eye":[2.,3.,-3.], "exposure":1.5}
            ]},
            {"at":20, "surface":"space","floor":"ocean", "transition":{"kind":"wipe","duration":4},
             "ink":{"finish":"glow","color":[0.81,0.89,1.0],"strength":0.8},
             "keys":[{"at":0,"exposure":0.8, "fog":0.21,"dust":0.65, "refraction":0.7}]}
        ]
    })
}

fn parse(v: Value) -> Theme {
    Theme::parse(v.to_string().as_bytes()).unwrap()
}

#[test]
fn motion_is_driven_by_track_time_including_rewinds_and_unknown_duration() {
    let theme = parse(spec());
    let at = |t| theme.sample(t, 200., false);
    assert_eq!(at(0.), at(-40.));
    assert_eq!(at(0.), at(f64::NAN));
    let middle = at(50.);
    assert_eq!(middle.from.eye, [1., 2., -3., 1.]);
    assert_eq!(middle.from.grade[3], 1.);
    assert_eq!(middle.from.weather[1], 0.5);
    assert_eq!(middle.from.weather[3], 12.);
    assert_eq!(middle.from.kind[0], 0.);
    let _ = at(195.);
    assert_eq!(middle, at(50.));
    assert_eq!(at(500.), at(200.));
    assert_eq!(theme.sample(60., 0., false).from.eye[0], 1.);
    assert_eq!(
        theme.sample(150., 200., true),
        theme.sample(50., 200., true)
    );
    assert!(
        bytemuck::cast_slice::<Frame, f32>(&[theme.sample(f64::INFINITY, f64::NAN, false)])
            .iter()
            .all(|n| n.is_finite())
    );
}

#[test]
fn cuts_and_overlaps_use_two_full_looks_only_inside_the_transition() {
    let theme = parse(spec());
    let at = |t| theme.sample(t, 40., false);
    assert!(!at(19.9).transitioning());
    let mid = at(22.);
    assert!(mid.transitioning());
    assert_eq!(mid.mix[0], 0.5);
    assert_eq!(mid.from.grade[3], 1.5);
    assert_eq!(mid.to.grade[3], 0.8);
    assert_eq!(mid.to.kind[0], 1.);
    assert_eq!(mid.to.flags, [1., 0., 1., 0.]);
    assert_eq!(mid.to.fog[3], 0.21);
    assert_eq!(theme.blocks()[0].low, [2., 0., 1., 2.]);
    assert!(!at(24.).transitioning());
    assert_eq!(at(24.).from.grade[3], 0.8);
    assert_eq!(at(24.).from, at(24.).to);
    assert_eq!(theme.sample(11., 20., false).mix[0], 0.5);
    let mut hard = spec();
    hard["shots"][1]
        .as_object_mut()
        .unwrap()
        .remove("transition");
    let cut = parse(hard);
    assert_eq!(cut.sample(20., 40., false).from.grade[3], 0.8);
}

#[test]
fn legacy_player_wall_keeps_the_authored_light_and_no_timing_loop() {
    let wall = Theme::parse(include_bytes!(
        "../../../tools/forma-scenes/themes/wall.json"
    ))
    .unwrap();
    let f = wall.sample(20., 200., false);
    assert_eq!(f.from.sun, [-0.86, -0.61, 57., 1.]);
    assert_eq!(f.from.grade, [1., 0.95, 0.88, 1.]);
    assert_eq!(f.from.projections, [1.; 4]);
    assert_eq!(f.from.flags[0], 1.);
    assert_eq!(f.from.kind[3], 4.);
    assert_eq!(wall.sample(0., 80., true).from.kind[3], 15.6);
    assert_ne!(wall.sample(5., 200., false), wall.sample(45., 200., false));
    for example in [
        include_bytes!("../../../tools/forma-scenes/themes/tide.json").as_slice(),
        include_bytes!("../../../tools/forma-scenes/themes/starter.json").as_slice(),
    ] {
        let t = Theme::parse(example).unwrap();
        assert_eq!(t.surface(), Surface::Space);
        assert_eq!(t.sample(0., 1., false).from.flags[2], 1.);
        assert!(!t.blocks().is_empty());
    }
}

#[test]
fn malformed_or_unbounded_input_is_rejected_without_guessing() {
    let bad = |mut v: Value, path: &str, val: Value| {
        *v.pointer_mut(path).unwrap() = val;
        assert!(Theme::parse(v.to_string().as_bytes()).is_err(), "{path}");
    };
    for (p, v) in [
        ("/duration", json!(0)),
        ("/name", json!(" ")),
        ("/seed", json!(40000)),
        ("/shots/1/at", json!(40)),
        ("/shots/0/at", json!(0.1)),
        ("/shots/1/transition/duration", json!(25)),
        ("/shots/0/keys/1/at", json!(0.0)),
        ("/shots/0/keys/0/eye", json!([0, 0, 0])),
        ("/shots/0/keys/1/exposure", json!(-0.01)),
        ("/shots/1/keys/0/dust", json!(3000)),
        ("/shots/0/material", json!("bad")),
        ("/shots/1/surface", json!("rain")),
        ("/blocks/0/min", json!([3, 0, 0])),
        ("/version", json!(3)),
    ] {
        bad(spec(), p, v)
    }
    let mut v = spec();
    v["shots"][0]["shader"] = json!("../untrusted.hlsl");
    assert!(Theme::parse(v.to_string().as_bytes()).is_err());
    assert!(Theme::parse(&vec![b' '; 256 * 1024 + 1]).is_err());
    assert!(Theme::parse(&[0xff, 0xfe]).is_err());
    let bom = format!("\u{feff}{}", spec());
    assert!(Theme::parse(bom.as_bytes()).is_ok());
}

#[test]
fn budget_keeps_the_final_surface_sharp_and_bounds_private_work() {
    let full = Quality::High.budget([3840, 2160], false);
    let eco = Quality::Eco.budget([3840, 2160], false);
    assert_eq!(full.output, [3840, 2160]);
    assert_eq!(eco.output, full.output);
    assert!(eco.material[0] < full.material[0]);
    assert!(eco.period_ms > full.period_ms);
    assert_eq!(
        Quality::Auto.budget([2560, 1440], true),
        Quality::Eco.budget([2560, 1440], false)
    );
    assert_eq!(
        Quality::Auto.budget([1920, 1080], false).output,
        [1920, 1080]
    );
    for size in [
        [0, 1],
        [u32::MAX, u32::MAX],
        [1, 9000],
        [7680, 4320],
        [3840, 2160],
        [2100, 4200],
    ] {
        for q in Quality::ALL {
            let budget = q.budget(size, false);
            for [w, h] in [budget.output, budget.material, budget.simulation] {
                assert!(w > 0 && h > 0 && w.max(h) <= 4096 && w * h <= 3840 * 2160);
            }
        }
    }
}
