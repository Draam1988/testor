//! Сравнение текстовых ответов: «0,5» = «0.5» = «1/2», регистр и ё/е не важны.

use icu_normalizer::ComposingNormalizerBorrowed;

/// Запас на погрешность вычислений: 1/3 и 0,333… без допуска не равны.
const EPS: f64 = 1e-9;

/// Невидимые знаки, которые приносят клавиатуры и копирование.
fn invisible(c: char) -> bool {
    matches!(c, '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}' | '\u{FE00}'..='\u{FE0F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// Один и тот же видимый текст — одна и та же строка: «й» одним знаком, без невидимых знаков.
pub fn visible_text(s: &str) -> String {
    let s: String = s.chars().filter(|c| !invisible(*c)).collect();
    ComposingNormalizerBorrowed::new_nfc().normalize(&s).into_owned()
}

/// Разные начертания апострофа, кавычек и тире — один знак.
pub fn plain_punctuation(s: &str) -> String {
    // Готовые дроби: «½» — «1/2», а «1½» — «1 1/2».
    let mut plain = String::with_capacity(s.len());
    for c in s.chars() {
        let fraction = match c {
            '½' => "1/2",
            '⅓' => "1/3",
            '⅔' => "2/3",
            '¼' => "1/4",
            '¾' => "3/4",
            '⅕' => "1/5",
            '⅖' => "2/5",
            '⅗' => "3/5",
            '⅘' => "4/5",
            '⅙' => "1/6",
            '⅚' => "5/6",
            '⅐' => "1/7",
            '⅛' => "1/8",
            '⅜' => "3/8",
            '⅝' => "5/8",
            '⅞' => "7/8",
            '⅑' => "1/9",
            '⅒' => "1/10",
            _ => {
                plain.push(c);
                continue;
            }
        };
        if plain.ends_with(|p: char| p.is_ascii_digit()) {
            plain.push(' ');
        }
        plain.push_str(fraction);
    }
    let s = plain;
    s.chars()
        .map(|c| match c {
            '’' | '‘' | 'ʼ' | 'ʹ' | '′' | '`' | '´' => '\'',
            '«' | '»' | '“' | '”' | '„' | '‟' | '″' => '"',
            '⁄' | '∕' => '/',
            '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' => '-',
            _ => c,
        })
        .collect()
}

/// Текст для сравнения: без лишних пробелов, нижний регистр, ё → е, без точки в конце.
pub fn normalize_text(s: &str) -> String {
    let lower = plain_punctuation(&visible_text(s)).to_lowercase().replace('ё', "е");
    let collapsed = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = collapsed.trim_end_matches('.').trim_end();
    // Ответ из одних точек — сам по себе ответ.
    if text.is_empty() { collapsed } else { text.to_string() }
}

/// Число из записи ученика: «0,5», «0.5», «,5», «+5», «-3», «−3», «1/2», «1 1/2», «1 000,5», «0,5.».
pub fn parse_number(s: &str) -> Option<f64> {
    let s = plain_punctuation(&visible_text(s)).trim().replace(',', ".");
    // Точка в конце предложения: «0,5.» (одиночную «5.» понимает разбор ниже).
    let s = if s.matches('.').count() > 1 { s.strip_suffix('.').unwrap_or(&s).trim_end() } else { &s };
    // «1 / 2» → «1/2»; смешанное «1 1/2» сохраняет пробел перед целой частью дроби.
    let s = s.split('/').map(str::trim).collect::<Vec<_>>().join("/");
    let (negative, body) = match s.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, s.strip_prefix('+').map_or(s.as_str(), str::trim_start)),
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
        // Разряды «1 000 000», «1 000,5».
        [first, middle @ .., last] if digits(first) && first.len() <= 3 && middle.iter().all(|p| p.len() == 3 && digits(p)) => {
            let whole = last.split('.').next().unwrap_or_default();
            if whole.len() == 3 && digits(whole) { parse_decimal(&parts.concat()) } else { None }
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
    // У малых чисел запас относительный: иначе 0 «равен» 0,0000000001.
    let eps = EPS * a.abs().max(b.abs()).min(1.0);
    (a - b).abs() <= tolerance.unwrap_or(0.0).abs() + eps
}

/// Подходит ли ответ ученика к одной из верных записей учителя.
/// Если обе записи — числа, сравниваются числа, но несокращённая дробь годится, только если
/// так записал учитель: 2/4 — не 1/2. Иначе (кроме `numeric`) — нормализованный текст.
pub fn text_answer_matches(given: &str, accepted: &[String], numeric: bool, tolerance: Option<f64>) -> bool {
    let given_number = parse_number(given);
    let given_text = normalize_text(given);
    if given_text.is_empty() {
        return false;
    }
    let given_digits = whole_number(given);
    let irregular = fraction(given).filter(|f| !f.is_reduced());
    accepted.iter().filter(|a| !a.trim().is_empty()).any(|a| match (given_number, parse_number(a)) {
        (Some(_), Some(_)) if irregular.is_some() => irregular == fraction(a),
        // Длинные целые в дробных числах неотличимы: 2^64 и 2^64 − 1.
        (Some(_), Some(_)) if tolerance.is_none_or(|t| t == 0.0) && given_digits.is_some() && whole_number(a).is_some() => {
            given_digits == whole_number(a)
        }
        (Some(g), Some(x)) => numbers_equal(g, x, tolerance),
        _ if numeric => false,
        _ => given_text == normalize_text(a),
    })
}

/// Дробь, как записана: без знака «+», ведущих нулей и нулевой дробной части.
#[derive(PartialEq)]
struct Fraction {
    negative: bool,
    whole: String,
    top: String,
    bottom: String,
}

impl Fraction {
    /// Обычная дробь из целых без общего делителя; ноль сверху — тоже. «2/4», «2,0/4», «,2/,4» — нет.
    fn is_reduced(&self) -> bool {
        let (Ok(top), Ok(bottom)) = (self.top.parse::<u128>(), self.bottom.parse::<u128>()) else { return false };
        let (mut a, mut b) = (top, bottom);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        top == 0 || a == 1
    }
}

fn fraction(s: &str) -> Option<Fraction> {
    let written = exact_number(s)?;
    let body = written.trim_start_matches(['-', '+']);
    let (whole, parts) = body.rsplit_once(' ').unwrap_or(("0", body));
    let (top, bottom) = parts.split_once('/')?;
    let clean = |p: &str| {
        let p = if p.contains('.') { p.trim_end_matches('0').trim_end_matches('.') } else { p };
        let p = p.trim_start_matches('0');
        if p.is_empty() { "0".to_string() } else { p.to_string() }
    };
    Some(Fraction { negative: written.starts_with('-'), whole: clean(whole), top: clean(top), bottom: clean(bottom) })
}

/// Целое без дробной части: знак и цифры без ведущих нулей.
fn whole_number(s: &str) -> Option<(bool, String)> {
    let written = exact_number(s)?;
    let (negative, digits) = match written.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, written.strip_prefix('+').unwrap_or(&written)),
    };
    if !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let digits = digits.trim_start_matches('0').to_string();
    Some((negative && !digits.is_empty(), digits))
}

/// Число, как записано, но без различий, которых не видно: пробелы внутри, запятая, точка в конце.
fn exact_number(s: &str) -> Option<String> {
    parse_number(s)?;
    let s = normalize_text(s).replace(',', ".");
    let s = s.split('/').map(str::trim).collect::<Vec<_>>().join("/");
    let (sign, body) = s.split_at(usize::from(s.starts_with(['-', '+'])));
    // «1 1/2» — смешанное число, пробел в нём значим; «1 000» — разряды.
    let body = if body.contains('/') { body.trim_start().to_string() } else { body.split_whitespace().collect() };
    Some(format!("{sign}{body}"))
}

/// «Только точная запись»: 0,5 — не 1/2, 1.1 — не 1.10. Запятая и точка в числе равны.
pub fn exact_answer_matches(given: &str, accepted: &[String]) -> bool {
    let key = |s: &str| exact_number(s).unwrap_or_else(|| normalize_text(s));
    let given = key(given);
    !given.is_empty() && accepted.iter().any(|a| key(a) == given)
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
    fn same_answer_in_other_characters() {
        let cases = [
            ("don’t", "don't"), ("don`t", "don't"), ("и\u{306}од", "йод"), ("е\u{308}лка", "ёлка"),
            ("x=−3", "x=-3"), ("кто–то", "кто-то"), ("«Да»", "\"Да\""), ("Па\u{200B}риж", "Париж"),
            ("Нью\u{A0}Йорк", "Нью Йорк"), ("+5", "5"), ("1 000,5", "1000,5"), ("1\u{202F}000", "1000"), ("0,5.", "0,5"),
        ];
        for (given, right) in cases {
            assert!(text_answer_matches(given, &s(&[right]), false, None), "{given:?} = {right:?}");
        }
        for (given, right) in [("0,5.", "0,5"), ("+5", "5"), ("1 000 000,5", "1000000.5")] {
            assert!(text_answer_matches(given, &s(&[right]), true, None), "{given:?} = {right:?}");
        }
        for (given, right) in [("и", "й"), ("+-5", "-5"), ("1 00,5", "100,5"), ("5", "-5"), ("кто то", "кто-то")] {
            assert!(!text_answer_matches(given, &s(&[right]), false, None), "{given:?} ≠ {right:?}");
        }
    }

    #[test]
    fn unreduced_fraction_is_wrong() {
        for (given, right) in [("2/4", "1/2"), ("2 / 4", "0,5"), ("-2/4", "-1/2"), ("−2/4", "-0,5"), ("1 2/4", "1,5"), ("4/2", "2"), ("10/20", "1/2"), ("02/4", "1/2"), ("2,0/4", "1/2"), ("2./4", "1/2"), (",2/,4", "1/2"), ("2/4", "4/8")] {
            assert!(!text_answer_matches(given, &s(&[right]), false, None), "{given:?} ≠ {right:?}");
            assert!(!text_answer_matches(given, &s(&[right]), true, Some(0.1)), "{given:?} ≠ {right:?} с допуском");
        }
        for (given, right) in [("2/4", "2/4"), ("2 / 4", "2/4"), ("1/2", "2/4"), ("0,5", "1/2"), ("3/2", "1 1/2"), ("1 1/2", "3/2"), ("5/1", "5"), ("½", "0,5"), ("0/5", "0"), ("1 0/5", "1"), ("+2/4", "2/4"), ("4/12", "04/12"), ("4/012", "4/12")] {
            assert!(text_answer_matches(given, &s(&[right]), true, None), "{given:?} = {right:?}");
        }
        assert!(text_answer_matches("2/4", &s(&["1/2", "2/4"]), false, None));
    }

    #[test]
    fn exact_notation() {
        for (given, right) in [("1/2", "1/2"), ("0.5", "0,5"), (" 1.10. ", "1.10"), ("Май", "май"), ("1 / 2", "1/2"), ("1/2", "1 / 2"), ("1 000", "1000"), ("− 3", "-3"), ("½", "1/2"), ("...", "...")] {
            assert!(exact_answer_matches(given, &s(&[right])), "{given:?} = {right:?}");
        }
        for (given, right) in [("2/4", "1/2"), ("0,5", "1/2"), ("1.1", "1.10"), ("", ""), ("1, 2", "1. 2"), ("11/2", "1 1/2"), ("4/2", "2")] {
            assert!(!exact_answer_matches(given, &s(&[right])), "{given:?} ≠ {right:?}");
        }
    }

    #[test]
    fn tiny_and_huge_numbers() {
        assert!(!numbers_equal(0.0, 1e-10, None));
        assert!(!numbers_equal(1e12, 1e12 + 1.0, None));
        assert!(numbers_equal(0.1 + 0.2, 0.3, None));
        assert!(numbers_equal(3.2, 3.1, Some(0.1)));
        let same = |a: &str, b: &str| text_answer_matches(a, &s(&[b]), true, None);
        assert!(!same("18446744073709551615", "18446744073709551616"));
        assert!(!same("-9007199254740993", "-9007199254740992"));
        assert!(same("18 446 744 073 709 551 616", "18446744073709551616"));
        assert!(same("007", "7") && same("-0", "0") && same("7,0", "7") && same("+7", "7"));
        assert!(text_answer_matches("x=½", &s(&["x=1/2"]), false, None) && exact_answer_matches("(½)", &s(&["(1/2)"])));
        assert!(same("⅛", "0,125") && same("2⅖", "2,4") && same("⅒", "1/10"));
        assert!(same("½", "0,5") && same("1½", "1,5") && same("1⁄2", "1/2"));
    }

    #[test]
    fn gap_ids_in_passage() {
        assert_eq!(passage_gap_ids("А {{g1}} и $x$ {{g2}}."), vec!["g1", "g2"]);
        assert_eq!(passage_gap_ids("$a{{g1}}b$ {{g2}}"), vec!["g2"], "внутри формулы метки нет");
        assert_eq!(passage_gap_ids("5\\$ {{g1}} 3$ {{g2}}"), vec!["g1", "g2"]);
        assert!(passage_gap_ids("{{}} {x}").is_empty());
    }
}
