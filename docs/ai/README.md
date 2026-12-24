# Документация для агента: карта

Точка входа для ИИ-агента (Claude Code). Правила работы — [CLAUDE.md](../../CLAUDE.md).

**Принцип.** Одна тема — один файл, и он единственный источник истины по ней. Этот индекс фактов не содержит, только ссылки. Нужен факт из чужой темы — ставь ссылку, не копируй. Если документ расходится с кодом, прав документ; известные расхождения помечены кодом находки (`INT-2`, `GR-3`…) из отчёта ревью.

## Источники истины

| Тема | Файл | Читать, когда |
|---|---|---|
| Что это за продукт, для кого, принципы, чего не делаем | [product.md](product.md) | всегда в начале |
| Из чего состоит код, куда класть новое, кто кого импортирует | [architecture.md](architecture.md) | перед любой правкой кода |
| Соглашения и ловушки | [conventions.md](conventions.md) | перед любой правкой кода |
| Команды проверок, отладочный сервер, CI | [checks.md](checks.md) | перед коммитом |
| Уроки, коды, участники, работы, попытки, таймер | [lessons-works.md](lessons-works.md) | `lessons.rs`, `works.rs`, `room.rs` |
| Проверка ответов, баллы, оценки, показ результата | [grading.md](grading.md) | `answer_check.rs`, `works.rs`, `reports.rs` |
| Контроль ухода со страницы, связи и интернета | [integrity.md](integrity.md) | `activity.rs`, `connection.rs`, `episodes.rs`, `useActivity.ts`, `visibilityQueue.ts` |
| HTTP API и WebSocket телефона | [student-api.md](student-api.md) | `server.rs`, `api.ts`, `useRoom.ts` |
| Сайт ученика: экраны, хранение, офлайн | [student-site.md](student-site.md) | `apps/student` |
| Окно учителя: экраны, команды, события | [teacher-ui.md](teacher-ui.md) | `apps/desktop/src`, `lib.rs` |
| Журнал `journal.db`: схема, миграции | [journal-db.md](journal-db.md) | `journal.rs`, любой SQL |
| Файл `.test`, типы вопросов, варианты, черновики | [test-format.md](test-format.md) | `test_file.rs`, `model.ts` |
| Быстрый ввод, Excel, печать | [exchange-print.md](exchange-print.md) | `quickInput.ts`, `xlsx_io.rs`, `print/` |
| Сеть класса: адреса, порт, роутер | [network.md](network.md) | `net.rs`, `QrPanel.tsx` |
| Сборка установщиков | [../BUILD.md](../BUILD.md) | выпуск версии |

## Рабочие файлы

| Файл | Что |
|---|---|
| [TASKS.md](TASKS.md) | список задач и отметки |
| [PLAN.md](PLAN.md) | поэтапный план исправлений |
| [PROGRESS.md](PROGRESS.md) | журнал: что сделано и проверено |
| [REVIEW-2026-12-24.md](REVIEW-2026-12-24.md) | отчёт ревью: находки с кодами |
| [REPORT-2026-12-25.md](REPORT-2026-12-25.md) | итоговый отчёт для владельца на 25.12.2026 (не источник истины) |

## Исторические документы

Описывают замысел и ход работ на дату написания. **Не источник истины**; при расхождении верны файлы из таблицы выше.

- [../SPEC.md](../SPEC.md) — исходное ТЗ этапа 1 (раздел 5 «API» и схема данных устарели).
- [../CONSTRUCTOR.md](../CONSTRUCTOR.md) и [../plans/](../plans/) — план развития конструктора, 7 этапов, выполнены.
- [../FEEDBACK.md](../FEEDBACK.md) — отзывы учителя.
- [../REVIEW-FIXES-2026-11-01.md](../REVIEW-FIXES-2026-11-01.md), [../superpowers/](../superpowers/) — прошлое ревью и его план.
- [../../README.md](../../README.md) — витрина репозитория для людей.
