# Answer_005

Дата: 2026-12-04

Исправлена проблема `can't find crate for test`.

Изменения:

- AVR binary отключён от тестового harness через `[[bin]] test = false`.
- Добавлена host-compatible core library `secu3app_core`.
- Удалён глобальный `build-std=core` из `.cargo/config.toml`.
- Для AVR release сборка использует явный флаг
  `cargo build -Zbuild-std=core --release`.
- Добавлены 3 unit-теста CKPS и engine state machine.

Проверка:

- `cargo test --lib --target x86_64-pc-windows-msvc`: 3 теста прошли.
- AVR release-сборка прошла.
- ELF сохранён размером text 698, data 8, bss 20 байт.
