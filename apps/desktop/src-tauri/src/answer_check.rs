//! Сравнение текстовых ответов: «0,5» = «0.5» = «1/2», регистр и ё/е не важны.

/// Запас на погрешность вычислений: 1/3 и 0,333… без допуска не равны.
const EPS: f64 = 1e-9;

/// Текст для сравнения: без лишних пробелов, нижний регистр, ё → е, без точки в конце.
pub fn normalize_text(s: &str) -> String {
    let lower = s.to_lowercase().replace('ё', "е");
    let collapsed = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.trim_end_matches('.').trim_end().to_string()
}

/// Число из записи ученика: «0,5», «0.5», «,5», «-3», «−3», «1/2», «1 1/2», «1 000».
pub fn parse_number(s: &str) -> Option<f64> {
    let s = s.trim().replace(['−', '–', '—'], "-").replace(',', ".");
    // «1 / 2» → «1/2»; смешанное «1 1/2» сохраняет пробел перед целой частью дроби.
    let s = s.split('/').map(str::trim).collect::<Vec<_>>().join("/");
    let (negative, body) = match s.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, s.as_str()),
    };
    let value = parse_unsigned(body)?;
    Some(if negative { -value } else { value })
}

fn parse_unsigned(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    let digits = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit());
    match parts.as_slice() {
        [one] => parse_simple(one),
        // Смешанное число «1 1/2».
        [whole, frac] if frac.contains('/') && digits(whole) => Some(parse_decimal(whole)? + parse_fraction(frac)?),
        // Разряды «1 000 000».
        [first, rest @ ..] if digits(first) && first.len() <= 3 && rest.iter().all(|p| p.len() == 3 && digits(p)) => {
            parts.concat().parse().ok()
        }
        _ => None,
    }
}

fn parse_simple(s: &str) -> Option<f64> {
    if s.contains('/') {
        parse_fraction(s)
    } else {
        parse_decimal(s)
    }
}

fn parse_fraction(s: &str) -> Option<f64> {
    let (a, b) = s.split_once('/')?;
    let (a, b) = (parse_decimal(a)?, parse_decimal(b)?);
    (b != 0.0).then(|| a / b)
}

/// Десятичная запись без знака: «12», «0.5», «.5», «5.».
fn parse_decimal(s: &str) -> Option<f64> {
    let ok = s.chars().any(|c| c.is_ascii_digit())
        && s.chars().all(|c| c.is_ascii_digit() || c == '.')
        && s.matches('.').count() <= 1;
    if ok {
        s.parse().ok()
    } else {
        None
    }
}

pub fn numbers_equal(a: f64, b: f64, tolerance: Option<f64>) -> bool {
    (a - b).abs() <= tolerance.unwrap_or(0.0).abs() + EPS
}

/// Подходит ли ответ ученика к одной из верных записей учителя.
/// Если обе записи — числа, сравниваются числа; иначе (кроме `numeric`) — нормализованный текст.
pub fn text_answer_matches(given: &str, accepted: &[String], numeric: bool, tolerance: Option<f64>) -> bool {
    let given_number = parse_number(given);
    let given_text = normalize_text(given);
    if given_text.is_empty() {
        return false;
    }
    accepted.iter().filter(|a| !a.trim().is_empty()).any(|a| match (given_number, parse_number(a)) {
        (Some(g), Some(x)) => numbers_equal(g, x, tolerance),
        _ if numeric => false,
        _ => given_text == normalize_text(a),
    })
}

/// Метки пропусков `{{id}}` в тексте, в порядке появления. Метки внутри формул `$…$` не считаются;
/// `\$` — буквальный доллар (как в `splitMath` на стороне TypeScript).
pub fn passage_gap_ids(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut ids = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && chars.get(i + 1) == Some(&'$') {
            i += 2;
            continue;
        }
        if c == '$' {
            // Закрывающий «$» — формула целиком пропускается.
            let mut j = i + 1;
            let mut end = None;
            while j < chars.len() {
                if chars[j] == '\\' {
                    j += 2;
                    continue;
                }
                if chars[j] == '$' {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(e) = end {
                i = e + 1;
                continue;
            }
        }
        if c == '{' && chars.get(i + 1) == Some(&'{') {
            let mut j = i + 2;
            let mut id = String::new();
            while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_' || chars[j] == '-') {
                id.push(chars[j]);
                j += 1;
            }
            if !id.is_empty() && chars.get(j) == Some(&'}') && chars.get(j + 1) == Some(&'}') {
                ids.push(id);
                i = j + 2;
                continue;
            }
        }
        i += 1;
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn numbers_in_any_notation() {
        for (text, value) in [
            ("0,5", 0.5), ("0.5", 0.5), (",5", 0.5), (" 5. ", 5.0), ("1/2", 0.5), ("1 / 2", 0.5),
            ("1 1/2", 1.5), ("-3", -3.0), ("−3", -3.0), ("– 2,5", -2.5), ("1 000", 1000.0), ("12", 12.0),
        ] {
            assert_eq!(parse_number(text), Some(value), "{text}");
        }
        for text in ["", "abc", "1/0", "1.2.3", "1 2", "1/2/3", "--1", "1e5", "."] {
            assert_eq!(parse_number(text), None, "{text}");
        }
    }

    #[test]
    fn text_normalization() {
        assert_eq!(normalize_text("  Ёлка   зелёная. "), "елка зеленая");
        assert_eq!(normalize_text("ПАРИЖ"), "париж");
    }

    #[test]
    fn matching() {
        let accepted = s(&["0,5", "половина"]);
        assert!(text_answer_matches("1/2", &accepted, false, None));
        assert!(text_answer_matches(" Половина ", &accepted, false, None));
        assert!(!text_answer_matches("0,25", &accepted, false, None));
        assert!(!text_answer_matches("", &accepted, false, None));
        // numeric: ответ обязан быть числом
        assert!(!text_answer_matches("половина", &s(&["0,5"]), true, None));
        // допуск
        assert!(text_answer_matches("3,14", &s(&["3.14159"]), true, Some(0.01)));
        assert!(!text_answer_matches("3,1", &s(&["3.14159"]), true, Some(0.01)));
        // без допуска 1/3 ≠ 0,33
        assert!(!text_answer_matches("0,33", &s(&["1/3"]), true, None));
        // пустые записи в списке верных игнорируются
        assert!(!text_answer_matches("", &s(&[""]), false, None));
    }

    #[test]
    fn gap_ids_in_passage() {
        assert_eq!(passage_gap_ids("А {{g1}} и $x$ {{g2}}."), vec!["g1", "g2"]);
        assert_eq!(passage_gap_ids("$a{{g1}}b$ {{g2}}"), vec!["g2"], "внутри формулы метки нет");
        assert_eq!(passage_gap_ids("5\\$ {{g1}} 3$ {{g2}}"), vec!["g1", "g2"]);
        assert!(passage_gap_ids("{{}} {x}").is_empty());
    }
}
