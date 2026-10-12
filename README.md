# Тестор

Тесты для учеников по локальной Wi‑Fi сети: учитель собирает тест в программе, ученики проходят его в браузере телефона по QR-коду. Интернет не нужен.

ТЗ и план: [docs/SPEC.md](docs/SPEC.md).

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
pnpm build          # установщик (.dmg / .msi) в apps/desktop/src-tauri/target/release/bundle
pnpm typecheck      # проверка типов TS
cd apps/desktop/src-tauri && cargo test   # тесты Rust
```

Интерфейс учителя можно разрабатывать и в обычном браузере: `pnpm --filter @testor/desktop dev` → http://localhost:1420. Команды Tauri там подменяет заглушка `apps/desktop/src/devMock.ts` (только в режиме разработки, в сборку не попадает).

Сервер для учеников слушает порт 8765 (если занят — следующие по порядку).
