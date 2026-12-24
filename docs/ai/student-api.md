# API телефона

Источник истины: HTTP и WebSocket между телефоном и программой. Код: `server.rs`, `room.rs`; клиент — `apps/student/src/{api,useRoom}.ts`; типы — `packages/shared/src/index.ts`.

Только `http://`, без шифрования. Слушает `0.0.0.0` ([network.md](network.md)). Токен — заголовок `x-testor-token`, код из адреса — `x-testor-code`. Ошибка — `{ "error": "русский текст" }`.

| Метод и путь | Токен | Назначение |
|---|---|---|
| `GET /api/ping` | — | связь, версия, время; окну учителя — событие `device-connected` |
| `GET /api/state` | необязателен | всё состояние экрана: урок, «я», список имён, работа, `needCode`, `serverNow` |
| `POST /api/join` | — | `{lessonId, studentId \| name, code}` → `{token, participantId}` |
| `POST /api/leave` | да | «Это не я» |
| `POST /api/work/open` | да | создаёт или продолжает попытку, отдаёт вопросы и сохранённые ответы |
| `POST /api/work/answer` | да | `{workId, questionId, answer}` |
| `POST /api/work/submit` | да | `{workId}`; повторная сдача не ошибка |
| `POST /api/work/activity` | да | `{workId, events: [{id, at, hidden}]}`, до 100 за раз, 10 000 на попытку; принимается и после урока |
| `GET /api/work/result` | да | разбор, если политика позволяет ([grading.md](grading.md)) |
| `GET /api/work/{work}/asset/{asset}` | нет | картинка из снимка теста, вечный кэш |
| `GET /ws?token=` | необязателен | события комнаты; открытое соединение = «на связи» |
| остальное | — | файлы сайта, неизвестный путь → `index.html`; неизвестный `/api/…` → 404 |

Коды: 401 — нет подписи, 403 — нельзя (рано смотреть результат, чужая работа), 404 — нет, 409 — любая `AppError`, в том числе внутренний сбой (`LW-12`).

`answer`: список id (выбор, порядок), строка (краткий, развёрнутый) или словарь (соответствие, пропуски).

## События WebSocket

Сервер → телефон: `refresh`, `lesson_started`, `lesson_ended`, `work_started`, `work_ended`, `time_changed`, `results_released`, `kicked`, `wake_up`. Рассылаются всем. На любое событие, кроме `wake_up`, телефон перечитывает `/api/state` с задержкой 150–450 мс. `wake_up` и `kicked` несут `participantId`. Телефон по WebSocket ничего не сообщает.

## Чего телефон знать не должен

- Признаки верного варианта, верные записи, верный порядок, ответы пропусков — до разрешённого разбора.
- Настоящие id правых частей «Соответствия»: они совпадают с id левых. Наружу идут подменные id (`matching_public.rs`), в том числе в разборе.
- Чужие ответы и баллы, вопросы чужого варианта.

Любое новое поле в `PublicQuestion`, `WorkPayload`, `StudentState` — задача высокого риска.
