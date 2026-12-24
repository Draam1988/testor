//! Ответ ученика на вопрос. Форма зависит от типа вопроса; в журнале хранится как JSON.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Ответ ученика.
/// - список id — выбор вариантов (один / несколько / верно-неверно); на этапе 3 — порядок элементов;
/// - текст — краткий ответ (на этапе 5 — развёрнутый);
/// - словарь — этапы 3–4: соответствие (левый → правый), пропуски (пропуск → ответ).
///
/// Старые записи журнала (списки id) читаются без миграции.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Answer {
    Choice(Vec<String>),
    Text(String),
    Map(BTreeMap<String, String>),
}

/// Ни одного видимого знака.
fn blank(s: &str) -> bool {
    // Знаки, которые сами по себе ничего не показывают: пустой Брайль, заглушка вложения, служебные, одиночные ударения.
    let nothing = |c: char| {
        c.is_whitespace()
            || c.is_control()
            || matches!(c, '\u{0300}'..='\u{036F}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}' | '\u{2065}' | '\u{206A}'..='\u{206F}'
                | '\u{2800}' | '\u{FFF0}'..='\u{FFFC}' | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}')
    };
    crate::answer_check::visible_text(s).chars().all(nothing)
}

impl Answer {
    /// Ответ снят: ничего не выбрано, пустой текст, все пропуски пустые.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Choice(ids) => ids.is_empty(),
            Self::Text(t) => blank(t),
            Self::Map(m) => m.values().all(|v| blank(v)),
        }
    }

    /// Выбранные id (пусто для других форм ответа).
    pub fn choice(&self) -> &[String] {
        match self {
            Self::Choice(ids) => ids,
            _ => &[],
        }
    }

    /// Текст ответа (пусто для других форм).
    pub fn text(&self) -> &str {
        match self {
            Self::Text(t) => t,
            _ => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_forms() {
        let parse = |s: &str| serde_json::from_str::<Answer>(s).unwrap();
        assert_eq!(parse(r#"["a","b"]"#), Answer::Choice(vec!["a".into(), "b".into()]));
        assert_eq!(parse(r#""0,5""#), Answer::Text("0,5".into()));
        assert_eq!(parse(r#"{"l1":"r2"}"#), Answer::Map(BTreeMap::from([("l1".into(), "r2".into())])));
        // Старые записи журнала — списки id — читаются как выбор.
        assert_eq!(parse("[]"), Answer::Choice(vec![]));
        assert_eq!(serde_json::to_string(&Answer::Text("x".into())).unwrap(), r#""x""#);
    }

    #[test]
    fn emptiness() {
        assert!(Answer::Choice(vec![]).is_empty());
        assert!(Answer::Text("  ".into()).is_empty());
        assert!(Answer::Map(BTreeMap::from([("a".into(), " ".into())])).is_empty());
        assert!(!Answer::Text("0".into()).is_empty());
        assert_eq!(Answer::Text("x".into()).choice(), &[] as &[String]);
        assert_eq!(Answer::Choice(vec!["a".into()]).text(), "");
    }
}
