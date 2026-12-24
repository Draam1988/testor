//! Косвенные признаки со страницы ученика. В счёт уходов не входят и сами ничего не доказывают.
use crate::activity::PageClock;
use crate::error::AppResult;
use crate::journal::Journal;
use crate::works::Attempt;
use rusqlite::params;
use serde::{Deserialize, Serialize};

const MAX_PER_REQUEST: usize = 100;
const MAX_PER_ATTEMPT: u32 = 1_000;

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PhoneSignal {
    pub id: String,
    /// "internet" — запрос наружу удался; `ms` — сколько подряд удавался.
    /// "focus" — страница видна, но фокус у чужого окна. Неизвестные виды пропускаются.
    pub kind: String,
    /// Время по часам телефона: нужно, только если страницу успели перезагрузить.
    pub at: u64,
    #[serde(default)]
    pub ms: u64,
    pub load: String,
    pub mono: u64,
    #[serde(default)]
    pub question: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Signal {
    pub started_at: u64,
    pub ms: u64,
    /// Номер вопроса, как его видел ученик.
    pub question: Option<u32>,
}

impl Journal {
    /// Повтор с тем же id уточняет длительность: она только растёт.
    pub fn record_signals(&self, attempt: &Attempt, signals: &[PhoneSignal], page: &PageClock, until: Option<u64>, now: u64) -> AppResult<()> {
        self.atomic(|| {
            let conn = self.conn();
            let ended: Option<i64> = conn.query_row(
                "SELECT COALESCE(a.submitted_at, w.ended_at) FROM attempts a JOIN works w ON w.id = a.work_id WHERE a.id = ?1",
                [&attempt.id],
                |r| r.get(0),
            )?;
            let end = [ended.map(|t| t as u64), until].into_iter().flatten().fold(now, u64::min);
            let mut count: u32 = conn.query_row("SELECT COUNT(*) FROM phone_signals WHERE attempt_id = ?1", [&attempt.id], |r| r.get(0))?;
            for s in signals.iter().take(MAX_PER_REQUEST) {
                if !["focus", "internet"].contains(&s.kind.as_str()) || s.id.is_empty() || s.id.len() > 100 {
                    continue;
                }
                let at = match page.mono {
                    Some(sent) if page.load.as_deref() == Some(&s.load) => now.saturating_sub(sent.saturating_sub(s.mono)),
                    _ => s.at.min(now),
                }
                .max(attempt.started_at);
                if at >= end {
                    continue;
                }
                let updated = conn.execute(
                    "UPDATE phone_signals SET ms = MAX(ms, MIN(?3, MAX(0, ?4 - at))) WHERE attempt_id = ?1 AND signal_id = ?2",
                    params![attempt.id, s.id, i64::try_from(s.ms).unwrap_or(i64::MAX), end as i64],
                )?;
                if updated > 0 || count >= MAX_PER_ATTEMPT {
                    continue;
                }
                let question = s.question.as_deref().filter(|q| q.len() <= 100);
                conn.execute(
                    "INSERT INTO phone_signals (attempt_id, signal_id, kind, at, ms, question_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![attempt.id, s.id, s.kind, at as i64, s.ms.min(end - at) as i64, question],
                )?;
                count += 1;
            }
            Ok(())
        })
    }

    /// Срабатывала ли проверка интернета за последний месяц: адрес мог умереть, а сертификат — истечь.
    pub fn internet_check_worked(&self, now: u64) -> AppResult<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM phone_signals WHERE kind = 'internet' AND at > ?1)",
            [now.saturating_sub(30 * 24 * 3_600_000) as i64],
            |r| r.get(0),
        )?)
    }

    pub fn signals(&self, attempt: &Attempt, kind: &str) -> AppResult<Vec<Signal>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT at, ms, question_id FROM phone_signals WHERE attempt_id = ?1 AND kind = ?2 ORDER BY at, signal_id")?;
        let rows = stmt.query_map(params![attempt.id, kind], |r| {
            let question: Option<String> = r.get(2)?;
            Ok(Signal {
                started_at: r.get::<_, i64>(0)? as u64,
                ms: r.get::<_, i64>(1)? as u64,
                question: question.and_then(|id| attempt.question_order.iter().position(|q| *q == id)).map(|i| i as u32 + 1),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}
