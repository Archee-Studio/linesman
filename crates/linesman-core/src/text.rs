pub fn plain(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_string() } else { s.to_string() }
}

pub fn normal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, part) in text.split("%%").enumerate() {
        let part = if i == 0 {
            part
        } else {
            match part.chars().next() {
                Some('c' | 'C') => {
                    out.push('\u{2300}');
                    &part[1..]
                }
                Some('d' | 'D') => {
                    out.push('\u{b0}');
                    &part[1..]
                }
                Some('p' | 'P') => {
                    out.push('\u{b1}');
                    &part[1..]
                }
                _ => part,
            }
        };
        out.push_str(part);
    }
    out.replace(['\u{d8}', '\u{f8}'], "\u{2300}").replace(',', ".")
}

pub fn first_number(text: &str) -> Option<f64> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let tail = &text[start..];
    let end = tail.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(tail.len());
    tail[..end].trim_end_matches('.').parse().ok()
}
