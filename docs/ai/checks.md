# Проверки

Источник истины: какими командами проверять и что они покрывают. Команды — из корня репозитория.

## Подготовка

```bash
pnpm install --frozen-lockfile
pnpm build:student
```

Версия Rust закреплена в `rust-toolchain.toml`. Если `cargo` не найден в PATH — он лежит в `~/.rustup/toolchains/<версия>-<платформа>/bin`.

## CHECK_FAST — на каждую задачу

Типы всегда, тесты — те, что связаны с изменённым:

```bash
pnpm typecheck
pnpm --filter @testor/desktop exec vitest run <часть имени файла>
cd apps/desktop/src-tauri && cargo test --locked <модуль>
```

## CHECK_FULL — критичный код и конец этапа

```bash
pnpm typecheck
pnpm --filter @testor/desktop test
pnpm build:student
cd apps/desktop/src-tauri && cargo test --locked
cd apps/desktop/src-tauri && cargo clippy --locked --all-targets --features devserver -- -D warnings
pnpm --filter @testor/desktop build
```

Clippy — 0 предупреждений. Линтера для TS в проекте нет.

## E2E — конец этапа

Отладочный сервер (журнал в памяти, класс «5А»), затем сценарии. Нужен Chrome.

```bash
cd apps/desktop/src-tauri && cargo run --locked --features devserver --bin devserver
```

```bash
uv run --with playwright python tests/browser_regressions.py
```

Порт 8765 один на машину: прогоны не параллелить. Действия учителя — GET-адреса `/dev/…`: `start?mode=named|open`, `end`, `work?timer=2&shuffle=1&mark=1` (`mark` — узор с именем, `probe=` — адрес проверки интернета), `work_end`, `extend?min=1`, `release`, `kick?name=`, `wake`, `newcode`, `room`, `view` (состояние пульта в JSON). Сигналы телефона: страница `phone`, записанное — `signals`. Все маршруты — `devserver.rs`.

## Нагрузка — вручную

35 имитированных телефонов настоящими запросами и WebSocket: подпись, работа из 20 вопросов, сдача, разбор. Около минуты; печатает число и время запросов телефонов и чтений пульта. Прошлые цифры — в `PROGRESS.md`, задача 5.3.

```bash
cd apps/desktop/src-tauri && cargo test --release --locked load_tests -- --ignored --nocapture
```

## Чего автоматика не проверяет

Записывать в `PROGRESS.md` как «не проверено», если задача это затрагивает:

- реальные телефоны: сворачивание, блокировка экрана, шторка, разделённый экран, поведение Wi‑Fi без интернета — матрица в [integrity.md](integrity.md#матрица-проверки-на-телефонах);
- системная печать, установщики, Windows/WebView2;
- 35 настоящих телефонов по Wi‑Fi на слабом школьном компьютере (имитатор работает без сети).

## CI

- `.github/workflows/checks.yml` — на каждый пуш и PR: весь `CHECK_FULL` на macOS и Windows. `E2E` в CI нет.
- `.github/workflows/windows.yml` — ручной запуск: установщики для Windows (NSIS) и macOS (для Apple и Intel), каждый ставится и запускается на чистой машине. Не проверяются: предупреждения системы о неподписанной программе, компьютер без WebView2, брандмауэр (ответ берётся с самого компьютера) и содержимое окна.
