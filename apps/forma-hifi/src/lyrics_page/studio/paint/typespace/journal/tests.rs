use super::*;

fn line(t: f64, text: &str, chorus: bool) -> LoadedLine {
    LoadedLine {
        start: t,
        end: t + 2.8,
        text: text.into(),
        is_chorus: chorus,
        ..Default::default()
    }
}
fn book(lines: &[LoadedLine]) -> Book {
    Book::compile(lines, &Arrangement::compile(lines, None).cues)
}

#[test]
fn a_reprise_does_not_repeat_the_study_or_spill_across_sections() {
    let b = book(&[
        line(0., "开往海边的列车", false),
        line(3., "车窗起了雾", false),
        line(6., "再等一下", false),
        line(9., "说好不回头", true),
        line(12., "风吹起衣袖", true),
        line(15., "留一页空白", false),
        line(18., "说好不回头", true),
    ]);
    assert_eq!(b.slots.last().unwrap().number, 5);
    assert!(b.slots[1].second && !b.slots[2].pair);
    assert_eq!(
        b.slots.iter().map(|s| s.subject).collect::<Vec<_>>(),
        [1, 1, 5, 4, 4, 2, 3]
    );
    assert_eq!(b.slots[3].number, b.slots[4].number);
    assert_eq!(b.slots[6].stock, Stock::Span);
}

#[test]
fn memo_and_silence_keep_their_own_space() {
    let b = book(&[
        line(0., "潮水退去", false),
        line(3., "停", false),
        line(6., folia_core::INTERLUDE_TEXT, false),
        line(9., "等风再次升起", true),
    ]);
    assert_eq!(b.slots.last().unwrap().number, 4);
    assert_eq!(b.slots[1].stock, Stock::Detail);
    assert!(b.slots[2].rest);
    assert_eq!(b.slots[0].subject, 2);
    assert_eq!(b.slots[3].subject, 4);
    assert!(book(&[]).slots.is_empty());
}

#[test]
fn construction_follows_the_sung_attacks_across_a_pair_and_rewinds_exactly() {
    let mut lines = [line(0., "车站的灯", false), line(1.50, "微微发亮", false)];
    lines[0].words = vec![(0., 0.17, "车站".into()), (0.3, 0.55, "的灯".into())];
    let b = book(&lines);
    let sample = |i, t, amount| Gesture::at(&lines, i, b.slots[i], t, amount);
    assert!(b.slots[1].second);
    assert!(sample(0, 0.6, 1.).written > 0.38);
    assert_eq!(sample(0, 1.5, 1.).written, sample(1, 1.5, 1.).written);
    assert_eq!(sample(0, 0., 0.).written, 1.);
    let late = sample(1, 5., 1.);
    assert!(late.written > sample(0, 1., 1.).written);
    assert_eq!(late.written, sample(1, 5., 1.).written);
}

#[test]
fn camera_follows_the_baseline_then_crosses_the_elevation_without_a_cut_on_the_onset() {
    let lines = [
        line(0., "末班车过站", false),
        line(3., "霓虹在后退", false),
        line(6., "留给远方的信", false),
        line(9., "再见", false),
        line(12., "沿着光的切线", true),
        line(15., "把城市折叠", true),
        line(18., "窗外的天色", false),
    ];
    let score = Arrangement::compile(&lines, None);
    let b = Book::compile(&lines, &score.cues);
    let sample = |i, t, amount, flip| Passage::sample(&lines, &score.cues, &b, i, t, amount, flip);
    for (index, kind) in [
        (1, Move::Read),
        (2, Move::Down),
        (3, Move::Down),
        (4, Move::Right),
        (5, Move::Read),
    ] {
        let t = lines[index].start;
        let before = sample(index - 1, t - 0.00001, 1., false);
        let after = sample(index, t, 1., false);
        assert_eq!((before.kind, after.kind), (kind, kind));
        assert!((before.mix - after.mix).abs() < 0.0002);
        assert_eq!(sample(index, t, 0., false).kind, Move::Hold);
        assert_eq!(sample(index - 1, t - 0.00001, 1., false), before);
    }
    assert_eq!(sample(4, 12., 1., true).kind, Move::Left);
    assert_eq!(sample(5, 17.82, 1., false).kind, Move::Rise);
    assert_eq!(sample(6, 18., 1., false).kind, Move::Rise);
}

#[test]
fn camera_rebasing_preserves_the_position_of_every_point_on_the_arriving_structure() {
    for area in [
        [1920., 1080., 52., 867.],
        [690., 220., 38., 144.],
        [480., 720., 52., 610.],
    ] {
        let [w, h, _, _] = area;
        for kind in [Move::Right, Move::Left, Move::Down, Move::Rise] {
            let step = kind.step();
            let settled = Eye {
                offset: [-0.042, 0.038],
                zoom: 1.21,
                angle: -0.031,
            };
            let crossing = Eye {
                offset: add(settled.offset, step),
                ..settled
            };
            for p in [
                [w * 0.14, h * 0.12],
                [w * 0.8, h * 0.64],
                [w * 0.18, h * 0.51],
            ] {
                let a = crossing.project(p, step, area);
                let b = settled.project(p, [0.; 2], area);
                assert!((a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.0005);
            }
        }
    }
}

#[test]
fn clock_tracks_each_attack_and_rail_motion_crosses_the_section_boundary() {
    let mut lyrics = [
        line(0., "三、二、一", false),
        line(3., "再快一点", true),
        line(6., "飞出那道弯", false),
    ];
    lyrics[0].words = vec![
        (0., 0.3, "三".into()),
        (1., 1.2, "二".into()),
        (2., 2.5, "一".into()),
    ];
    let b = book(&lyrics);
    assert_eq!(b.slots[0].stock, Stock::Dial(3));
    assert!(count_in("5 4 3 2 1"));
    assert!(!count_in("一二三"));
    assert!(!count_in("一二三站"));
    assert!((b.gesture(&lyrics, 0, 0.55, 1.).written - 1. / 3.).abs() < 0.001);
    assert!(b.slots[1].continuous_rail(b.slots[2]));
    for t in [4., 5.98, 6.1, 7.5] {
        let a = b.gesture(&lyrics, 1, t, 1.);
        let z = b.gesture(&lyrics, 2, t, 1.);
        assert_eq!((a.written, a.travel), (z.written, z.travel));
    }
}
