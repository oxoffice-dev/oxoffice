//! General in a cell too narrow for its full text: Excel shows fewer
//! decimals, then scientific notation, then `#`. The candidates come from the
//! most to the least detailed; the caller keeps the first one that fits.

/// The shorter texts General can show for a finite number, most detailed
/// first, `full` (the text General shows in a wide cell) excluded.
pub(crate) fn general_candidates(value: f64) -> Vec<String> {
    let magnitude = value.abs();
    let mut out: Vec<String> = Vec::new();
    let mut push = |text: String| {
        if out.last() != Some(&text) {
            out.push(text);
        }
    };
    // Fewer decimals: while the rounded text still says something (a number
    // below one keeps two significant digits, or Excel prefers its
    // scientific form).
    let mut fixed_last: Option<String> = None;
    for decimals in (0..=9usize).rev() {
        let text = format!("{value:.decimals$}");
        let text = if decimals > 0 {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        };
        let text = if text == "-0" { "0".to_owned() } else { text };
        let significant = text
            .chars()
            .filter(char::is_ascii_digit)
            .skip_while(|digit| *digit == '0')
            .count();
        if magnitude >= 1.0 || significant >= 2 {
            push(text);
        } else if decimals == 0 {
            fixed_last = Some(text);
        }
    }
    if magnitude != 0.0 {
        for decimals in (0..=5usize).rev() {
            let text = format!("{magnitude:.decimals$e}");
            let (mantissa, exponent) = text.split_once('e').expect("an exponent");
            let mantissa = if decimals > 0 {
                mantissa.trim_end_matches('0').trim_end_matches('.')
            } else {
                mantissa
            };
            let exponent: i32 = exponent.parse().expect("an exponent number");
            push(format!(
                "{}{mantissa}E{}{:02}",
                if value < 0.0 { "-" } else { "" },
                if exponent < 0 { '-' } else { '+' },
                exponent.abs()
            ));
        }
    }
    out.extend(fixed_last);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a column of `n` characters shows (`render-text`'s Numbers sheet,
    /// Excel's own export): the first candidate of at most `n` characters.
    fn shown(value: f64, n: usize) -> String {
        general_candidates(value)
            .into_iter()
            .find(|text| text.chars().count() <= n)
            .unwrap_or_else(|| "#".to_owned())
    }

    #[test]
    fn general_gives_up_decimals_then_digits_then_goes_scientific_as_excels_columns_do() {
        for (value, n, text) in [
            (1234567.891, 7, "1234568"),
            (1234567.891, 3, "#"),
            (0.000012345, 7, "1.2E-05"),
            (0.000012345, 3, "0"),
            (123456789.123, 7, "1.2E+08"),
            (123456789.123, 3, "#"),
            (std::f64::consts::PI, 7, "3.14159"),
            (std::f64::consts::PI, 3, "3.1"),
            (std::f64::consts::PI, 2, "3"),
            (123456789012.0, 9, "1.235E+11"),
        ] {
            assert_eq!(shown(value, n), text, "{value} in {n} characters");
        }
    }
}
