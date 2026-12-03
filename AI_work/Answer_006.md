# Answer_006

Дата: 2026-12-04

Исправлена ошибка `can't find crate for core`:

- AVR больше не назначен глобальной Cargo-целью.
- AVR-сборка запускается через `cargo build-avr`; alias явно добавляет
  `-Zbuild-std=core`.
- Host build и тесты используют host target и не требуют AVR `core`.
- AVR-only зависимости ограничены AVR target.

Проверки пройдены:

- `cargo build --release`
- `cargo test --lib --target x86_64-pc-windows-msvc` — 3 passed
- `cargo build-avr`
