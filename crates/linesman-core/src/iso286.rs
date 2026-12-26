const RANGES: [f64; 13] = [3.0, 6.0, 10.0, 18.0, 30.0, 50.0, 80.0, 120.0, 180.0, 250.0, 315.0, 400.0, 500.0];
const FINE: [f64; 25] = [
    3.0, 6.0, 10.0, 14.0, 18.0, 24.0, 30.0, 40.0, 50.0, 65.0, 80.0, 100.0, 120.0, 140.0, 160.0, 180.0, 200.0, 225.0,
    250.0, 280.0, 315.0, 355.0, 400.0, 450.0, 500.0,
];
const IT: [[i32; 13]; 7] = [
    [4, 5, 6, 8, 9, 11, 13, 15, 18, 20, 23, 25, 27],
    [6, 8, 9, 11, 13, 16, 19, 22, 25, 29, 32, 36, 40],
    [10, 12, 15, 18, 21, 25, 30, 35, 40, 46, 52, 57, 63],
    [14, 18, 22, 27, 33, 39, 46, 54, 63, 72, 81, 89, 97],
    [25, 30, 36, 43, 52, 62, 74, 87, 100, 115, 130, 140, 155],
    [40, 48, 58, 70, 84, 100, 120, 140, 160, 185, 210, 230, 250],
    [60, 75, 90, 110, 130, 160, 190, 220, 250, 290, 320, 360, 400],
];
const SHAFT: [(&str, [i32; 13]); 8] = [
    ("d", [-20, -30, -40, -50, -65, -80, -100, -120, -145, -170, -190, -210, -230]),
    ("e", [-14, -20, -25, -32, -40, -50, -60, -72, -85, -100, -110, -125, -135]),
    ("f", [-6, -10, -13, -16, -20, -25, -30, -36, -43, -50, -56, -62, -68]),
    ("g", [-2, -4, -5, -6, -7, -9, -10, -12, -14, -15, -17, -18, -20]),
    ("k", [0, 1, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4, 5]),
    ("m", [2, 4, 6, 7, 8, 9, 11, 13, 15, 17, 20, 21, 23]),
    ("n", [4, 8, 10, 12, 15, 17, 20, 23, 27, 31, 34, 37, 40]),
    ("p", [6, 12, 15, 18, 22, 26, 32, 37, 43, 50, 56, 62, 68]),
];
const SHAFT_FINE: [(&str, [i32; 25]); 2] = [
    ("r", [10, 15, 19, 23, 23, 28, 28, 34, 34, 41, 43, 51, 54, 63, 65, 68, 77, 80, 84, 94, 98, 108, 114, 126, 132]),
    (
        "s",
        [14, 19, 23, 28, 28, 35, 35, 43, 43, 53, 59, 71, 79, 92, 100, 108, 122, 130, 140, 158, 170, 190, 208, 232, 252],
    ),
];
const DELTA: [[i32; 4]; 13] = [
    [0, 0, 0, 0],
    [1, 3, 4, 6],
    [2, 3, 6, 7],
    [3, 3, 7, 9],
    [3, 4, 8, 12],
    [4, 5, 9, 14],
    [5, 6, 11, 16],
    [5, 7, 13, 19],
    [6, 7, 15, 23],
    [6, 9, 17, 26],
    [7, 9, 20, 29],
    [7, 11, 21, 32],
    [7, 13, 23, 34],
];

fn step(bounds: &[f64], nominal: f64) -> Option<usize> {
    if nominal > 0.0 { bounds.iter().position(|b| nominal <= *b) } else { None }
}

fn fundamental(letter: &str, grade: usize, nominal: f64) -> Option<i32> {
    if let Some((_, row)) = SHAFT_FINE.iter().find(|r| r.0 == letter) {
        return Some(row[step(&FINE, nominal)?]);
    }
    let row = SHAFT.iter().find(|r| r.0 == letter)?;
    Some(if letter == "k" && grade > 7 { 0 } else { row.1[step(&RANGES, nominal)?] })
}

pub fn limits(fit: &str, nominal: f64) -> Option<(f64, f64)> {
    let cut = fit.find(|c: char| c.is_ascii_digit())?;
    let (letter, grade) = (&fit[..cut], fit[cut..].parse::<usize>().ok()?);
    let index = step(&RANGES, nominal)?;
    let width = f64::from(IT.get(grade.checked_sub(5)?)?[index]);
    let (upper, lower) = match letter {
        "h" => (0.0, -width),
        "H" => (width, 0.0),
        "js" | "JS" => (width / 2.0, -width / 2.0),
        "d" | "e" | "f" | "g" => {
            let es = f64::from(fundamental(letter, grade, nominal)?);
            (es, es - width)
        }
        "D" | "E" | "F" | "G" => {
            let low = -f64::from(fundamental(&letter.to_lowercase(), grade, nominal)?);
            (low + width, low)
        }
        "K" | "M" | "N" | "P" => {
            let last = if letter == "P" { 7 } else { 8 };
            let near = if letter == "K" && grade <= last { 7 } else { grade };
            let base = -fundamental(&letter.to_lowercase(), near, nominal)?;
            let extra = if grade <= last { DELTA[index][grade - 5] } else { 0 };
            let top = f64::from(base + extra);
            (top, top - width)
        }
        _ => {
            let low = f64::from(fundamental(letter, grade, nominal)?);
            (low + width, low)
        }
    };
    Some((upper / 1000.0, lower / 1000.0))
}

#[cfg(test)]
mod tests {
    use super::limits;

    #[test]
    fn known_fits() {
        let known = [
            ("H7", 25.0, 0.021, 0.0),
            ("H8", 25.0, 0.033, 0.0),
            ("g6", 25.0, -0.007, -0.020),
            ("k6", 25.0, 0.015, 0.002),
            ("m6", 35.0, 0.025, 0.009),
            ("p6", 50.0, 0.042, 0.026),
            ("s6", 60.0, 0.072, 0.053),
            ("js6", 20.0, 0.0065, -0.0065),
            ("F7", 40.0, 0.050, 0.025),
            ("H9", 9.0, 0.036, 0.0),
            ("P7", 30.0, -0.014, -0.035),
            ("K7", 30.0, 0.006, -0.015),
        ];
        for (fit, d, upper, lower) in known {
            let got = limits(fit, d).unwrap_or((9.0, 9.0));
            assert!((got.0 - upper).abs() < 1e-9 && (got.1 - lower).abs() < 1e-9, "{fit} {d}: {got:?}");
        }
        assert!(limits("Q7", 25.0).is_none() && limits("H7", 900.0).is_none());
    }
}
