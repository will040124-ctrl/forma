//! Compact artist marks use the name, not an arbitrary track's cover.
use super::*;

fn initials(name: &str) -> String {
    let mut words = name
        .split_whitespace()
        .filter_map(|word| word.chars().find(|ch| ch.is_alphanumeric()));
    let Some(first) = words.next() else {
        return "♪".into();
    };
    if first.is_ascii_alphabetic() {
        std::iter::once(first)
            .chain(words.last())
            .map(|ch| ch.to_ascii_uppercase())
            .collect()
    } else {
        name.chars()
            .filter(|ch| ch.is_alphanumeric())
            .take(2)
            .collect()
    }
}

pub(super) fn portrait(name: &str, size: f32, palette: ControlPalette) -> AnyElement {
    let [shadow, mid, soft, bright] = sleeve::sleeve_inks(name);
    let (a, b, ink) = if palette.is_dark() {
        (shadow, mid, bright)
    } else {
        (mid, bright, shadow)
    };
    let inset = size * 0.085;
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(
            144.,
            linear_color_stop(rgb(b), 0.),
            linear_color_stop(rgb(a), 1.),
        ))
        .border_1()
        .border_color(rgb(soft).opacity(0.44))
        .child(
            div()
                .absolute()
                .left(px(inset))
                .top(px(inset))
                .right(px(inset))
                .bottom(px(inset))
                .rounded_full()
                .border_1()
                .border_color(rgb(ink).opacity(0.27))
                .bg(rgb(if palette.is_dark() { shadow } else { bright }).opacity(0.68)),
        )
        .child(
            div()
                .relative()
                .text_color(rgb(ink))
                .text_size(px((size * 0.245).clamp(11., 45.)))
                .font_weight(FontWeight::SEMIBOLD)
                .child(initials(name)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn artist_marks_are_stable_and_short() {
        for (name, printed) in [
            ("  岛屿来信", "岛屿"),
            ("Mara Ellis", "ME"),
            ("♪", "♪"),
            ("佐藤 優", "佐藤"),
            ("주연", "주연"),
            ("Olive", "O"),
        ] {
            assert_eq!(initials(name), printed);
        }
    }
}
