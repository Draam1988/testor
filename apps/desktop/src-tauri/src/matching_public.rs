//! Opaque right-hand IDs for phones; stored answers and teacher reports stay canonical.
use crate::{answer::Answer, error::{AppError, AppResult}, journal::{new_id, Journal}, test_file::Question, works::{Attempt, MatchingData}};
use rusqlite::params;
use std::collections::HashMap;
use serde_json::Value;

pub fn aliases(j: &Journal, attempt: &Attempt, q: &Question) -> AppResult<HashMap<String, String>> {
    let conn = j.conn();
    let tx = conn.unchecked_transaction()?;
    for item in MatchingData::of(q).rights() {
        tx.execute("INSERT OR IGNORE INTO matching_aliases (attempt_id, question_id, canonical_id, public_id) VALUES (?1, ?2, ?3, ?4)", params![attempt.id, q.id, item.id, new_id()])?;
    }
    let map = tx.prepare("SELECT canonical_id, public_id FROM matching_aliases WHERE attempt_id = ?1 AND question_id = ?2")?
        .query_map(params![attempt.id, q.id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<HashMap<String, String>, _>>()?;
    tx.commit()?;
    Ok(map)
}
pub fn encode_data(data: &mut Value, map: &HashMap<String, String>) {
    if let Some(rights) = data["right"].as_array_mut() {
        for item in rights {
            if let Some(alias) = item["id"].as_str().and_then(|id| map.get(id)) { item["id"] = Value::String(alias.clone()); }
        }
    }
}
pub fn encode_answer(answer: &mut Answer, map: &HashMap<String, String>) {
    if let Answer::Map(values) = answer {
        for value in values.values_mut() { if let Some(alias) = map.get(value) { *value = alias.clone(); } }
    }
}
pub fn decode_answer(answer: &Answer, map: &HashMap<String, String>) -> AppResult<Answer> {
    let Answer::Map(values) = answer else { return Err(AppError::new("Неверный формат соответствия")); };
    let mut result = values.clone();
    for value in result.values_mut() {
        if value.is_empty() { continue; }
        *value = map.iter().find(|(_, alias)| *alias == value).map(|(id, _)| id.clone())
            .ok_or_else(|| AppError::new("Неизвестный вариант ответа — обновите страницу работы"))?;
    }
    Ok(Answer::Map(result))
}
