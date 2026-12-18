//! Score the syllables of a phrase before measuring it. A long vowel or
//! a strong verb can take the large face. Particles leave room for it.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(in crate::lyrics_page::studio) enum Accent {
    #[default]
    None,
    Slice,
    Halo,
    Wake,
    Weight,
}

#[derive(Clone, Copy)]
pub(in crate::lyrics_page::studio) struct Direction {
    pub style: LyricStyle,
    pub plate: Option<u8>,
    pub seed: u64,
    pub automatic: bool,
    pub hero: bool,
    pub long_line: bool,
    pub vertical: bool,
    pub reduced: bool,
}

fn character(s: &str) -> Option<char> {
    s.chars().find(|&c| !c.is_whitespace() && !punctuation(c))
}

fn particle(c: char) -> bool {
    "的地得了把在与和是着也就又吗呀啊哦呢のにをはもへがとでてなを而".contains(c)
}

fn symbol(c: char) -> Accent {
    use Accent::*;
    match c {
        '日' | '光' | '明' | '月' | '耀' | '晴' | '晨' | '亮' | '星' | '眼' | '空' | '夜'
        | '夢' | '梦' | '陽' | '阳' | '圆' | '白' | '雪' => Halo,
        '破' | '撞' | '燃' | '斩' | '裂' | '撕' | '醒' | '爆' | '墜' | '火' | '砕' | '碎'
        | '奔' | '跑' | '断' | '狂' | '击' | '突' | '穿' | '切' | '落' | '電' | '电' | '壊' => {
            Slice
        }
        '風' | '风' | '海' | '云' | '雲' | '雨' | '潮' | '飞' | '飛' | '浪' | '流' | '水'
        | '漂' | '浮' | '花' | '遠' | '远' | '声' | '波' | '羽' => Wake,
        _ => None,
    }
}

fn candidate(text: &str, plan: &[Unit], times: &[GraphemeTiming], seed: u64) -> Option<usize> {
    plan.iter()
        .enumerate()
        .filter_map(|(i, u)| {
            let part = &text[u.bytes.clone()];
            let c = character(part)?;
            if particle(c) || !c.is_alphanumeric() {
                return None;
            }
            let span = times
                .get(u.voice.start)
                .zip(times.get(u.voice.end - 1))
                .map_or(0., |(a, b)| (b.end - a.start).clamp(0., 1.15));
            let stress = match symbol(c) {
                Accent::Slice => 1.7,
                Accent::Halo => 1.41,
                Accent::Wake => 1.,
                _ => 0.,
            };
            // The song breaks ties between near-equal durations, never frame time.
            let tie = (((seed as u32)
                .wrapping_add(i as u32)
                .wrapping_mul(2654435761))
                >> 24) as f64
                / 1024.;
            Some((i, stress + span + tie))
        })
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(i, _)| i)
}

impl Direction {
    fn style_for(
        self,
        part: &str,
        peak: bool,
        index: usize,
        count: usize,
    ) -> (LetterArt, Option<LyricFont>) {
        let mut art = LetterArt::default();
        let Some(c) = character(part) else {
            return (art, None);
        };
        let symbol = symbol(c);
        let light = particle(c);
        let tall = peak && (self.hero || symbol != Accent::None || count > 2);
        let side = if (self.seed as usize ^ index) & 1 == 0 {
            -1.
        } else {
            1.
        };
        let latin = part.is_ascii();
        let dense = self.long_line || count > 6 || part.chars().count() > 4;
        let mut face = None;
        if tall && !part.chars().any(punctuation) {
            art.accent = if symbol == Accent::None {
                Accent::Weight
            } else {
                symbol
            };
        }
        match self.style {
            LyricStyle::Mad => {
                if self.vertical {
                    art.scale = if tall {
                        1.10
                    } else if light {
                        0.69
                    } else {
                        0.91
                    };
                    return (art, Some(LyricFont::Marker));
                }
                let hit = self.plate == Some(7);
                let close = self.plate == Some(8);
                let still = matches!(self.plate, Some(4 | 6));
                if tall {
                    art.scale = if hit {
                        1.72
                    } else if still {
                        1.24
                    } else if close {
                        1.41
                    } else {
                        1.51
                    };
                    art.rise = if still || close { 0. } else { -0.036 };
                    art.turn = if hit { side * 0.083 } else { 0. };
                    face = Some(if still || close {
                        LyricFont::Marker
                    } else if symbol == Accent::Wake {
                        LyricFont::Display
                    } else {
                        LyricFont::Auto
                    });
                } else {
                    art.scale = if light {
                        0.60
                    } else if hit {
                        0.79
                    } else {
                        0.88
                    };
                    art.rise = if still {
                        side * 0.054
                    } else if close {
                        side * 0.112
                    } else if hit {
                        side * 0.31
                    } else {
                        side * 0.207
                    };
                    art.turn = if hit && !latin { side * 0.075 } else { 0. };
                    if light || hit || (self.hero && !close && !still) {
                        face = Some(LyricFont::Marker);
                    }
                }
                if !cjk(c) {
                    art.turn = 0.;
                }
            }
            LyricStyle::Album => {
                art.scale = if tall {
                    1.265
                } else if light {
                    0.72
                } else {
                    0.93
                };
                art.rise = if tall { 0. } else { side * 0.108 };
                art.turn = if tall { side * 0.061 } else { 0. };
                if tall && self.hero {
                    face = Some(LyricFont::Sans);
                } else if light {
                    face = Some(LyricFont::Marker);
                }
            }
            LyricStyle::Coast => {
                // Keep the writing within the painted waist of the carriage.
                let on_train = self.plate == Some(7);
                art.scale = if tall {
                    if on_train { 1.12 } else { 1.24 }
                } else if light {
                    0.79
                } else {
                    0.96
                };
                art.rise = if on_train {
                    0.
                } else if tall {
                    -0.044
                } else {
                    side * 0.084
                };
            }
            LyricStyle::Monet => {
                art.scale = if tall {
                    if self.vertical { 1.115 } else { 1.19 }
                } else if light {
                    0.79
                } else {
                    0.936
                };
                art.rise = if self.vertical { 0. } else { side * 0.062 };
                art.turn = side * 0.039;
                if light || (!tall && !self.hero) {
                    face = Some(LyricFont::Marker);
                } else if tall && symbol == Accent::Halo {
                    face = Some(LyricFont::Display);
                }
            }
            _ => {}
        }
        if dense || self.reduced {
            let weight = if self.reduced {
                0.27
            } else if self.long_line {
                0.41
            } else {
                0.59
            };
            art.scale = 1. + (art.scale - 1.) * weight;
            art.rise *= weight;
            art.turn *= weight;
        }
        if self.reduced {
            art.turn = 0.;
        }
        (art, face)
    }

    pub(in crate::lyrics_page::studio) fn apply(
        self,
        window: &Window,
        text: &str,
        plan: &mut [Unit],
        times: &[GraphemeTiming],
        probe: &gpui::SharedString,
    ) {
        let peak = candidate(text, plan, times, self.seed);
        let count = plan.len();
        for (i, u) in plan.iter_mut().enumerate() {
            let part = &text[u.bytes.clone()];
            let (art, face) = self.style_for(part, peak == Some(i), i, count);
            if self.automatic
                && let Some(choice) = face
            {
                let mut style = fonts::typeface(
                    window,
                    self.style,
                    choice,
                    self.hero,
                    probe,
                    part.is_ascii(),
                );
                if self.style == LyricStyle::Mad && choice == LyricFont::Auto {
                    style.font_weight = gpui::FontWeight::BLACK;
                }
                u.face = Some(Box::new(style));
            }
            if i > 0 && u.gap.abs() < 0.22 && self.style != LyricStyle::Monet {
                u.gap = match self.style {
                    LyricStyle::Mad if !self.long_line && art.accent == Accent::Halo => 0.233,
                    LyricStyle::Mad if self.plate == Some(7) => 0.138,
                    LyricStyle::Mad => 0.083,
                    LyricStyle::Album => 0.114,
                    _ => 0.087,
                };
            }
            u.art = art;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn poster_responds_to_phrasing_without_splitting_words() {
        let dir = Direction {
            style: LyricStyle::Mad,
            plate: Some(7),
            seed: 11,
            automatic: true,
            hero: true,
            long_line: false,
            vertical: false,
            reduced: false,
        };
        let words = plan("the 破格");
        assert_eq!(&"the 破格"[words[0].bytes.clone()], "the");
        assert_eq!(candidate("the 破格", &words, &[], 11), Some(1));
        let (loud, face) = dir.style_for("破", true, 1, 3);
        let (soft, thin) = dir.style_for("的", false, 0, 3);
        assert!(loud.scale > 2. * soft.scale);
        assert_ne!(face, thin);
        assert_eq!(loud.accent, Accent::Slice);
        let (still, _) = Direction {
            reduced: true,
            ..dir
        }
        .style_for("破", true, 1, 3);
        assert_eq!(still.turn, 0.);
        assert!(still.scale < loud.scale);
        let dense = Direction {
            long_line: true,
            ..dir
        };
        let (small, _) = dense.style_for("的", false, 0, 4);
        assert!(small.scale > 0.8 && small.rise.abs() < 0.15);
        let (hero, _) = dense.style_for("破", true, 1, 4);
        assert!(hero.scale < 1.33);
        let (car, _) = Direction {
            style: LyricStyle::Coast,
            ..dir
        }
        .style_for("海", true, 1, 4);
        assert_eq!(car.rise, 0.);
        assert!(car.scale <= 1.12);

        let shore = Direction {
            style: LyricStyle::Coast,
            plate: None,
            ..dir
        };
        let (wake, wake_face) = shore.style_for("海", true, 1, 4);
        let (particle, particle_face) = shore.style_for("的", false, 0, 4);
        assert_eq!(wake.accent, Accent::Wake);
        assert!(wake.scale > particle.scale && wake.rise < 0.);
        assert!(wake_face.is_none() && particle_face.is_none());
    }
}
