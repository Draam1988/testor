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
use calamine::{open_workbook_auto, Data, Reader};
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

/// Первое « = » вне формул `$…$`.
fn split_pair(s: &str) -> Option<(String, String)> {
    let chars: Vec<char> = s.chars().collect();
    let mut in_math = false;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '$' => in_math = !in_math,
            '=' if !in_math && i > 0 && chars[i - 1] == ' ' && chars.get(i + 1) == Some(&' ') => {
                let left: String = chars[..i - 1].iter().collect();
                let right: String = chars[i + 2..].iter().collect();
                return Some((left, right));
            }
            _ => {}
        }
        i += 1;
    }
    None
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

/// Пропуски `{{id}}` → `[[Париж|Paris]]` / `[[*4|5|22]]`.
fn passage_to_text(data: &Value) -> String {
    let passage = str_of(data, "passage");
    let gaps = arr(data, "gaps");
    let mut out = String::new();
    let chars: Vec<char> = passage.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' && chars.get(i + 1) == Some(&'{') {
            if let Some(end) = chars[i + 2..].iter().position(|c| *c == '}') {
                let id: String = chars[i + 2..i + 2 + end].iter().collect();
                if chars.get(i + 2 + end + 1) == Some(&'}') {
                    let gap = gaps.iter().find(|g| str_of(g, "id") == id);
                    let alts: Vec<String> = match gap {
                        Some(g) if str_of(g, "kind") == "select" => {
                            let correct = str_of(g, "correct");
                            arr(g, "options")
                                .iter()
                                .map(|o| format!("{}{}", if str_of(o, "id") == correct { "*" } else { "" }, str_of(o, "text")))
                                .collect()
                        }
                        Some(g) => arr(g, "answers").iter().filter_map(Value::as_str).map(str::to_string).collect(),
                        None => Vec::new(),
                    };
                    out.push_str(&format!("[[{}]]", alts.join("|")));
                    i += 2 + end + 2;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `[[…]]` → пропуски; возвращает (passage с `{{id}}`, gaps).
fn text_to_passage(text: &str) -> (String, Vec<Value>) {
    let mut passage = String::new();
    let mut gaps = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let Some(len) = rest[start + 2..].find("]]") else { break };
        passage.push_str(&rest[..start]);
        let inner = &rest[start + 2..start + 2 + len];
        let alts: Vec<String> = inner.split('|').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
        let id = format!("g{}", &new_id().replace('-', "")[..8]);
        if let Some(pos) = alts.iter().position(|a| a.starts_with('*')) {
            let options: Vec<Value> = alts
                .iter()
                .map(|a| json!({ "id": new_id(), "text": a.trim_start_matches('*').trim(), "imageId": Value::Null }))
                .collect();
            let correct = options[pos]["id"].clone();
            gaps.push(json!({ "id": id, "kind": "select", "answers": [], "options": options, "correct": correct }));
        } else {
            gaps.push(json!({ "id": id, "kind": "input", "answers": alts, "options": [], "correct": Value::Null }));
        }
        passage.push_str(&format!("{{{{{id}}}}}"));
        rest = &rest[start + 2 + len + 2..];
    }
    passage.push_str(rest);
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
                        format!("{} = {}", str_of(p, "left"), str_of(p, "right")),
                        vec![img(opt_str(p, "leftImageId").as_ref()), img(opt_str(p, "rightImageId").as_ref())],
                    )
                })
                .collect();
            list.extend(arr(d, "extras").iter().map(|x| (format!("= {}", str_of(x, "text")), vec![img(opt_str(x, "imageId").as_ref())])));
            list
        }
        "ordering" => arr(d, "items").iter().map(|i| (str_of(i, "text"), vec![img(opt_str(i, "imageId").as_ref())])).collect(),
        "cloze" => vec![(passage_to_text(d), vec![])],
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
        for v in &doc.variants {
            rows.extend(doc.variant_questions(Some(&v.id)).into_iter().map(|q| (v.name.clone(), q)));
        }
    }
    let mut names = ImageNames::default();
    let table: Vec<Vec<(String, Vec<String>)>> = rows.iter().map(|(_, q)| entries(q)).collect();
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
        "Краткий ответ: в «Ответ 1», «Ответ 2»… допустимые записи верного ответа. Числа сравниваются по величине: 0,5 и 1/2 — один ответ. «Точная запись» = да — засчитывать только записанное (2/4 — не 1/2). «Числовой ответ» — да/нет, «Допуск» — число.",
        "Соответствие: «Франция = Париж»; лишний вариант справа — «= Лондон» (пробелы вокруг «=» обязательны).",
        "Порядок: элементы в ПРАВИЛЬНОМ порядке, ученик получит их перемешанными.",
        "Пропуски: в «Текст» — задание, в «Ответ 1» — текст с пропусками: «Столица — [[Париж|Paris]], 2+2=[[*4|5|22]]» (звёздочка — верный вариант у выбора).",
        "Развёрнутый ответ: «Макс. длина» — сколько знаков можно писать (по умолчанию 2000). Оценивает учитель.",
        "Если Excel сам меняет запись (1/2 становится датой), выберите для ячейки формат «Текстовый» и впишите её заново. В столбцах ответов этот формат уже стоит.",
        "Формулы пишутся между долларами: $\\frac{1}{2}$.",
        "Варианты теста: в колонке «Вариант» название варианта; строки с одним названием — один вариант. Пусто — вариант один.",
        "Картинки лежат на листе «Картинки» (не трогайте). Чтобы привязать картинку, впишите её имя (img1…) в «Картинка» или «Картинка k». У соответствия: «img1|img2» — слева и справа.",
        "Картинки внутри вариантов пропусков с выбором в таблицу не переносятся.",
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
    ];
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

/// Картинка по имени из ячейки; нет такой на листе «Картинки» — замечание.
fn image(ids: &HashMap<String, String>, warnings: &mut Vec<String>, cell: &str, at: &str) -> Option<String> {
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

pub fn import(path: &Path, now: u64) -> AppResult<Imported> {
    let mut wb = open_workbook_auto(path).map_err(|e| AppError::new(format!("Не удалось открыть файл Excel: {e}")))?;
    let mut warnings: Vec<String> = Vec::new();

    let test_sheet = wb.worksheet_range(SHEET_TEST).map_err(|_| AppError::new("В файле нет листа «Тест» — это не таблица Тестора"))?;
    let q_sheet = wb.worksheet_range(SHEET_Q).map_err(|_| AppError::new("В файле нет листа «Задания» — это не таблица Тестора"))?;
    let img_sheet = wb.worksheet_range(SHEET_IMG).ok();

    // Паспорт теста.
    let mut meta: HashMap<String, String> = HashMap::new();
    for row in test_sheet.rows() {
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
    let settings: Value = serde_json::from_str(&get("Параметры запуска (JSON)")).unwrap_or_else(|_| json!({}));
    let created = get("Создан (мс)").parse::<u64>().unwrap_or(0);

    // Картинки: имя → (формат, base64).
    let mut parts: BTreeMap<String, (String, BTreeMap<u32, String>)> = BTreeMap::new();
    if let Some(range) = &img_sheet {
        for row in range.rows().skip(1) {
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
    let mut rows_iter = q_sheet.rows();
    let header: Vec<String> = rows_iter.next().map(|r| r.iter().map(|c| norm(&cell_text(c))).collect()).unwrap_or_default();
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

    let mut questions: Vec<Question> = Vec::new();
    let mut variants: Vec<Variant> = Vec::new();
    for (idx, row) in rows_iter.enumerate() {
        let at = format!("Строка {}", idx + 2);
        let cell = |c: Option<usize>| c.and_then(|c| row.get(c)).map(cell_text).unwrap_or_default();
        let is_spoiled = |c: usize| row.get(c).is_some_and(|d| spoiled(d).is_some());
        for (c, d) in row.iter().enumerate() {
            // Чужие столбцы таблицы («Дата урока») не читаются — и замечаний не дают.
            let ours = known.contains(&Some(c)) || answer_cols.iter().any(|(_, a, i)| *a == c || *i == Some(c));
            if let (true, Some(why), Some(title)) = (ours, spoiled(d), header.get(c)) {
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
                        let (left, right) = split_pair(a).unwrap_or_else(|| {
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
                let source = answers.first().map(|(_, a, _)| a.clone()).unwrap_or_default();
                let (passage, gaps) = text_to_passage(&source);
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
    Ok(Imported { doc, warnings })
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
}
