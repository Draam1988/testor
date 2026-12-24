//! Тест целиком в одном файле Excel: экспорт и импорт.
//!
//! Листы: «Как заполнять», «Тест» (паспорт и параметры запуска), «Задания» (строка — вопрос,
//! правится руками) и «Картинки» (сами картинки текстом base64 — файл самодостаточен).
//! Правильные ответы отмечаются «*», соответствие пишется «слева = справа» («= лишний»),
//! пропуски — «[[Париж|Paris]]» и «[[*4|5|22]]» (как в быстром вводе).

use crate::error::{AppError, AppResult};
use crate::journal::new_id;
use crate::test_file::{AnswerOption, Asset, Question, TestDoc, Variant};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use calamine::{open_workbook, Data, DataRef, Xlsx, XlsxError};
use rust_xlsxwriter::{Color, Format, Workbook};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

const SHEET_HELP: &str = "Как заполнять";
const SHEET_TEST: &str = "Тест";
const SHEET_Q: &str = "Задания";
const SHEET_IMG: &str = "Картинки";
/// Предел текста в ячейке Excel — 32 767 знаков; с запасом.
const CHUNK: usize = 30_000;

/// Столько знаков (по счёту Excel) помещается в ячейку.
const CELL_MAX: usize = 32_767;

fn fits(text: &str) -> bool {
    text.len() <= CELL_MAX || text.encode_utf16().count() <= CELL_MAX
}

/// Текст для отчёта: слишком длинный обрывается, а не срывает всю выгрузку.
pub fn cell_part(text: &str) -> String {
    if fits(text) {
        return text.to_string();
    }
    let mut left = CELL_MAX - 1;
    let part: String = text.chars().take_while(|c| left.checked_sub(c.len_utf16()).map(|n| left = n).is_some()).collect();
    format!("{part}…")
}

/// Правила записи ответов в таблице. Нет или 1 — таблица прежней версии: без «===» и отмены через «\».
const NOTATION_KEY: &str = "Версия записи";
const NOTATION: u32 = 2;

/// Подписи типов в таблице (в этом порядке) и их внутренние имена.
const KINDS: &[(&str, &str)] = &[
    ("Один ответ", "single"),
    ("Несколько ответов", "multiple"),
    ("Верно / неверно", "truefalse"),
    ("Краткий ответ", "short"),
    ("Соответствие", "matching"),
    ("Порядок", "ordering"),
    ("Пропуски", "cloze"),
    ("Развёрнутый ответ", "essay"),
];

fn kind_label(kind: &str) -> &str {
    KINDS.iter().find(|(_, k)| *k == kind).map_or(kind, |(l, _)| l)
}

fn kind_from_label(s: &str) -> Option<&'static str> {
    let key = norm(s);
    KINDS.iter().find(|(l, k)| norm(l) == key || *k == key).map(|(_, k)| *k)
}

/// Сравнение подписей: без регистра, пробелов вокруг и «ё».
fn norm(s: &str) -> String {
    s.trim().to_lowercase().replace('ё', "е").split_whitespace().collect::<Vec<_>>().join(" ")
}

// ── Экранирование и разбор записей ────────────────────────────────────────

/// Текст ответа в ячейке: «*» в начале — отметка верного, поэтому настоящую звёздочку и «\» экранируем.
fn esc(text: &str) -> String {
    if text.starts_with('*') || text.starts_with('\\') {
        format!("\\{text}")
    } else {
        text.to_string()
    }
}

/// (текст, верный?) из ячейки варианта ответа.
fn unesc(cell: &str) -> (String, bool) {
    if let Some(rest) = cell.strip_prefix('*') {
        (rest.trim().to_string(), true)
    } else if let Some(rest) = cell.strip_prefix('\\') {
        (rest.to_string(), false)
    } else {
        (cell.to_string(), false)
    }
}

/// Запись прежних версий: делит первый « = », даже если есть « === ».
fn split_old_pair(s: &str) -> Option<(String, String)> {
    split_by_equals(&s.chars().collect::<Vec<_>>())
}

/// Делит пару. Обычно — по первому « = » вне формул `$…$`. Знак « = » есть и в самих частях —
/// пишется более длинный « === »: делит самый длинный (от трёх знаков), первый из таких.
fn split_pair(s: &str) -> Option<(String, String)> {
    let chars: Vec<char> = s.chars().collect();
    let mut longest: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < chars.len() {
        let len = chars[i..].iter().take_while(|c| **c == '=').count();
        if len >= 3 && stands_alone(&chars, i, len) && longest.is_none_or(|(_, l)| len > l) {
            longest = Some((i, len));
        }
        i += len.max(1);
    }
    match longest {
        Some((at, len)) => Some(cut_pair(&chars, at, len)),
        None => split_by_equals(&chars),
    }
}

/// Знак отделён пробелами. Справа — пробел или ничего: пробелы в конце ячейки не хранятся.
fn stands_alone(chars: &[char], at: usize, len: usize) -> bool {
    at > 0 && chars[at - 1] == ' ' && chars.get(at + len).is_none_or(|c| *c == ' ')
}

fn cut_pair(chars: &[char], at: usize, len: usize) -> (String, String) {
    (chars[..at - 1].iter().collect(), chars.get(at + len + 1..).unwrap_or_default().iter().collect())
}

/// По первому « = » вне формул.
fn split_by_equals(chars: &[char]) -> Option<(String, String)> {
    let mut in_math = false;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '$' => in_math = !in_math,
            '=' if !in_math && stands_alone(chars, i, 1) => return Some(cut_pair(chars, i, 1)),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Пара одной записью — такой, которую `split_pair` разделит обратно на те же части.
fn join_pair(left: &str, right: &str) -> String {
    let (left, right) = (left.trim(), right.trim());
    // Со знака «=» начинается лишний вариант, поэтому перед таким левым — пробел.
    let gap = if left.starts_with('=') { " " } else { "" };
    std::iter::once(1)
        .chain(3..)
        .map(|n| format!("{gap}{left} {} {right}", "=".repeat(n)))
        .find(|s| split_pair(s.trim_end()).is_some_and(|(l, r)| l.trim() == left && r.trim() == right))
        .unwrap_or_default()
}

// ── Данные вопроса ────────────────────────────────────────────────────────

fn str_of(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

fn arr<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Ставит «\» перед знаками записи пропусков, которые в самом тексте — просто знаки.
/// Перед знаком уже есть «\» — добавляется ещё одна: при чтении снимается ровно одна.
fn escape_marks(text: &str, needs: impl Fn(&[char], usize) -> Option<bool>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        if let Some(special) = needs(&chars, i) {
            if special || (i > 0 && chars[i - 1] == '\\') {
                out.push('\\');
            }
        }
        out.push(*c);
    }
    out
}

/// За скобкой — такая же, возможно после «\». Только у таких скобок «\» снимается: `\\[2pt]` и `\[x\]` в формулах — сами по себе.
fn doubled(chars: &[char], i: usize) -> bool {
    chars[i + 1..].iter().find(|c| **c != '\\') == Some(&chars[i])
}

/// Текст вокруг пропусков: «[[» в нём — не пропуск.
fn escape_around(text: &str, before_gap: bool) -> String {
    let mut out = escape_marks(text, |chars, i| {
        let next = chars.get(i + 1);
        let special = next == Some(&'[') || (next.is_none() && before_gap);
        (chars[i] == '[' && (special || doubled(chars, i))).then_some(special)
    });
    // «\» вплотную к пропуску отменила бы его: лишний пробел лучше потерянного пропуска.
    if before_gap && out.ends_with('\\') {
        out.push(' ');
    }
    out
}

/// Вариант внутри `[[…]]`; `*` в начале — отметка верного.
fn escape_alternative(text: &str, correct: bool) -> String {
    let text = text.trim();
    let mut out = escape_marks(text, |chars, i| match chars[i] {
        '|' => Some(true),
        ']' => {
            let special = chars.get(i + 1).is_none_or(|c| *c == ']');
            (special || doubled(chars, i)).then_some(special)
        }
        _ => None,
    });
    if correct {
        out.insert(0, '*');
    } else if text.trim_start_matches('\\').starts_with('*') {
        out.insert(0, '\\');
    }
    // «\» в конце слилась бы с разделителем.
    if out.ends_with('\\') {
        out.push(' ');
    }
    out
}

/// Метки пропусков в тексте: (начало, конец, пропуск). Прочие `{{…}}` — например, `$x^{{2}}$` — просто текст.
fn gap_marks<'a>(passage: &[char], gaps: &'a [Value]) -> Vec<(usize, usize, &'a Value)> {
    let mut marks = Vec::new();
    let mut i = 0;
    while i < passage.len() {
        if passage[i..].starts_with(&['{', '{']) {
            let id: String = passage[i + 2..].iter().take_while(|c| **c != '{' && **c != '}').collect();
            let end = i + 2 + id.chars().count();
            if let Some(gap) = gaps.iter().find(|g| str_of(g, "id") == id).filter(|_| passage[end..].starts_with(&['}', '}'])) {
                marks.push((i, end + 2, gap));
                i = end + 2;
                continue;
            }
        }
        i += 1;
    }
    marks
}

/// Пропуски `{{id}}` → `[[Париж|Paris]]` / `[[*4|5|22]]` и картинки вариантов подряд.
fn passage_to_text(data: &Value) -> (String, Vec<String>) {
    let passage: Vec<char> = str_of(data, "passage").chars().collect();
    let text = |from: usize, to: usize| passage[from..to].iter().collect::<String>();
    let gaps = arr(data, "gaps");
    let (mut out, mut images) = (String::new(), Vec::new());
    let mut done = 0;
    for (start, end, gap) in gap_marks(&passage, gaps) {
        out.push_str(&escape_around(&text(done, start), true));
        done = end;
        let alternatives: Vec<String> = if str_of(gap, "kind") == "select" {
            let correct = str_of(gap, "correct");
            images.extend(arr(gap, "options").iter().map(|o| str_of(o, "imageId")));
            arr(gap, "options").iter().map(|o| escape_alternative(&str_of(o, "text"), str_of(o, "id") == correct)).collect()
        } else {
            let answers: Vec<&str> = arr(gap, "answers").iter().filter_map(Value::as_str).collect();
            images.extend(answers.iter().map(|_| String::new()));
            answers.iter().map(|a| escape_alternative(a, false)).collect()
        };
        out.push_str(&format!("[[{}]]", alternatives.join("|")));
    }
    out.push_str(&escape_around(&text(done, passage.len()), false));
    (out, images)
}

/// Содержимое `[[…]]` после открывающих скобок: варианты (текст, верный?) и где оно кончилось.
/// `escapes` — «\» отменяет знаки записи; в таблицах прежних версий она была обычным знаком.
fn read_gap(chars: &[char], mut i: usize, escapes: bool) -> Option<(Vec<(String, bool)>, usize)> {
    let mut alternatives = Vec::new();
    let (mut text, mut correct, mut blank) = (String::new(), false, true);
    loop {
        let at_start = blank && !correct;
        let slashes = if escapes { chars[i..].iter().take_while(|c| **c == '\\').count() } else { 0 };
        let next = *chars.get(i + slashes)?;
        if slashes > 0 {
            // Перед знаком записи снимается одна «\», и он — обычный знак.
            let mark = match next {
                '|' => true,
                // Скобка в конце варианта стоит перед «|» или закрывающими «]]».
                ']' => chars.get(i + slashes + 1) == Some(&'|') || doubled(chars, i + slashes),
                '*' => at_start,
                _ => false,
            };
            text.extend(std::iter::repeat_n('\\', slashes - usize::from(mark)));
            blank = false;
            i += slashes;
            if mark {
                text.push(next);
                i += 1;
            }
            continue;
        }
        let closed = next == ']' && chars.get(i + 1) == Some(&']');
        if next == '|' || closed {
            alternatives.push((text.trim().to_string(), correct));
            (text, correct, blank) = (String::new(), false, true);
            if closed {
                return Some((alternatives, i + 2));
            }
        } else if next == '*' && at_start {
            correct = true;
        } else {
            blank &= next.is_whitespace();
            text.push(next);
        }
        i += 1;
    }
}

/// `[[…]]` → пропуски; возвращает (passage с `{{id}}`, gaps). `images` — картинки всех вариантов подряд.
fn text_to_passage(text: &str, images: &[Option<String>], escapes: bool) -> (String, Vec<Value>) {
    let chars: Vec<char> = text.chars().collect();
    let mut passage = String::new();
    let mut gaps = Vec::new();
    let mut images = images.iter();
    // Дошли до конца без «]]» — не закроется и ни один следующий.
    let mut closes = true;
    let mut i = 0;
    while i < chars.len() {
        let slashes = if escapes { chars[i..].iter().take_while(|c| **c == '\\').count() } else { 0 };
        if slashes > 0 {
            let mark = chars.get(i + slashes) == Some(&'[') && doubled(&chars, i + slashes);
            passage.extend(std::iter::repeat_n('\\', slashes - usize::from(mark)));
            i += slashes;
            if mark {
                passage.push('[');
                i += 1;
            }
            continue;
        }
        let opens = closes && chars[i] == '[' && chars.get(i + 1) == Some(&'[');
        let gap = if opens { read_gap(&chars, i + 2, escapes) } else { None };
        closes &= !opens || gap.is_some();
        let Some((alternatives, end)) = gap else {
            passage.push(chars[i]);
            i += 1;
            continue;
        };
        i = end;
        // Пустой вариант — лишняя черта, если только у него нет картинки.
        let alternatives: Vec<(String, bool, Option<String>)> = alternatives
            .into_iter()
            .map(|(text, correct)| (text, correct, images.next().cloned().flatten()))
            .filter(|(text, correct, image)| !text.is_empty() || *correct || image.is_some())
            .collect();
        let id = format!("g{}", &new_id().replace('-', "")[..8]);
        if let Some(right) = alternatives.iter().position(|(_, correct, _)| *correct) {
            let options: Vec<Value> = alternatives.iter().map(|(text, _, image)| json!({ "id": new_id(), "text": text, "imageId": image })).collect();
            let correct = options[right]["id"].clone();
            gaps.push(json!({ "id": id, "kind": "select", "answers": [], "options": options, "correct": correct }));
        } else {
            let answers: Vec<String> = alternatives.into_iter().map(|(text, ..)| text).filter(|t| !t.is_empty()).collect();
            gaps.push(json!({ "id": id, "kind": "input", "answers": answers, "options": [], "correct": Value::Null }));
        }
        passage.push_str(&format!("{{{{{id}}}}}"));
    }
    (passage, gaps)
}

/// Записи «Ответ k» вопроса: (текст, id картинки).
fn entries(q: &Question) -> Vec<(String, Vec<String>)> {
    let d = &q.data;
    let img = |s: Option<&String>| s.cloned().unwrap_or_default();
    match q.kind.as_str() {
        "single" | "multiple" | "truefalse" => q
            .options
            .iter()
            .map(|o| (format!("{}{}", if o.correct { "*" } else { "" }, if o.correct { o.text.clone() } else { esc(&o.text) }), vec![img(o.image_id.as_ref())]))
            .collect(),
        "short" => arr(d, "answers").iter().filter_map(Value::as_str).filter(|a| !a.trim().is_empty()).map(|a| (a.to_string(), vec![])).collect(),
        "matching" => {
            let mut list: Vec<(String, Vec<String>)> = arr(d, "pairs")
                .iter()
                .map(|p| {
                    (
                        join_pair(&str_of(p, "left"), &str_of(p, "right")),
                        vec![img(opt_str(p, "leftImageId").as_ref()), img(opt_str(p, "rightImageId").as_ref())],
                    )
                })
                .collect();
            list.extend(arr(d, "extras").iter().map(|x| (format!("= {}", str_of(x, "text")), vec![img(opt_str(x, "imageId").as_ref())])));
            list
        }
        "ordering" => arr(d, "items").iter().map(|i| (str_of(i, "text"), vec![img(opt_str(i, "imageId").as_ref())])).collect(),
        "cloze" => vec![passage_to_text(d)],
        _ => Vec::new(),
    }
}

// ── Экспорт ───────────────────────────────────────────────────────────────

/// Имена картинок в таблице: img1, img2… по порядку появления.
#[derive(Default)]
struct ImageNames {
    order: Vec<String>,
}

impl ImageNames {
    fn name(&mut self, id: &str) -> String {
        if id.is_empty() {
            return String::new();
        }
        let pos = self.order.iter().position(|x| x == id).unwrap_or_else(|| {
            self.order.push(id.to_string());
            self.order.len() - 1
        });
        format!("img{}", pos + 1)
    }
}

pub fn export(doc: &TestDoc, path: &Path) -> AppResult<()> {
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold();
    let head = Format::new().set_bold().set_background_color(Color::RGB(0xEFE9DC));
    let wrap = Format::new().set_text_wrap();
    let plain = Format::new().set_num_format("@");
    let text = Format::new().set_num_format("@").set_text_wrap();
    let muted = Format::new().set_font_color(Color::RGB(0x7D7979));

    // Какие вопросы в каком порядке и в каком варианте.
    let mut rows: Vec<(String, &Question)> = Vec::new();
    if doc.variants.is_empty() {
        rows.extend(doc.questions.iter().map(|q| (String::new(), q)));
    } else {
        // Строки собираются в варианты по названию: одинаковые и пустые названия слили бы варианты.
        let mut taken: Vec<String> = Vec::new();
        for (i, v) in doc.variants.iter().enumerate() {
            let base = if v.name.trim().is_empty() { format!("Вариант {}", i + 1) } else { v.name.trim().to_string() };
            let name = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} ({n})"))).find(|n| !taken.contains(n)).unwrap_or(base);
            rows.extend(doc.variant_questions(Some(&v.id)).into_iter().map(|q| (name.clone(), q)));
            taken.push(name);
        }
    }
    let mut names = ImageNames::default();
    let table: Vec<Vec<(String, Vec<String>)>> = rows.iter().map(|(_, q)| entries(q)).collect();
    for ((variant, q), list) in rows.iter().zip(&table) {
        if std::iter::once(&q.text).chain(list.iter().map(|(t, _)| t)).any(|t| !fits(t)) {
            let number = rows.iter().filter(|(v, _)| v == variant).position(|(_, x)| x.id == q.id).unwrap_or(0) + 1;
            let place = if variant.is_empty() { String::new() } else { format!("{variant}, ") };
            return Err(AppError::new(format!("{place}вопрос {number}: текст длиннее 32 767 знаков, столько в ячейку Excel не помещается. Сократите его или передайте файл .test")));
        }
    }
    if table.iter().any(|list| list.len() > MAX_ANSWERS) {
        return Err(AppError::new(format!("В одном из вопросов больше {MAX_ANSWERS} ответов, столько в таблицу не помещается. Передайте файл .test")));
    }
    let width = table.iter().map(Vec::len).max().unwrap_or(0).max(4);
    // Сколько картинок у записи (у соответствия две — слева и справа).
    let img_cells = |e: &(String, Vec<String>)| e.1.iter().any(|s| !s.is_empty());

    // Как заполнять
    let ws = wb.add_worksheet();
    ws.set_name(SHEET_HELP)?;
    ws.set_column_width(0, 110)?;
    let help = [
        "Как заполнять таблицу",
        "",
        "Лист «Задания»: каждая строка — один вопрос. Тип выбирайте из списка: Один ответ, Несколько ответов, Верно / неверно, Краткий ответ, Соответствие, Порядок, Пропуски, Развёрнутый ответ.",
        "Один ответ / несколько ответов / верно-неверно: в «Ответ 1», «Ответ 2»… варианты; перед верным ставьте звёздочку, например «*Париж». Настоящую звёздочку в начале ответа пишите как «\\*».",
        "Краткий ответ: в «Ответ 1», «Ответ 2»… допустимые записи верного ответа. Числа сравниваются по величине: 0,5 и 1/2 — один ответ, но несокращённая дробь 2/4 не засчитывается, если её нет среди ответов. «Точная запись» = да — засчитывать только записанное (0,5 — не 1/2). «Числовой ответ» — да/нет, «Допуск» — число.",
        "Соответствие: «Франция = Париж»; лишний вариант справа — «= Лондон» (пробелы вокруг «=» обязательны). Если « = » есть в самом тексте, разделяйте тремя знаками: «x = 1 === да».",
        "Порядок: элементы в ПРАВИЛЬНОМ порядке, ученик получит их перемешанными.",
        "Пропуски: в «Текст» — задание, в «Ответ 1» — текст с пропусками: «Столица — [[Париж|Paris]], 2+2=[[*4|5|22]]» (звёздочка — верный вариант у выбора). Если «[[», «]]», «|» или звёздочка в начале — часть текста, поставьте перед ними «\\»: «[[\\|x\\|]]».",
        "Развёрнутый ответ: «Макс. длина» — сколько знаков можно писать (по умолчанию 2000). Оценивает учитель.",
        "Если Excel сам меняет запись (1/2 становится датой), выберите для ячейки формат «Текстовый» и впишите её заново. В столбцах ответов этот формат уже стоит.",
        "Формулы пишутся между долларами: $\\frac{1}{2}$.",
        "Варианты теста: в колонке «Вариант» название варианта; строки с одним названием — один вариант. Пусто — вариант один.",
        "Картинки лежат на листе «Картинки» (не трогайте). Чтобы привязать картинку, впишите её имя (img1…) в «Картинка» или «Картинка k». У соответствия: «img1|img2» — слева и справа; у пропусков так же — по порядку вариантов.",
    ];
    for (i, line) in help.iter().enumerate() {
        if i == 0 {
            ws.write_string_with_format(i as u32, 0, *line, &bold)?;
        } else {
            ws.write_string_with_format(i as u32, 0, *line, &wrap)?;
        }
    }

    // Тест
    let ws = wb.add_worksheet();
    ws.set_name(SHEET_TEST)?;
    ws.set_column_width(0, 34)?;
    ws.set_column_width(1, 70)?;
    let difficulty = match doc.difficulty.as_str() {
        "basic" => "базовый",
        "medium" => "средний",
        "hard" => "сложный",
        _ => "",
    };
    let meta = [
        ("Название", doc.title.clone()),
        ("Предмет", doc.subject.clone()),
        ("Автор", doc.author.clone()),
        ("Класс", doc.grade_level.clone()),
        ("Сложность", difficulty.to_string()),
        ("Создан (мс)", doc.created_at.to_string()),
        ("Изменён (мс)", doc.updated_at.to_string()),
        ("Параметры запуска (JSON)", doc.settings.to_string()),
        (NOTATION_KEY, NOTATION.to_string()),
    ];
    if let Some((what, _)) = meta.iter().find(|(_, v)| !fits(v)) {
        return Err(AppError::new(format!("«{what}» длиннее 32 767 знаков, столько в ячейку Excel не помещается")));
    }
    for (i, (k, v)) in meta.iter().enumerate() {
        ws.write_string_with_format(i as u32, 0, *k, &bold)?;
        ws.write_string_with_format(i as u32, 1, v, &plain)?;
    }

    // Задания
    let ws = wb.add_worksheet();
    ws.set_name(SHEET_Q)?;
    let fixed = ["Вариант", "№", "Тип", "Текст", "Баллы", "Картинка", "Числовой ответ", "Допуск", "Макс. длина", "Точная запись"];
    for (c, h) in fixed.iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *h, &head)?;
    }
    let first = fixed.len() as u16;
    // Текстовый формат — и у пустых ячеек: иначе вписанное учителем «1/2» Excel превратит в дату.
    ws.set_column_format(0, &text)?;
    ws.set_column_format(3, &text)?;
    for k in 0..width as u16 + 8 {
        ws.set_column_format(first + 2 * k, &text)?;
    }
    for k in 0..width {
        ws.write_string_with_format(0, first + 2 * k as u16, format!("Ответ {}", k + 1), &head)?;
        ws.write_string_with_format(0, first + 2 * k as u16 + 1, format!("Картинка {}", k + 1), &head)?;
    }
    for (r, ((variant, q), list)) in rows.iter().zip(&table).enumerate() {
        let row = r as u32 + 1;
        let number = rows[..=r].iter().filter(|(v, _)| v == variant).count();
        if !variant.is_empty() {
            ws.write_string_with_format(row, 0, variant, &text)?;
        }
        ws.write_number(row, 1, number as f64)?;
        ws.write_string(row, 2, kind_label(&q.kind))?;
        ws.write_string_with_format(row, 3, &q.text, &text)?;
        ws.write_number(row, 4, q.points)?;
        let qimg = names.name(q.image_id.as_deref().unwrap_or(""));
        if !qimg.is_empty() {
            ws.write_string(row, 5, &qimg)?;
        }
        if q.kind == "short" {
            let numeric = q.data.get("numeric").and_then(Value::as_bool).unwrap_or(false);
            ws.write_string(row, 6, if numeric { "да" } else { "нет" })?;
            if let Some(t) = q.data.get("tolerance").and_then(Value::as_f64) {
                ws.write_number(row, 7, t)?;
            }
            if q.data.get("exact").and_then(Value::as_bool) == Some(true) {
                ws.write_string(row, 9, "да")?;
            }
        }
        if q.kind == "essay" {
            let n = q.data.get("maxLength").and_then(Value::as_u64).unwrap_or(2000);
            ws.write_number(row, 8, n as f64)?;
        }
        for (k, e) in list.iter().enumerate() {
            let col = first + 2 * k as u16;
            ws.write_string_with_format(row, col, &e.0, &text)?;
            if img_cells(e) {
                let cell: Vec<String> = e.1.iter().map(|id| names.name(id)).collect();
                ws.write_string(row, col + 1, cell.join("|"))?; // у пары — «слева|справа», пустая сторона остаётся пустой
            }
        }
    }
    ws.set_freeze_panes(1, 0)?;
    for (c, w) in [(0u16, 14.0), (1, 5.0), (2, 18.0), (3, 50.0), (4, 7.0), (5, 10.0), (6, 12.0), (7, 8.0), (8, 11.0)] {
        ws.set_column_width(c, w)?;
    }
    for k in 0..width {
        ws.set_column_width(first + 2 * k as u16, 28)?;
        ws.set_column_width(first + 2 * k as u16 + 1, 9)?;
    }

    // Картинки: сами данные кусками base64 — файл переносит всё.
    let ws = wb.add_worksheet();
    ws.set_name(SHEET_IMG)?;
    for (c, h) in ["Имя", "Формат", "Часть", "Данные (base64)"].iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *h, &head)?;
    }
    ws.set_column_width(3, 40)?;
    let mut row = 1u32;
    for (n, id) in names.order.iter().enumerate() {
        let Some(asset) = doc.assets.get(id) else { continue };
        let bytes = asset.data.as_bytes();
        for (part, chunk) in bytes.chunks(CHUNK).enumerate() {
            ws.write_string(row, 0, format!("img{}", n + 1))?;
            ws.write_string(row, 1, &asset.mime)?;
            ws.write_number(row, 2, (part + 1) as f64)?;
            ws.write_string_with_format(row, 3, std::str::from_utf8(chunk).unwrap_or(""), &muted)?;
            row += 1;
        }
    }

    wb.save(path)?;
    Ok(())
}

// ── Импорт ────────────────────────────────────────────────────────────────

/// Замечания показываются в одном окне: длинные обрываются, лишние только считаются.
#[derive(Default)]
struct Warnings {
    list: Vec<String>,
    more: usize,
}

impl Warnings {
    fn push(&mut self, text: String) {
        if self.list.len() >= 200 {
            self.more += 1;
        } else if text.chars().count() > 400 {
            self.list.push(text.chars().take(400).chain(['…']).collect());
        } else {
            self.list.push(text);
        }
    }

    fn finish(mut self) -> Vec<String> {
        if self.more > 0 {
            self.list.push(format!("…и ещё замечаний: {}", self.more));
        }
        self.list
    }
}

/// Картинка по имени из ячейки; нет такой на листе «Картинки» — замечание.
fn image(ids: &HashMap<String, String>, warnings: &mut Warnings, cell: &str, at: &str) -> Option<String> {
    let name = cell.trim().to_lowercase();
    if name.is_empty() {
        return None;
    }
    let found = ids.get(&name).cloned();
    if found.is_none() {
        warnings.push(format!("{at}: картинки «{}» нет на листе «Картинки»", cell.trim()));
    }
    found
}

#[derive(Debug, Serialize)]
pub struct Imported {
    pub doc: TestDoc,
    /// Замечания по строкам: что не удалось прочитать или пришлось угадать.
    pub warnings: Vec<String>,
}

fn cell_text(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.trim_end().to_string(),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        Data::Float(f) => f.to_string(),
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => (if *b { "да" } else { "нет" }).to_string(),
        // Дата или ошибка вместо написанного учителем — см. `spoiled`.
        _ => String::new(),
    }
}

/// Excel подменил запись: «1/2» стало датой, «=2» — формулой с ошибкой. Что было написано, уже не узнать.
fn spoiled(d: &Data) -> Option<&'static str> {
    match d {
        Data::DateTime(_) | Data::DateTimeIso(_) | Data::DurationIso(_) => Some("Excel превратил запись в дату или время"),
        Data::Error(_) => Some("в ячейке ошибка формулы"),
        _ => None,
    }
}

const REWRITE: &str = "значение не принято. Выберите для ячейки формат «Текстовый» и впишите его заново";

fn parse_f64(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse().ok()
}

// ── Пределы ───────────────────────────────────────────────────────────────

/// Таблица приходит от чужих людей: маленький файл может развернуться в гигабайты и закрыть программу
/// посреди урока. Настоящий тест с картинками — десятки мегабайт.
const MAX_UNPACKED: u64 = 200 << 20;
/// Текстов — столько же, сколько принимает файл `.test`.
const MAX_TEXT: u64 = 20 << 20;
const MAX_CELLS: usize = 1_000_000;
const MAX_COLUMNS: u32 = 1_000;
/// У каждого ответа два столбца, перед ними — десять столбцов вопроса.
const MAX_ANSWERS: usize = 495;
/// Всех ответов вместе с вариантами пропусков — как в файле `.test`.
const MAX_ALL_ANSWERS: usize = 40_000;
/// Столько же, сколько принимает файл `.test`.
const MAX_QUESTIONS: usize = 2_000;

fn too_big() -> AppError {
    AppError::new("Таблица слишком большая для теста")
}

fn unreadable(e: impl std::fmt::Display) -> AppError {
    eprintln!("файл Excel не читается: {e}");
    AppError::new("Не удалось открыть файл Excel: он повреждён или это не таблица .xlsx")
}

/// Распаковывает файл вхолостую: записанным в нём размерам верить нельзя.
fn check_unpacked(path: &Path) -> AppResult<()> {
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > MAX_UNPACKED {
        return Err(too_big());
    }
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(unreadable)?;
    let mut left = MAX_UNPACKED;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(unreadable)?;
        let strings = entry.name().map_err(unreadable)?.to_lowercase().ends_with("sharedstrings.xml");
        let mut entry = std::io::Read::take(entry, left + 1);
        let size = if strings {
            let mut text = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut text).map_err(unreadable)?;
            if !honest_count(&text) {
                return Err(too_big());
            }
            text.len() as u64
        } else {
            std::io::copy(&mut entry, &mut std::io::sink()).map_err(unreadable)?
        };
        left = left.checked_sub(size).ok_or_else(too_big)?;
    }
    Ok(())
}

/// Библиотека чтения заранее занимает место под столько строк, сколько обещает `uniqueCount`:
/// выдуманное число закрыло бы программу.
fn honest_count(xml: &[u8]) -> bool {
    const NAME: &[u8] = b"uniqueCount";
    let mut rest = xml;
    while let Some(at) = rest.windows(NAME.len()).position(|w| w == NAME) {
        rest = &rest[at + NAME.len()..];
        let Some(value) = rest.trim_ascii_start().strip_prefix(b"=") else { continue };
        let digits = value.trim_ascii_start().iter().skip(1).take_while(|c| !matches!(c, b'"' | b'\'')).take(8);
        let digits: Vec<u8> = digits.copied().collect();
        if digits.len() > 7 || !digits.iter().all(u8::is_ascii_digit) {
            return false;
        }
    }
    true
}

/// Лист: номер строки в таблице → ячейки от первого занятого столбца. None — листа нет.
type Sheet = BTreeMap<u32, Vec<Data>>;

/// Только занятые ячейки: чтение листа целиком заняло бы место под весь прямоугольник до самой дальней.
fn read_sheet(wb: &mut Xlsx<std::io::BufReader<std::fs::File>>, name: &str, max_text: u64) -> AppResult<Option<Sheet>> {
    let mut reader = match wb.worksheet_cells_reader(name) {
        Ok(reader) => reader,
        Err(XlsxError::WorksheetNotFound(_) | XlsxError::NotAWorksheet(_)) => return Ok(None),
        Err(e) => return Err(unreadable(e)),
    };
    let mut cells: Vec<(u32, u32, Data)> = Vec::new();
    let mut text = 0u64;
    while let Some(cell) = reader.next_cell().map_err(unreadable)? {
        let (row, col) = cell.get_position();
        text += match cell.get_value() {
            DataRef::Empty => continue,
            DataRef::String(s) => s.len() as u64,
            DataRef::SharedString(s) => s.len() as u64,
            _ => 0,
        };
        if col >= MAX_COLUMNS {
            continue; // так далеко своих столбцов нет
        }
        // Одну длинную строку могут повторять тысячи ячеек.
        if text > max_text || cells.len() >= MAX_CELLS {
            return Err(too_big());
        }
        cells.push((row, col, cell.get_value().clone().into()));
    }
    let first = cells.iter().map(|c| c.1).min().unwrap_or(0);
    let mut sheet = Sheet::new();
    let mut size = 0;
    for (row, col, value) in cells {
        let (line, at) = (sheet.entry(row).or_default(), (col - first) as usize);
        if line.len() <= at {
            size += at + 1 - line.len();
            if size > MAX_CELLS {
                return Err(too_big());
            }
            line.resize(at + 1, Data::Empty);
        }
        line[at] = value;
    }
    Ok(Some(sheet))
}

pub fn import(path: &Path, now: u64) -> AppResult<Imported> {
    check_unpacked(path)?;
    let mut wb: Xlsx<_> = open_workbook(path).map_err(|e: XlsxError| unreadable(e))?;
    let mut warnings = Warnings::default();

    let test_sheet = read_sheet(&mut wb, SHEET_TEST, MAX_TEXT)?.ok_or_else(|| AppError::new("В файле нет листа «Тест» — это не таблица Тестора"))?;
    let q_sheet = read_sheet(&mut wb, SHEET_Q, MAX_TEXT)?.ok_or_else(|| AppError::new("В файле нет листа «Задания» — это не таблица Тестора"))?;
    let img_sheet = read_sheet(&mut wb, SHEET_IMG, MAX_UNPACKED)?;
    drop(wb);

    // Паспорт теста.
    let mut meta: HashMap<String, String> = HashMap::new();
    for row in test_sheet.values() {
        if row.len() >= 2 {
            let key = cell_text(&row[0]);
            if let Some(why) = spoiled(&row[1]) {
                warnings.push(format!("Лист «Тест», «{key}»: {why} — {REWRITE}"));
            }
            meta.insert(norm(&key), cell_text(&row[1]));
        }
    }
    let get = |k: &str| meta.get(&norm(k)).cloned().unwrap_or_default();
    let difficulty = match norm(&get("Сложность")).as_str() {
        "базовый" | "basic" => "basic",
        "средний" | "medium" => "medium",
        "сложный" | "hard" => "hard",
        _ => "",
    };
    let escapes = get(NOTATION_KEY).trim().parse::<u32>().is_ok_and(|n| n >= 2);
    // При разборе JSON занимает в сотню раз больше памяти; экспорт длиннее одной ячейки не пишет.
    let settings = Some(get("Параметры запуска (JSON)")).filter(|s| fits(s));
    if settings.is_none() {
        warnings.push("Лист «Тест»: параметры запуска слишком длинные — взяты обычные".into());
    }
    let settings: Value = settings.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}));
    let created = get("Создан (мс)").parse::<u64>().unwrap_or(0);

    // Картинки: имя → (формат, base64).
    let mut parts: BTreeMap<String, (String, BTreeMap<u32, String>)> = BTreeMap::new();
    if let Some(sheet) = &img_sheet {
        for row in sheet.values().skip(1) {
            if row.len() < 4 {
                continue;
            }
            let (name, mime, part, data) = (cell_text(&row[0]), cell_text(&row[1]), cell_text(&row[2]), cell_text(&row[3]));
            if name.is_empty() || data.is_empty() {
                continue;
            }
            let e = parts.entry(name.to_lowercase()).or_insert_with(|| (mime.clone(), BTreeMap::new()));
            e.1.insert(part.parse().unwrap_or(1), data);
        }
    }
    let mut assets: BTreeMap<String, Asset> = BTreeMap::new();
    let mut image_ids: HashMap<String, String> = HashMap::new();
    for (name, (mime, chunks)) in parts {
        let data: String = chunks.into_values().collect();
        let Ok(bytes) = B64.decode(&data) else {
            warnings.push(format!("Картинка {name}: повреждены данные — пропущена"));
            continue;
        };
        let Ok(asset) = crate::foreign::image(&mime, &bytes) else {
            warnings.push(format!("Картинка {name}: это не картинка или она слишком большая — пропущена"));
            continue;
        };
        let id = new_id();
        assets.insert(id.clone(), asset);
        image_ids.insert(name, id);
    }
    // Заголовки «Заданий».
    let mut rows_iter = q_sheet.iter();
    let header: Vec<String> = rows_iter.next().map(|(_, r)| r.iter().map(|c| norm(&cell_text(c))).collect()).unwrap_or_default();
    let col = |name: &str| header.iter().position(|h| *h == norm(name));
    let (c_var, c_type, c_text, c_points, c_img, c_num, c_tol, c_max, c_exact) = (
        col("Вариант"),
        col("Тип"),
        col("Текст"),
        col("Баллы"),
        col("Картинка"),
        col("Числовой ответ"),
        col("Допуск"),
        col("Макс. длина"),
        col("Точная запись"),
    );
    let known = [c_var, c_type, c_text, c_points, c_img, c_num, c_tol, c_max, c_exact];
    let (Some(c_type), Some(c_text)) = (c_type, c_text) else {
        return Err(AppError::new("На листе «Задания» нет столбцов «Тип» и «Текст»"));
    };
    // Пары столбцов «Ответ k» / «Картинка k».
    let mut answer_cols: Vec<(u32, usize, Option<usize>)> = Vec::new();
    for (i, h) in header.iter().enumerate() {
        if let Some(n) = h.strip_prefix("ответ ").and_then(|n| n.trim().parse::<u32>().ok()) {
            let img_col = header.iter().position(|x| *x == format!("картинка {n}"));
            answer_cols.push((n, i, img_col));
        }
    }
    answer_cols.sort();

    // Чужие столбцы таблицы («Дата урока») не читаются — и замечаний не дают.
    let ours: Vec<bool> = (0..header.len()).map(|c| known.contains(&Some(c)) || answer_cols.iter().any(|(_, a, i)| *a == c || *i == Some(c))).collect();

    let mut questions: Vec<Question> = Vec::new();
    let mut variants: Vec<Variant> = Vec::new();
    let mut answers_left = MAX_ALL_ANSWERS;
    for (index, row) in rows_iter {
        let at = format!("Строка {}", index + 1);
        let cell = |c: Option<usize>| c.and_then(|c| row.get(c)).map(cell_text).unwrap_or_default();
        let is_spoiled = |c: usize| row.get(c).is_some_and(|d| spoiled(d).is_some());
        for (c, d) in row.iter().enumerate() {
            if let (Some(true), Some(why), Some(title)) = (ours.get(c), spoiled(d), header.get(c)) {
                warnings.push(format!("{at}, «{title}»: {why} — {REWRITE}"));
            }
        }
        let (type_cell, text) = (cell(Some(c_type)), cell(Some(c_text)));
        let answers: Vec<(usize, String, String)> = answer_cols
            .iter()
            .map(|(n, a, i)| (*n as usize, cell(Some(*a)), cell(*i), is_spoiled(*a)))
            // Испорченный вариант остаётся пустым местом: редактор не даст запустить тест, пока его не впишут.
            // У краткого ответа пустые записи не считаются — там только замечание.
            .filter(|(_, a, i, lost)| *lost || !a.trim().is_empty() || !i.trim().is_empty())
            .map(|(n, a, i, _)| (n, a, i))
            .collect();
        if type_cell.trim().is_empty() && text.trim().is_empty() && answers.is_empty() {
            continue; // пустая строка
        }
        if questions.len() >= MAX_QUESTIONS {
            return Err(AppError::new(format!("В таблице больше {MAX_QUESTIONS} вопросов")));
        }
        // У пропусков варианты и сами пропуски стоят в одной ячейке — их считают разделители.
        let marks = |s: &str| s.matches('|').count() + s.matches("[[").count();
        let count: usize = answers.iter().map(|(_, a, i)| 1 + marks(a) + marks(i)).sum();
        answers_left = answers_left.checked_sub(count).ok_or_else(|| AppError::new(format!("В таблице больше {MAX_ALL_ANSWERS} ответов")))?;
        let Some(kind) = kind_from_label(&type_cell) else {
            warnings.push(format!("{at}: неизвестный тип «{}» — строка пропущена", type_cell.trim()));
            continue;
        };
        let points = match parse_f64(&cell(c_points)) {
            Some(p) if p > 0.0 => p,
            _ => {
                if !cell(c_points).trim().is_empty() {
                    warnings.push(format!("{at}: баллы «{}» не число — поставлен 1", cell(c_points).trim()));
                }
                1.0
            }
        };
        let mut q = Question {
            id: new_id(),
            kind: kind.to_string(),
            text,
            image_id: image(&image_ids, &mut warnings, &cell(c_img), &at),
            points,
            data: json!({}),
            options: Vec::new(),
        };

        match kind {
            "single" | "multiple" | "truefalse" => {
                for (n, a, i) in &answers {
                    let (text, correct) = unesc(a);
                    q.options.push(AnswerOption { id: new_id(), text, image_id: image(&image_ids, &mut warnings, i, &format!("{at}, картинка {n}")), correct });
                }
                if kind == "truefalse" {
                    // «Верно / неверно» — всегда два фиксированных варианта; верный — по отметке.
                    let right_first = q.options.first().is_some_and(|o| o.correct);
                    let right_second = q.options.get(1).is_some_and(|o| o.correct);
                    let mk = |text: &str, correct: bool| AnswerOption { id: new_id(), text: text.into(), image_id: None, correct };
                    q.options = vec![mk("Верно", right_first), mk("Неверно", right_second)];
                }
            }
            "short" => {
                let list: Vec<String> = answers.iter().map(|(_, a, _)| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
                let yes = |c| matches!(norm(&cell(c)).as_str(), "да" | "yes" | "true" | "1");
                let numeric = yes(c_num);
                let tolerance = parse_f64(&cell(c_tol));
                q.data = json!({ "answers": list, "numeric": numeric, "tolerance": tolerance });
                if yes(c_exact) {
                    q.data["exact"] = json!(true);
                    if answer_cols.iter().any(|(_, a, _)| matches!(row.get(*a), Some(Data::Float(_)))) {
                        warnings.push(format!("{at}: ответ записан числом, а Excel не хранит его запись (1,10 станет 1,1). Для точной записи выберите для ячейки формат «Текстовый» и впишите ответ заново"));
                    }
                }
            }
            "matching" => {
                let (mut pairs, mut extras) = (Vec::new(), Vec::new());
                for (n, a, i) in &answers {
                    let imgs: Vec<&str> = i.split('|').collect();
                    let spot = format!("{at}, ответ {n}");
                    if let Some(rest) = a.strip_prefix('=') {
                        extras.push(json!({ "id": new_id(), "text": rest.trim(), "imageId": image(&image_ids, &mut warnings, imgs.first().copied().unwrap_or(""), &spot) }));
                    } else {
                        let (left, right) = if escapes { split_pair(a) } else { split_old_pair(a) }.unwrap_or_else(|| {
                            if !a.is_empty() {
                                warnings.push(format!("{spot}: нет « = » — вся запись принята за левую часть"));
                            }
                            (a.clone(), String::new())
                        });
                        pairs.push(json!({
                            "id": new_id(),
                            "left": left.trim(), "leftImageId": image(&image_ids, &mut warnings, imgs.first().copied().unwrap_or(""), &spot),
                            "right": right.trim(), "rightImageId": image(&image_ids, &mut warnings, imgs.get(1).copied().unwrap_or(""), &spot),
                        }));
                    }
                }
                q.data = json!({ "pairs": pairs, "extras": extras });
            }
            "ordering" => {
                let items: Vec<Value> = answers
                    .iter()
                    .map(|(n, a, i)| json!({ "id": new_id(), "text": a.trim(), "imageId": image(&image_ids, &mut warnings, i, &format!("{at}, ответ {n}")) }))
                    .collect();
                q.data = json!({ "items": items });
            }
            "cloze" => {
                let (_, source, pictures) = answers.first().cloned().unwrap_or_default();
                let pictures: Vec<Option<String>> = pictures.split('|').map(|i| image(&image_ids, &mut warnings, i, &at)).collect();
                let (passage, gaps) = text_to_passage(&source, &pictures, escapes);
                if gaps.is_empty() {
                    warnings.push(format!("{at}: в тексте с пропусками нет ни одного «[[…]]»"));
                }
                q.data = json!({ "passage": passage, "gaps": gaps });
            }
            _ => {
                let n = parse_f64(&cell(c_max)).map_or(2000, |n| n.clamp(1.0, 5000.0) as u64);
                q.data = json!({ "maxLength": n });
            }
        }

        let variant = cell(c_var);
        if !variant.trim().is_empty() {
            let name = variant.trim().to_string();
            match variants.iter_mut().find(|v| v.name == name) {
                Some(v) => v.question_ids.push(q.id.clone()),
                None => variants.push(Variant { id: format!("v{}", &new_id().replace('-', "")[..8]), name, question_ids: vec![q.id.clone()] }),
            }
        }
        questions.push(q);
    }
    if questions.is_empty() {
        return Err(AppError::new("На листе «Задания» нет ни одного вопроса"));
    }
    // Часть вопросов с названием варианта, часть без — «без варианта» уходит в первый.
    let mut doc = TestDoc {
        title: get("Название"),
        subject: get("Предмет"),
        author: get("Автор"),
        grade_level: get("Класс"),
        difficulty: difficulty.to_string(),
        created_at: if created > 0 { created } else { now },
        updated_at: now,
        settings,
        questions,
        variants,
        assets,
    };
    doc.normalize_variants();
    // Нужны только те картинки, на которые есть ссылки (лишние отбросит и сохранение).
    Ok(Imported { doc, warnings: warnings.finish() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Вопрос заданного типа.
    fn q(kind: &str, text: &str, points: f64, data: Value, options: Vec<(&str, bool)>) -> Question {
        Question {
            id: new_id(),
            kind: kind.into(),
            text: text.into(),
            image_id: None,
            points,
            data,
            options: options
                .into_iter()
                .map(|(t, c)| AnswerOption { id: new_id(), text: t.into(), image_id: None, correct: c })
                .collect(),
        }
    }

    fn sample() -> TestDoc {
        let mut with_img = q("single", "Кто на фото?", 1.0, json!({}), vec![("*Кюри", true), ("Ньютон", false)]);
        with_img.options[0].text = "Кюри".into();
        with_img.image_id = Some("pic".into());
        with_img.options[1].image_id = Some("pic2".into());
        let mut matching = q(
            "matching",
            "Сопоставьте столицы",
            2.0,
            json!({
                "pairs": [
                    { "id": "p1", "left": "Франция", "leftImageId": Value::Null, "right": "Париж", "rightImageId": "pic2" },
                    { "id": "p2", "left": "$x = 1$ равно", "leftImageId": "pic", "right": "Рим", "rightImageId": Value::Null }
                ],
                "extras": [{ "id": "x", "text": "Лондон", "imageId": Value::Null }]
            }),
            vec![],
        );
        matching.image_id = None;
        let mut a = BTreeMap::new();
        a.insert("pic".to_string(), Asset { mime: "image/png".into(), data: B64.encode(vec![7u8; 70_000]) });
        a.insert("pic2".to_string(), Asset { mime: "image/jpeg".into(), data: B64.encode([1u8, 2, 3]) });
        let g1 = "gaaaaaaaa";
        let g2 = "gbbbbbbbb";
        let cloze = q(
            "cloze",
            "Вставьте слова",
            3.0,
            json!({
                "passage": format!("Столица — {{{{{g1}}}}}, а 2+2 = {{{{{g2}}}}}."),
                "gaps": [
                    { "id": g1, "kind": "input", "answers": ["Париж", "Paris"], "options": [], "correct": Value::Null },
                    { "id": g2, "kind": "select", "answers": [], "correct": "o1",
                      "options": [{ "id": "o1", "text": "4", "imageId": Value::Null }, { "id": "o2", "text": "5", "imageId": Value::Null }] }
                ]
            }),
            vec![],
        );
        let questions = vec![
            with_img,
            q("multiple", "Простые числа", 2.0, json!({}), vec![("2", true), ("4", false), ("*звёздочка", false), ("7", true)]),
            q("truefalse", "1/2 > 1/3", 1.0, json!({}), vec![("Верно", true), ("Неверно", false)]),
            q("short", "1/4+1/4", 1.0, json!({ "answers": ["0,5", "1/2"], "numeric": true, "tolerance": 0.01 }), vec![]),
            matching,
            q("ordering", "По возрастанию", 1.0, json!({ "items": [
                { "id": "a", "text": "1/4", "imageId": Value::Null }, { "id": "b", "text": "1/3", "imageId": Value::Null }
            ] }), vec![]),
            cloze,
            q("essay", "Опишите день", 3.0, json!({ "maxLength": 500 }), vec![]),
        ];
        let ids: Vec<String> = questions.iter().map(|x| x.id.clone()).collect();
        TestDoc {
            title: "Смесь".into(),
            subject: "Физика".into(),
            author: "Автор".into(),
            grade_level: "9".into(),
            difficulty: "medium".into(),
            created_at: 5,
            updated_at: 6,
            settings: json!({ "timerMinutes": 15 }),
            variants: vec![
                Variant { id: "v1".into(), name: "Вариант 1".into(), question_ids: ids[..4].to_vec() },
                Variant { id: "v2".into(), name: "Вариант 2".into(), question_ids: ids[4..].to_vec() },
            ],
            questions,
            assets: a,
        }
    }

    /// Без id: структура вопроса для сравнения до и после (картинки — по размеру данных).
    fn shape(d: &TestDoc) -> Vec<Value> {
        fn walk(v: &mut Value, d: &TestDoc) {
            match v {
                Value::Object(m) => {
                    m.remove("id");
                    for (k, x) in m.iter_mut() {
                        if k.to_lowercase().ends_with("imageid") {
                            if let Some(id) = x.as_str() {
                                *x = json!(d.assets.get(id).map(|a| a.data.len()));
                            }
                        } else if k == "correct" && x.is_string() {
                            *x = Value::Null; // id верного варианта у пропуска заменяется на новый
                        } else if k == "passage" {
                            // Метки пропусков {{id}} → {{}}: id у каждого импорта свои.
                            let mut out = String::new();
                            let mut rest = x.as_str().unwrap_or("");
                            while let Some(i) = rest.find("{{") {
                                out.push_str(&rest[..i]);
                                let end = rest[i..].find("}}").map_or(rest.len(), |e| i + e + 2);
                                out.push_str("{{}}");
                                rest = &rest[end..];
                            }
                            out.push_str(rest);
                            *x = json!(out);
                        } else {
                            walk(x, d);
                        }
                    }
                }
                Value::Array(a) => a.iter_mut().for_each(|x| walk(x, d)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for v in &d.variants {
            for qn in d.variant_questions(Some(&v.id)) {
                let mut j = json!({
                    "variant": v.name, "kind": qn.kind, "text": qn.text, "points": qn.points, "data": qn.data,
                    "options": qn.options.iter().map(|o| json!([o.text, o.correct])).collect::<Vec<_>>(),
                    "image": qn.image_id.as_ref().map(|i| d.assets.get(i).map(|a| (a.mime.clone(), a.data.len()))),
                    "optImages": qn.options.iter().map(|o| o.image_id.as_ref().map(|i| d.assets.get(i).map(|a| a.data.len()))).collect::<Vec<_>>(),
                });
                walk(&mut j, d);
                out.push(j);
            }
        }
        out
    }

    #[test]
    fn roundtrip_keeps_everything() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.xlsx");
        let doc = sample();
        export(&doc, &path).unwrap();
        let got = import(&path, 99).unwrap();
        assert!(got.warnings.is_empty(), "{:?}", got.warnings);
        let d = got.doc;
        assert_eq!((d.title.as_str(), d.subject.as_str(), d.author.as_str(), d.grade_level.as_str(), d.difficulty.as_str()), ("Смесь", "Физика", "Автор", "9", "medium"));
        assert_eq!((d.created_at, d.updated_at), (5, 99));
        assert_eq!(d.settings, json!({ "timerMinutes": 15 }));
        assert_eq!(d.variants.len(), 2);
        assert_eq!(d.variants[0].name, "Вариант 1");
        assert_eq!(d.questions.len(), 8);
        assert_eq!(shape(&d), shape(&doc));
        // Большая картинка (несколько кусков) вернулась целой.
        let big = d.assets.values().find(|a| a.mime == "image/png").unwrap();
        assert_eq!(big.data, B64.encode(vec![7u8; 70_000]));
    }

    #[test]
    fn hand_edited_table_is_read_with_warnings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.xlsx");
        // Таблица «от руки»: проще некуда, плюс опечатки.
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name(SHEET_TEST).unwrap();
        ws.write_string(0, 0, "Название").unwrap();
        ws.write_string(0, 1, "Ручной").unwrap();
        let ws = wb.add_worksheet();
        ws.set_name(SHEET_Q).unwrap();
        for (c, h) in ["Тип", "Текст", "Баллы", "Ответ 1", "Ответ 2", "Ответ 3"].iter().enumerate() {
            ws.write_string(0, c as u16, *h).unwrap();
        }
        let rows: [[&str; 6]; 4] = [
            ["Один ответ", "Столица?", "2", "Лондон", "*Париж", "Рим"],
            ["один ответ", "Без баллов", "abc", "*да", "нет", ""],
            ["Танцы", "Неизвестный тип", "1", "", "", ""],
            ["Соответствие", "Пары", "1", "А без равно", "", ""],
        ];
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                if !v.is_empty() {
                    ws.write_string(r as u32 + 1, c as u16, *v).unwrap();
                }
            }
        }
        wb.save(&path).unwrap();
        let got = import(&path, 1).unwrap();
        assert_eq!(got.doc.title, "Ручной");
        assert_eq!(got.doc.questions.len(), 3, "строка с неизвестным типом пропущена");
        assert_eq!(got.doc.questions[0].points, 2.0);
        assert_eq!(got.doc.questions[0].options.iter().position(|o| o.correct), Some(1));
        assert_eq!(got.doc.questions[1].points, 1.0);
        assert!(got.doc.variants.is_empty());
        let text = got.warnings.join(" | ");
        assert!(text.contains("неизвестный тип") && text.contains("не число") && text.contains("нет « = »"), "{text}");
    }

    #[test]
    fn foreign_file_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.xlsx");
        let mut wb = Workbook::new();
        wb.add_worksheet().write_string(0, 0, "привет").unwrap();
        wb.save(&path).unwrap();
        assert!(import(&path, 1).unwrap_err().to_string().contains("не таблица Тестора"));
    }

    #[test]
    fn pair_split_ignores_equals_inside_formulas() {
        assert_eq!(split_pair("Франция = Париж"), Some(("Франция".into(), "Париж".into())));
        assert_eq!(split_pair("$x = 1$ равно = ответ"), Some(("$x = 1$ равно".into(), "ответ".into())));
        assert_eq!(split_pair("без равно"), None);
    }

    #[test]
    fn exact_notation_survives_excel() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.xlsx");
        let mut doc = sample();
        let i = doc.questions.iter().position(|q| q.kind == "short").unwrap();
        doc.questions[i].data = json!({ "answers": ["1/2"], "numeric": false, "tolerance": null, "exact": true });
        export(&doc, &path).unwrap();
        assert_eq!(import(&path, 1).unwrap().doc.questions[i].data, doc.questions[i].data);
    }

    #[test]
    fn dates_and_errors_are_not_taken_for_answers() {
        use rust_xlsxwriter::{ExcelDateTime, Formula};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("d.xlsx");
        let mut wb = Workbook::new();
        let date = Format::new().set_num_format("dd.mm");
        let feb = ExcelDateTime::from_ymd(2026, 2, 1).unwrap();
        let ws = wb.add_worksheet();
        ws.set_name(SHEET_TEST).unwrap();
        ws.write_string(0, 0, "Класс").unwrap();
        ws.write_datetime_with_format(0, 1, &feb, &date).unwrap();
        let ws = wb.add_worksheet();
        ws.set_name(SHEET_Q).unwrap();
        for (c, h) in ["Тип", "Текст", "Баллы", "Ответ 1", "Ответ 2"].iter().enumerate() {
            ws.write_string(0, c as u16, *h).unwrap();
        }
        ws.write_string(1, 0, "Краткий ответ").unwrap();
        ws.write_string(1, 1, "Половина?").unwrap();
        ws.write_datetime_with_format(1, 3, &feb, &date).unwrap();
        ws.write_string(1, 4, "0,5").unwrap();
        ws.write_string(0, 5, "Дата урока").unwrap();
        ws.write_datetime_with_format(1, 5, &feb, &date).unwrap();
        ws.write_string(2, 0, "Один ответ").unwrap();
        ws.write_string(2, 1, "Сколько?").unwrap();
        ws.write_datetime_with_format(2, 2, &feb, &date).unwrap();
        ws.write_string(2, 3, "*1").unwrap();
        ws.write_formula(2, 4, Formula::new("=1/0").set_result("#DIV/0!")).unwrap();
        wb.save(&path).unwrap();

        let got = import(&path, 1).unwrap();
        let q = &got.doc.questions;
        assert_eq!(q[0].data["answers"], json!(["0,5"]));
        assert_eq!(q[1].points, 1.0);
        assert_eq!(q[1].options.iter().map(|o| o.text.as_str()).collect::<Vec<_>>(), ["1", ""], "место ответа не пропало");
        assert_eq!(got.doc.grade_level, "");
        for at in ["«Класс»", "Строка 2, «ответ 1»", "Строка 3, «баллы»", "Строка 3, «ответ 2»"] {
            assert!(got.warnings.iter().any(|w| w.contains(at)), "{at}: {:?}", got.warnings);
        }
        assert_eq!(got.warnings.len(), 4, "{:?}", got.warnings);
    }

    #[test]
    fn fraction_survives_excel() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.xlsx");
        let mut doc = sample();
        doc.questions = vec![q("short", "Половина", 1.0, json!({ "answers": ["1/2", "1.5", "12:30"], "numeric": false, "tolerance": Value::Null }), vec![])];
        doc.variants.clear();
        export(&doc, &path).unwrap();
        let got = import(&path, 1).unwrap();
        assert!(got.warnings.is_empty(), "{:?}", got.warnings);
        assert_eq!(got.doc.questions[0].data["answers"], json!(["1/2", "1.5", "12:30"]));
        // Ячейки текстовые: иначе Excel превратит в дату то, что учитель впишет сам.
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut styles = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("xl/styles.xml").unwrap(), &mut styles).unwrap();
        assert!(styles.contains("formatCode=\"@\"") || styles.contains("numFmtId=\"49\""), "нет текстового формата: {styles}");
    }

    fn round(doc: &TestDoc) -> Imported {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.xlsx");
        export(doc, &path).unwrap();
        let got = import(&path, 1).unwrap();
        assert!(got.warnings.is_empty(), "{:?}", got.warnings);
        got
    }

    /// Знаки записи внутри самих ответов: тест возвращается тем же.
    #[test]
    fn marks_inside_texts_survive() {
        let texts = [
            "x = 1", "= 5", "=5", "a === b", "x =", "цена 5$", "$a = b$", "5$ = 10$", "==", "= = =", "a|b", "$|x| \\| y$", "[1; 2]", "]]", "[[", "]", "[",
            "*", "**", "\\*", "\\", "a\\", "\\\\|", "\\]", "\\[", "\\=", "да", "a = b = c === d ==== e", "*верно", "{x}", "строка\nещё = одна",
        ];
        for a in texts {
            for b in texts {
                let mut doc = sample();
                doc.assets.insert("pic3".into(), Asset { mime: "image/png".into(), data: B64.encode([5u8; 33]) });
                doc.variants.truncate(1);
                let gap = |id: &str| format!("{{{{{id}}}}}");
                // После «\» перед пропуском экспорт ставит пробел.
                let before = |t: &str| if t.ends_with('\\') { format!("{t} ") } else { t.to_string() };
                doc.questions = vec![
                    q("matching", a, 1.0, json!({
                        "pairs": [{ "id": "1", "left": a, "leftImageId": null, "right": b, "rightImageId": null }, { "id": "2", "left": a, "leftImageId": "pic3", "right": "", "rightImageId": null },
                                  { "id": "3", "left": "", "leftImageId": "pic3", "right": b, "rightImageId": null }],
                        "extras": [{ "id": "4", "text": a, "imageId": null }] }), vec![]),
                    q("cloze", b, 1.0, json!({
                        "passage": format!("{}{}{}{}{}{a}", before(a), gap("g1"), before(b), gap("g2"), gap("g3")),
                        "gaps": [{ "id": "g1", "kind": "input", "answers": [a, b], "options": [], "correct": null },
                                 { "id": "g2", "kind": "select", "answers": [], "correct": "o2", "options": [
                                    { "id": "o1", "text": a, "imageId": null }, { "id": "o2", "text": b, "imageId": null }, { "id": "o3", "text": "", "imageId": "pic3" }] },
                                 { "id": "g3", "kind": "input", "answers": [b], "options": [], "correct": null }] }), vec![]),
                    q("multiple", a, 1.0, json!({}), vec![(a, true), (b, false), (a, false), (b, true)]),
                    q("short", a, 1.0, json!({ "answers": [a, b], "numeric": false, "tolerance": null }), vec![]),
                    q("ordering", a, 1.0, json!({ "items": [{ "id": "1", "text": a, "imageId": null }, { "id": "2", "text": b, "imageId": "pic3" }] }), vec![]),
                ];
                let ids: Vec<String> = doc.questions.iter().map(|q| q.id.clone()).collect();
                doc.variants = vec![
                    Variant { id: "v1".into(), name: "В".into(), question_ids: ids[..2].to_vec() },
                    Variant { id: "v2".into(), name: "Г".into(), question_ids: ids[2..].to_vec() },
                ];
                let got = round(&doc).doc;
                for (mine, theirs) in shape(&doc).iter().zip(shape(&got)) {
                    assert_eq!(*mine, theirs, "«{a}» и «{b}»");
                }
            }
        }
    }

    #[test]
    fn hand_written_pairs_are_read_as_before() {
        let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(split_pair("x = 1 = y"), pair("x", "1 = y"));
        assert_eq!(split_pair("x = 1 === y"), pair("x = 1", "y"));
        assert_eq!(split_pair("a == b = верно"), pair("a == b", "верно"));
        assert_eq!(split_pair("Франция ="), pair("Франция", ""));
        assert_eq!(join_pair("Франция", "Париж"), "Франция = Париж");
        assert_eq!(join_pair("x = 1", "y"), "x = 1 === y");
    }

    #[test]
    fn braces_that_are_not_gaps_stay_text() {
        for passage in ["$x^{{2}}$ = {{g1}}", "$\\frac{{a+b}}{c}$ {{g1}}", "{{ скобки }} {{нет}} {{g1}}", "{{{g1}}}", "$\\\\[2pt] \\[x\\]$ {{g1}}"] {
            let mut doc = sample();
            doc.variants.clear();
            doc.questions = vec![q("cloze", "?", 1.0, json!({ "passage": passage, "gaps": [{ "id": "g1", "kind": "input", "answers": ["$\\[a\\]$", "$\\|x\\|$"], "options": [], "correct": null }] }), vec![])];
            assert_eq!(shape(&round(&doc).doc), shape(&doc), "{passage}");
        }
    }

    /// Случайные сочетания знаков записи: текст → ячейка → тот же текст.
    #[test]
    fn random_marks_survive() {
        let mut seed = 11u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut word = |max: usize| -> String {
            let n = next(max);
            (0..n).map(|_| ['[', '[', ']', ']', '|', '*', '\\', '\\', '$', 'я', ' '][next(11)]).collect::<String>().trim().to_string()
        };
        for _ in 0..60_000 {
            // «\\» вплотную к пропуску отделяется пробелом — его здесь нет заранее.
            let (before, after) = (word(8).trim_end_matches(['\\', ' ']).to_string(), word(8));
            let answers: Vec<String> = (0..2).map(|_| word(8)).filter(|a| !a.is_empty()).collect();
            let data = json!({ "passage": format!("{before}{{{{g}}}}{after}"), "gaps": [{ "id": "g", "kind": "input", "answers": answers }] });
            let (cell, _) = passage_to_text(&data);
            let (passage, gaps) = text_to_passage(&cell, &[], true);
            assert_eq!(gaps.len(), 1, "{data} → {cell}");
            assert_eq!(passage.replace(gaps[0]["id"].as_str().unwrap(), "g"), str_of(&data, "passage"), "{cell}");
            assert_eq!(gaps[0]["answers"], data["gaps"][0]["answers"], "{cell}");
        }
    }

    /// В таблицах прежних версий и заполненных по старой подсказке «\\» — обычный знак, а «===» не делит.
    #[test]
    fn old_tables_are_read_the_old_way() {
        let read = |cell: &str| text_to_passage(cell, &[], false);
        let (passage, gaps) = read("$a\\\\[2pt]b$ \\[x [[C:\\]]");
        assert!(passage.starts_with("$a\\\\[2pt]b$ \\[x {{"), "{passage}");
        assert_eq!(gaps[0]["answers"], json!(["C:\\"]));
        assert_eq!(split_old_pair("a === b = строгое"), Some(("a === b".into(), "строгое".into())));
    }

    #[test]
    fn harmful_cells_are_quick_and_counted() {
        let started = std::time::Instant::now();
        for escapes in [true, false] {
            let (passage, gaps) = text_to_passage(&"[".repeat(200_000), &[], escapes);
            assert!(gaps.is_empty() && passage.len() == 200_000);
            let (_, gaps) = text_to_passage(&format!("[[{}]]", " ".repeat(200_000)), &[], escapes);
            assert_eq!(gaps.len(), 1);
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());

        assert!(honest_count(br#"<sst count="5" uniqueCount="5">"#) && honest_count(b"<sst><si><t>uniqueCount</t></si></sst>"));
        for bad in ["18446744073709551615", "&#57;99", "1000000000000000"] {
            assert!(!honest_count(format!("<sst uniqueCount = '{bad}'>").as_bytes()), "{bad}");
        }

        let mut doc = sample();
        doc.variants.clear();
        let many: Vec<String> = (0..2_000).map(|i| format!("{i}")).collect();
        let gaps = json!([{ "id": "g1", "kind": "input", "answers": many }]);
        doc.questions = (0..21).map(|_| q("cloze", "?", 1.0, json!({ "passage": "{{g1}}", "gaps": gaps }), vec![])).collect();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.xlsx");
        export(&doc, &path).unwrap();
        assert!(import(&path, 1).unwrap_err().0.contains("ответов"));

        doc.questions = vec![q("short", "?", 1.0, json!({ "answers": many }), vec![])];
        assert!(export(&doc, &path).unwrap_err().0.contains("больше 495"));
    }

    #[test]
    fn many_warnings_are_cut() {
        let mut w = Warnings::default();
        (0..1_000).for_each(|_| w.push("я".repeat(10_000)));
        let list = w.finish();
        assert_eq!((list.len(), list[0].chars().count(), list[200].as_str()), (201, 401, "…и ещё замечаний: 800"));
    }

    #[test]
    fn variants_with_equal_names_do_not_merge() {
        let mut doc = sample();
        doc.variants[1].name = "Вариант 1".into();
        let names: Vec<String> = round(&doc).doc.variants.into_iter().map(|v| v.name).collect();
        assert_eq!(names, ["Вариант 1", "Вариант 1 (2)"]);
    }

    #[test]
    fn too_long_text_is_named_in_russian() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.xlsx");
        let mut doc = sample();
        doc.questions[1].text = "я".repeat(CELL_MAX);
        export(&doc, &path).unwrap();
        doc.questions[1].text = "😀".repeat(CELL_MAX / 2 + 1);
        let error = export(&doc, &path).unwrap_err().0;
        assert!(error.starts_with("Вариант 1, вопрос 2: текст длиннее"), "{error}");
        assert_eq!(cell_part(&doc.questions[1].text).encode_utf16().count(), CELL_MAX);
        assert_eq!(cell_part("коротко"), "коротко");
    }

    /// Далёкая ячейка, повтор длинной строки и сильно сжатый файл — отказ или чтение, но быстро и без гигабайтов.
    #[test]
    fn huge_tables_are_cheap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.xlsx");
        let build = |fill: &dyn Fn(&mut rust_xlsxwriter::Worksheet)| {
            let mut wb = Workbook::new();
            wb.add_worksheet().set_name(SHEET_TEST).unwrap().write_string(0, 0, "Название").unwrap();
            let ws = wb.add_worksheet().set_name(SHEET_Q).unwrap();
            for (c, v) in ["Тип", "Текст", "Ответ 1"].iter().enumerate() {
                ws.write_string(0, c as u16, *v).unwrap();
            }
            for (c, v) in ["Краткий ответ", "Сколько?", "2"].iter().enumerate() {
                ws.write_string(1, c as u16, *v).unwrap();
            }
            fill(ws);
            wb.save(&path).unwrap();
        };
        let started = std::time::Instant::now();
        build(&|ws| {
            ws.write_string(1_048_575, 16_383, "далеко").unwrap();
        });
        assert_eq!(import(&path, 1).unwrap().doc.questions.len(), 1);
        let long = "x".repeat(CELL_MAX);
        build(&|ws| {
            for r in 2..9_000 {
                ws.write_string(r, 1, &long).unwrap();
            }
        });
        assert_eq!(import(&path, 1).unwrap_err().0, too_big().0);

        // 300 МБ нулей в небольшом файле.
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        zip.start_file("xl/sharedStrings.xml", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).unwrap();
        for _ in 0..300 {
            std::io::Write::write_all(&mut zip, &vec![0u8; 1 << 20]).unwrap();
        }
        zip.finish().unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() < 1 << 20);
        assert_eq!(import(&path, 1).unwrap_err().0, too_big().0);
        std::fs::write(&path, "не таблица").unwrap();
        assert!(import(&path, 1).unwrap_err().0.contains("повреждён"));
        assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
    }
}
