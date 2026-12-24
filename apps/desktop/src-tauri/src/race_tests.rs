//! Одновременные действия телефонов, учителя и таймера: итог обязан быть согласованным.

use crate::answer::Answer;
use crate::error::{AppError, AppResult};
use crate::journal::Journal;
use crate::lessons::{JoinRequest, Lesson, LessonMode};
use crate::test_file::{TestDoc, Variant};
use crate::works::{tests::sample_doc, AttemptStatus, VariantMode, Work, WorkSettings};
use std::collections::HashSet;
use std::sync::Barrier;

const ROUNDS: usize = 1000;

/// Запускает оба действия как можно ближе друг к другу.
fn race<A: Send, B: Send>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B + Send) -> (A, B) {
    let barrier = Barrier::new(2);
    std::thread::scope(|s| {
        let left = s.spawn(|| {
            barrier.wait();
            a()
        });
        barrier.wait();
        let b = b();
        (left.join().unwrap(), b)
    })
}

/// Новый урок в том же журнале: новая база на каждый раунд была бы в разы медленнее.
fn next_lesson(j: &Journal) -> Lesson {
    if let Some(l) = j.active_lesson().unwrap() {
        j.end_lesson(&l.id, 2000).unwrap();
    }
    j.start_lesson(LessonMode::Open, None, None, 1000).unwrap()
}

fn join(j: &Journal, lesson: &Lesson, name: &str, code: &str) -> AppResult<String> {
    let req = JoinRequest { lesson_id: lesson.id.clone(), student_id: None, name: Some(name.into()), code: Some(code.into()) };
    Ok(j.join_lesson(&req, 1000)?.participant.id)
}

fn work(j: &Journal, lesson: &Lesson, doc: &TestDoc, settings: &WorkSettings, assignees: Option<&[String]>) -> Work {
    j.start_work(&lesson.id, doc, None, settings, assignees, 1000).unwrap()
}

/// Балл закрытой попытки равен баллу сохранённых ответов, а открытых в закрытой работе нет.
fn assert_consistent(j: &Journal, work: &Work) {
    let doc = j.work_doc(&work.id).unwrap();
    let ended = j.work(&work.id).unwrap().unwrap().ended_at.is_some();
    for a in j.attempts(&work.id).unwrap() {
        if a.status == AttemptStatus::InProgress {
            assert!(!ended, "попытка осталась «в процессе» после закрытия работы");
        } else {
            assert_eq!(a.score, Some(j.attempt_score(&doc, &a.id).unwrap()), "балл не совпал с ответами");
        }
    }
}

/// Вопрос с одним верным вариантом из образца и сам верный ответ.
fn right_answer(doc: &TestDoc) -> (String, Answer) {
    let q = doc.questions.iter().find(|q| q.kind == "single").unwrap();
    let id = q.options.iter().find(|o| o.correct).unwrap().id.clone();
    (q.id.clone(), Answer::Choice(vec![id]))
}

/// `ROUNDS` раз сталкивает верный ответ с действием, закрывающим попытку. Возвращает, сколько раз ответ успел и опоздал.
fn answer_against(close: impl Fn(&Journal, &Lesson, &Work, &str) -> AppResult<()> + Sync) -> (u32, u32) {
    let doc = sample_doc();
    let (qid, answer) = right_answer(&doc);
    let (mut saved, mut refused) = (0, 0);
    let j = Journal::in_memory().unwrap();
    for round in 0..ROUNDS {
        let lesson = next_lesson(&j);
        let pid = join(&j, &lesson, "Иванов", &lesson.join_code).unwrap();
        let w = work(&j, &lesson, &doc, &WorkSettings::default(), None);
        let attempt = j.open_attempt(&w, &pid, 1100).unwrap();
        // Кто стартует из готового потока, почти всегда успевает первым — чередуем.
        let answer = || j.save_answer(&w, &attempt, &qid, &answer, 1200);
        let close = || close(&j, &lesson, &w, &pid);
        let (a, c) = if round % 2 == 0 { race(answer, close) } else { let (c, a) = race(close, answer); (a, c) };
        c.unwrap();
        match a {
            Ok(()) => saved += 1,
            Err(_) => refused += 1,
        }
        assert_consistent(&j, &w);
    }
    (saved, refused)
}

/// Иначе тест не сталкивает действия, а выполняет их по очереди.
fn assert_both_outcomes((saved, refused): (u32, u32)) {
    assert!(saved > 0 && refused > 0, "встретился только один исход: {saved} / {refused}");
}

#[test]
fn answer_and_submit() {
    // Оба исхода не требуются: на медленной машине один из них может не встретиться ни разу.
    answer_against(|j, _, w, pid| {
        let attempt = j.attempt(&w.id, pid)?.unwrap();
        j.submit_attempt(w, &attempt, 1200).map(|_| ())
    });
}

#[test]
fn answer_and_end_of_work() {
    assert_both_outcomes(answer_against(|j, _, w, _| j.end_work(&w.id, 1200)));
}

#[test]
fn answer_and_end_of_lesson() {
    assert_both_outcomes(answer_against(|j, lesson, _, _| j.end_lesson(&lesson.id, 1200)));
}

#[test]
fn open_and_end_of_work() {
    let doc = sample_doc();
    let j = Journal::in_memory().unwrap();
    for _ in 0..ROUNDS {
        let lesson = next_lesson(&j);
        let pid = join(&j, &lesson, "Иванов", &lesson.join_code).unwrap();
        let w = work(&j, &lesson, &doc, &WorkSettings::default(), None);
        let (_, end) = race(|| j.open_attempt(&w, &pid, 1100), || j.end_work(&w.id, 1200));
        end.unwrap();
        assert_consistent(&j, &w);
    }
}

#[test]
fn same_name_is_taken_once() {
    let j = Journal::in_memory().unwrap();
    let lesson = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
    for i in 0..ROUNDS {
        let name = format!("Ученик {i}");
        let enter = || join(&j, &lesson, &name, &lesson.join_code);
        let (a, b) = race(enter, enter);
        assert!(a.is_ok() != b.is_ok(), "имя заняли {} телефона", usize::from(a.is_ok()) + usize::from(b.is_ok()));
        // Иначе список подписавшихся рос бы и каждый следующий вход замедлялся.
        j.remove_participant(&a.or(b).unwrap()).unwrap();
    }
}

#[test]
fn both_pupils_get_the_work_by_its_qr() {
    let j = Journal::in_memory().unwrap();
    let doc = sample_doc();
    for i in 0..ROUNDS {
        // Новый урок: работы одного урока копились бы, и каждый раунд был бы медленнее прошлого.
        let lesson = next_lesson(&j);
        let w = work(&j, &lesson, &doc, &WorkSettings::default(), Some(&[]));
        let (a, b) = race(
            || join(&j, &lesson, &format!("А{i} Первый"), &w.join_code).unwrap(),
            || join(&j, &lesson, &format!("Б{i} Второй"), &w.join_code).unwrap(),
        );
        let list = j.work(&w.id).unwrap().unwrap().assignees.unwrap();
        assert!(list.contains(&a) && list.contains(&b), "в списке работы не хватает ученика");
        j.end_work(&w.id, 1100).unwrap();
        j.remove_participant(&a).unwrap();
        j.remove_participant(&b).unwrap();
    }
}

#[test]
fn circle_gives_neighbours_different_variants() {
    let mut doc = sample_doc();
    let ids: Vec<String> = doc.questions.iter().map(|q| q.id.clone()).collect();
    let (left, right) = ids.split_at(ids.len() / 2);
    doc.variants = vec![
        Variant { id: "v1".into(), name: "Вариант 1".into(), question_ids: left.to_vec() },
        Variant { id: "v2".into(), name: "Вариант 2".into(), question_ids: right.to_vec() },
    ];
    let settings = WorkSettings { variant_mode: VariantMode::Circle, ..Default::default() };
    let j = Journal::in_memory().unwrap();
    for _ in 0..ROUNDS {
        let lesson = next_lesson(&j);
        let a = join(&j, &lesson, "Иванов", &lesson.join_code).unwrap();
        let b = join(&j, &lesson, "Петров", &lesson.join_code).unwrap();
        let w = work(&j, &lesson, &doc, &settings, None);
        let (a, b) = race(|| j.open_attempt(&w, &a, 1100).unwrap(), || j.open_attempt(&w, &b, 1100).unwrap());
        assert_eq!(HashSet::from([a.variant, b.variant]).len(), 2, "соседи получили один вариант");
    }
}

#[test]
fn locked_answer_is_accepted_once() {
    let doc = sample_doc();
    let (qid, right) = right_answer(&doc);
    let q = doc.questions.iter().find(|q| q.id == qid).unwrap();
    let wrong = Answer::Choice(vec![q.options.iter().find(|o| !o.correct).unwrap().id.clone()]);
    let settings = WorkSettings { lock_answers: true, ..Default::default() };
    let j = Journal::in_memory().unwrap();
    for _ in 0..ROUNDS {
        let lesson = next_lesson(&j);
        let pid = join(&j, &lesson, "Иванов", &lesson.join_code).unwrap();
        let w = work(&j, &lesson, &doc, &settings, None);
        let at = j.open_attempt(&w, &pid, 1100).unwrap();
        let (a, b) = race(|| j.save_answer(&w, &at, &qid, &right, 1200), || j.save_answer(&w, &at, &qid, &wrong, 1200));
        assert!(a.is_ok() != b.is_ok());
        let saved = j.answers(&at.id).unwrap().remove(&qid).unwrap();
        assert_eq!(saved, if a.is_ok() { right.clone() } else { wrong.clone() });
    }
}

#[test]
fn stale_copies_do_not_decide() {
    let j = Journal::in_memory().unwrap();
    let doc = sample_doc();
    let (qid, answer) = right_answer(&doc);
    let lesson = next_lesson(&j);
    let pid = join(&j, &lesson, "Иванов", &lesson.join_code).unwrap();
    let w = work(&j, &lesson, &doc, &WorkSettings::default(), None);
    let at = j.open_attempt(&w, &pid, 1100).unwrap();
    j.save_answer(&w, &at, &qid, &answer, 1150).unwrap();
    let score = j.submit_attempt(&w, &at, 1200).unwrap();
    // `w` и `at` помнят, что работа ещё идёт.
    assert!(j.save_answer(&w, &at, &qid, &Answer::Choice(vec![]), 1250).unwrap_err().0.contains("сдана"));
    assert_eq!(j.submit_attempt(&w, &at, 1300).unwrap(), score);
    assert_eq!(j.attempt(&w.id, &pid).unwrap().unwrap().submitted_at, Some(1200));
}

#[test]
fn removed_pupil_cannot_continue_with_an_old_request() {
    let j = Journal::in_memory().unwrap();
    let doc = sample_doc();
    let (qid, answer) = right_answer(&doc);
    let lesson = next_lesson(&j);
    let a = join(&j, &lesson, "Иванов", &lesson.join_code).unwrap();
    let b = join(&j, &lesson, "Петров", &lesson.join_code).unwrap();
    let w = work(&j, &lesson, &doc, &WorkSettings::default(), None);
    let at = j.open_attempt(&w, &a, 1100).unwrap();
    j.remove_participant(&a).unwrap();
    j.remove_participant(&b).unwrap();
    assert!(j.save_answer(&w, &at, &qid, &answer, 1200).is_err());
    assert!(j.submit_attempt(&w, &at, 1200).is_err());
    assert!(j.open_attempt(&w, &b, 1200).is_err());
    assert_eq!(j.attempts(&w.id).unwrap().len(), 1);
}

#[test]
fn personal_work_wins_over_opening_the_common_one() {
    let j = Journal::in_memory().unwrap();
    let doc = sample_doc();
    for _ in 0..ROUNDS / 2 {
        let lesson = next_lesson(&j);
        let pid = join(&j, &lesson, "Иванов", &lesson.join_code).unwrap();
        let common = work(&j, &lesson, &doc, &WorkSettings::default(), None);
        let only = [pid.clone()];
        let (opened, personal) = race(
            || j.open_attempt(&common, &pid, 1100),
            || j.start_work(&lesson.id, &doc, None, &WorkSettings::default(), Some(&only), 1100),
        );
        assert!(!(opened.is_ok() && personal.is_ok()), "ученик оказался в двух работах сразу");
    }
}

#[test]
fn broken_work_does_not_keep_others_open() {
    let j = Journal::in_memory().unwrap();
    let doc = sample_doc();
    let lesson = next_lesson(&j);
    let pid = join(&j, &lesson, "Иванов", &lesson.join_code).unwrap();
    let timed = WorkSettings { timer_minutes: Some(1), ..Default::default() };
    let good = work(&j, &lesson, &doc, &timed, Some(&[pid]));
    let bad = work(&j, &lesson, &doc, &timed, Some(&[]));
    j.conn().execute("UPDATE works SET test_snapshot = 'x' WHERE id = ?1", [&bad.id]).unwrap();
    j.work_doc_cache.lock().unwrap().clear();
    assert_eq!(j.close_expired_works(1_000_000).unwrap(), std::slice::from_ref(&good.id));
    assert!(j.work(&good.id).unwrap().unwrap().ended_at.is_some());
}

#[test]
fn overlong_name_is_refused() {
    let j = Journal::in_memory().unwrap();
    let lesson = next_lesson(&j);
    assert!(join(&j, &lesson, &"я".repeat(101), &lesson.join_code).is_err());
    assert!(join(&j, &lesson, &"я".repeat(100), &lesson.join_code).is_ok());
}

#[test]
fn failed_operation_leaves_no_trace() {
    let j = Journal::in_memory().unwrap();
    let failed: AppResult<()> = j.atomic(|| {
        j.create_class("5А", 1)?;
        // Вложенная операция входит в ту же транзакцию.
        let class = j.create_class("5Б", 1)?;
        j.add_students(&class.id, &["Иванов".into()], 1)?;
        Err(AppError::new("стоп"))
    });
    assert!(failed.is_err());
    assert!(j.classes().unwrap().is_empty());
    // И соединение после отката годится для следующей операции — в том числе после паники.
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        j.atomic(|| -> AppResult<()> {
            j.create_class("5В", 1)?;
            panic!("сбой посреди операции")
        })
    }));
    assert!(panicked.is_err());
    j.create_class("5Г", 1).unwrap();
    assert_eq!(j.classes().unwrap().len(), 1);
}

#[test]
fn failed_launch_keeps_the_current_lesson() {
    use crate::works::NewLesson;
    let j = Journal::in_memory().unwrap();
    let doc = sample_doc();
    let lesson = next_lesson(&j);
    let pid = join(&j, &lesson, "Иванов", &lesson.join_code).unwrap();
    let w = work(&j, &lesson, &doc, &WorkSettings::default(), None);
    let p = j.participants(&lesson.id).unwrap().remove(0);
    let attempt = j.open_attempt(&w, &p.id, 1100).unwrap();
    let launch = |doc: &TestDoc, new: Option<NewLesson>, assignees: Option<&[String]>| {
        j.launch_work(doc, None, &WorkSettings::default(), assignees, new.as_ref(), 5000)
    };
    let new = |mode, instead_of: Option<&String>| {
        Some(NewLesson { mode, class_id: None, room_code_id: None, instead_of: instead_of.cloned() })
    };
    let untouched = || {
        assert_eq!(j.active_lesson().unwrap().unwrap().id, lesson.id);
        assert!(j.work(&w.id).unwrap().unwrap().ended_at.is_none());
        assert_eq!(j.attempt(&w.id, &pid).unwrap().unwrap().status, attempt.status);
    };
    // Негодный тест, не выбранный класс, не тот урок, список учеников прежнего урока.
    let mut bad = doc.clone();
    bad.questions.clear();
    assert!(launch(&bad, new(LessonMode::Open, Some(&lesson.id)), None).is_err());
    untouched();
    assert!(launch(&doc, new(LessonMode::Named, Some(&lesson.id)), None).is_err());
    untouched();
    assert!(launch(&doc, new(LessonMode::Open, None), None).is_err());
    untouched();
    assert!(launch(&doc, new(LessonMode::Open, Some(&"другой".to_string())), None).is_err());
    untouched();
    assert!(launch(&doc, new(LessonMode::Open, Some(&lesson.id)), Some(std::slice::from_ref(&pid))).is_err());
    untouched();

    let done = launch(&doc, new(LessonMode::Open, Some(&lesson.id)), None).unwrap();
    assert!(done.lesson_ended && done.lesson_started);
    let now = j.active_lesson().unwrap().unwrap();
    assert!(now.id != lesson.id && done.work.lesson_id == now.id);
    assert_eq!(j.attempt(&w.id, &pid).unwrap().unwrap().status, AttemptStatus::Closed);
    // В идущем уроке новый не начинается.
    j.end_work(&done.work.id, 6000).unwrap();
    let done = launch(&doc, None, None).unwrap();
    assert!(!done.lesson_ended && !done.lesson_started && done.work.lesson_id == now.id);
}
