# Тестор

Тесты для учеников по локальной Wi‑Fi сети: учитель собирает тест в программе, ученики проходят его в браузере телефона по QR-коду. Интернет не нужен.

ТЗ и план: [docs/SPEC.md](docs/SPEC.md).

## Дизайн

Стиль «Classical» (антиква, тонкие линейки, золото как штрих). Шрифты Cormorant Garamond и Lora лежат локально в `packages/shared/fonts` (SIL OFL 1.1) — программа и сайт ученика работают без интернета. Значки — контуры в стиле Lucide (`packages/shared/src/icons.ts`).

## Структура

```
apps/desktop    программа учителя: Tauri 2 (Rust, src-tauri/) + React
apps/student    сайт ученика (Preact), вшивается в программу
packages/shared общие типы TypeScript
```

## Требования для разработки
Rust (stable), Node.js 20+, pnpm. На macOS — Xcode Command Line Tools; на Windows — Visual Studio Build Tools (C++) и WebView2.

## Команды

```bash
pnpm install        # зависимости
pnpm dev            # запуск программы в режиме разработки
pnpm build          # установщик (.dmg на Mac, .exe/.msi на Windows) — подробно в docs/BUILD.md
pnpm typecheck      # проверка типов TS
cd apps/desktop/src-tauri && cargo test   # тесты Rust
```

Интерфейс учителя можно разрабатывать и в обычном браузере: `pnpm --filter @testor/desktop dev` → http://localhost:1420. Команды Tauri там подменяет заглушка `apps/desktop/src/devMock.ts` (только в режиме разработки, в сборку не попадает).

Сайт ученика удобно отлаживать без окна программы — отладочным сервером урока (журнал в памяти, тестовый класс «5А»):

```bash
pnpm build:student
cd apps/desktop/src-tauri && cargo run --features devserver --bin devserver
```

Затем http://localhost:8765 в браузере; действия учителя — адресами `/dev/start?mode=named|open`, `/dev/end`, `/dev/kick?name=…`, `/dev/view`, `/dev/work?timer=2&shuffle=1` (демо-тест), `/dev/work_end`, `/dev/extend?min=1`.

Сервер для учеников слушает порт 8765 (если занят — следующие по порядку).
