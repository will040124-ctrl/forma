// LRC-style time tags such as `[01:23.45]` and `<01:23.456>`.

/// A time tag found in a string; `start..end` is its byte range including the brackets.
pub struct Tag {
    pub time: f64,
    pub start: usize,
    pub end: usize,
}

/// Accept ordinary player exports as well as the canonical mm:ss.xx form.
/// Fractions are optional, with one to three digits after a dot or colon.
pub fn parse_clock(s: &str) -> Option<f64> {
    let (minutes, rest) = s.split_once(':')?;
    let (seconds, fraction) = rest.split_at_checked(2)?;
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    if !(1..=3).contains(&minutes.len()) || !digits(minutes) || !digits(seconds)
        || seconds.as_bytes()[0] >= b'6' {
        return None;
    }
    let decimals = if fraction.is_empty() {
        0.
    } else {
        let part = fraction.strip_prefix(['.', ':'])?;
        if !(1..=3).contains(&part.len()) || !digits(part) {
            return None;
        }
        part.parse::<f64>().ok()? / 10f64.powi(part.len() as i32)
    };
    Some(minutes.parse::<f64>().ok()? * 60. + seconds.parse::<f64>().ok()? + decimals)
}

/// Finds every `open`…`close` tag whose body is a clock, in order.
pub fn scan(s: &str, open: char, close: char) -> Vec<Tag> {
    let mut tags = Vec::new();
    let mut from = 0;
    while let Some(offset) = s[from..].find(open) {
        let start = from + offset;
        // The longest supported clock is 999:59.999. A malformed run of
        // opening brackets must not trigger a scan of the remaining file.
        let Some(len) = s.as_bytes()[start + 1..].iter().take(11).position(|&b| b == close as u8) else {
            from = start + 1;
            continue;
        };
        let end = start + len + 2;
        match parse_clock(&s[start + 1..end - 1]) {
            Some(time) => {
                tags.push(Tag { time, start, end });
                from = end;
            }
            None => from = start + 1,
        }
    }
    tags
}

/// Splits a line that opens with one or more `[mm:ss.xx]` tags into the first tag's time and the text after the tags.
pub fn leading(line: &str) -> Option<(f64, &str)> {
    let mut time = None;
    let mut rest = line;
    while let Some(body) = rest.strip_prefix('[') {
        let Some((clock, after)) = body.split_once(']') else { break };
        let Some(tag_time) = parse_clock(clock) else { break };
        time.get_or_insert(tag_time);
        rest = after;
    }
    Some((time?, rest))
}
