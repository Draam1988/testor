//! Правила автопроверки версии 0.1 — заморожены, не править.
//!
//! По ним досчитываются баллы за вопросы в попытках, закрытых до появления `attempts.scored`:
//! сумма там записана по этим правилам, и разбор должен с ней сходиться. Нынешние правила —
//! `answer_check.rs` и `works.rs::grade_question`.

use crate::answer::Answer;
use crate::scores::Checked;
use crate::test_file::Question;
use crate::works::{grade_question, ClozeData, MatchingData, OrderingData, ShortData};

pub fn check(q: &Question, answer: &Answer) -> Checked {
    let mut parts = std::collections::BTreeMap::new();
    let right = match (q.kind.as_str(), answer) {
        ("short", _) => {
            let d = ShortData::of(q);
            text_answer_matches(answer.text(), &d.answers, d.numeric, d.tolerance)
        }
        ("matching", Answer::Map(m)) => {
            parts = MatchingData::of(q).pairs.iter().map(|p| (p.id.clone(), m.get(&p.id) == Some(&p.id))).collect();
            parts.values().all(|r| *r)
        }
        ("matching", _) => false,
        ("ordering", _) => {
            let d = OrderingData::of(q);
            answer.choice().iter().map(String::as_str).eq(d.items.iter().map(|i| i.id.as_str()))
        }
        ("cloze", Answer::Map(m)) => {
            for g in ClozeData::of(q).ordered() {
                let right = m.get(&g.id).is_some_and(|v| match g.kind.as_str() {
                    "select" => !v.is_empty() && g.correct.as_deref() == Some(v.as_str()),
                    _ => text_answer_matches(v, &g.answers, false, None),
                });
                parts.insert(g.id.clone(), right);
            }
            !parts.is_empty() && parts.values().all(|r| *r)
        }
        // У вопросов с вариантами правило не менялось.
        _ => return Checked { earned: grade_question(q, answer), parts },
    };
    Checked { earned: if right { q.points } else { 0.0 }, parts }
}

/// Запас на погрешность вычислений: 1/3 и 0,333… без допуска не равны.
const EPS: f64 = 1e-9;

/// Текст для сравнения: без лишних пробелов, нижний регистр, ё → е, без точки в конце.
fn normalize_text(s: &str) -> String {
    let lower = s.to_lowercase().replace('ё', "е");
    let collapsed = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.trim_end_matches('.').trim_end().to_string()
}

/// Число из записи ученика: «0,5», «0.5», «,5», «-3», «−3», «1/2», «1 1/2», «1 000».
fn parse_number(s: &str) -> Option<f64> {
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

fn numbers_equal(a: f64, b: f64, tolerance: Option<f64>) -> bool {
    (a - b).abs() <= tolerance.unwrap_or(0.0).abs() + EPS
}

/// Подходит ли ответ ученика к одной из верных записей учителя.
/// Если обе записи — числа, сравниваются числа; иначе (кроме `numeric`) — нормализованный текст.
fn text_answer_matches(given: &str, accepted: &[String], numeric: bool, tolerance: Option<f64>) -> bool {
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
