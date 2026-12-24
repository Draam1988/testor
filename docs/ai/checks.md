# Проверки

Источник истины: какими командами проверять и что они покрывают. Команды — из корня репозитория.

## Подготовка

```bash
pnpm install --frozen-lockfile
pnpm build:student
```

Если `cargo` не найден в PATH — он лежит в `~/.rustup/toolchains/<toolchain>/bin`.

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
cd apps/desktop/src-tauri && cargo clippy --locked --all-targets --features devserver
pnpm --filter @testor/desktop build
```

Clippy — 0 предупреждений. Если компонент не установлен (`rustup component add clippy`), так и записать в `PROGRESS.md`. Линтера для TS в проекте нет.

## E2E — конец этапа

Отладочный сервер (журнал в памяти, класс «5А»), затем сценарии. Нужен Chrome.

```bash
cd apps/desktop/src-tauri && cargo run --locked --features devserver --bin devserver
```

```bash
uv run --with playwright python tests/browser_regressions.py
```

Порт 8765 один на машину: прогоны не параллелить. Действия учителя — GET-адреса `/dev/…`: `start?mode=named|open`, `end`, `work?timer=2&shuffle=1`, `work_end`, `extend?min=1`, `release`, `kick?name=`, `wake`, `newcode`, `room`, `view` (состояние пульта в JSON). Все маршруты — `devserver.rs`.

## Чего автоматика не проверяет

Записывать в `PROGRESS.md` как «не проверено», если задача это затрагивает:

- реальные телефоны: сворачивание, блокировка экрана, шторка, разделённый экран, поведение Wi‑Fi без интернета — матрица в [integrity.md](integrity.md#матрица-проверки-на-телефонах);
- системная печать, установщики, Windows/WebView2;
- нагрузка от 35 телефонов.

## CI

Только `.github/workflows/windows.yml`: ручной запуск, собирает установщик NSIS. Тестов в CI нет (`OPS-1`).
