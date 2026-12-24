# Файл `.test`, типы вопросов, черновики

Источник истины: что лежит в файле теста и как устроены типы вопросов. Код: `test_file.rs`, `works.rs` (разбор `data`), `apps/desktop/src/model.ts`, `packages/shared`.

## Файл

База SQLite: `application_id = 0x54535452` («TSTR»), `user_version = 1`. Таблицы `meta` (ключ — значение), `questions`, `options`, `assets` (картинки BLOB). Только содержимое теста, без результатов. Файл новее программы не открывается.

Запись — во временный файл рядом и переименование. Картинки, на которые нет ссылок, выбрасываются; ссылкой считается любое строковое поле `data`, имя которого оканчивается на `imageId`.

Файл приходит от других людей: содержимое недоверенное (`EX-9`, `EX-10`).

## Варианты теста

`meta.variants` — список `{id, name, questionIds}`; `questions` — общий список. Пусто — вариант один. Вопрос входит ровно в один вариант. Один вариант приводится к «без вариантов».

## Типы вопросов

| `type` | `data` |
|---|---|
| `single`, `multiple`, `truefalse` | пусто; ответы в `options` |
| `short` | `answers[]`, `numeric`, `tolerance`, `exact` (необязательное) |
| `matching` | `pairs[] {id, left, leftImageId, right, rightImageId}`, `extras[]` |
| `ordering` | `items[]` в верном порядке |
| `cloze` | `passage` с метками `{{id}}`, `gaps[] {id, kind: input\|select, answers, options, correct}` |
| `essay` | `maxLength` (2000, не больше 5000) |

Запуск проверяет тест (`validate_test`): текст или картинка у вопроса, полнота ответов, баллы > 0. Подсказки редактора повторяют эти правила на TS.

## Текст и формулы

Формула — `$LaTeX$` внутри текста, буквальный доллар — `\$`. Простая дробь `2/3` и степень `a^2` показываются формулой и без долларов. В верных записях краткого ответа формул нет. Разбор — `packages/shared/src/math.ts`, рисование — `packages/math`.

## Черновики

Автосохранение раз в несколько секунд в `app_data_dir/drafts`, ключ — путь файла или `new:<uuid>`. Файл теста не меняется до «Сохранить». Файл переименовали или перенесли — черновик виден в списке «Черновики» библиотеки, как у несохранённого теста.

## Новый тип вопроса

Схема файла не меняется. Затронуть: `works.rs` (`QUESTION_KINDS`, `question_problem`, `public_data`, `shown_order`, `check_answer`, `grade_question`), `reports.rs` (ключ, сводка), `xlsx_io.rs`, `packages/shared`, редактор и предпросмотр, `print/paperOrder.ts`, `quickInput.ts`, `QuestionInput.tsx`, `reportImage.ts`.
