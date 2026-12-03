# agent_master_plan_002

Статус: P0 toolchain/ELF baseline завершён

Дата: 2026-12-03

## Цель

Получить воспроизводимую сборку Rust firmware для ATmega1284P и проверить ELF.

## Выполненные действия

- Установлен AVR-GCC 16.1.0 через Windows package manager.
- Подтверждён generic nightly target `avr-none`.
- Добавлен `rust-toolchain.toml` с nightly и компонентом `rust-src`.
- Добавлен `.cargo\config.toml` с:
  - target `avr-none`;
  - `-Zbuild-std=core`;
  - CPU `atmega1284p`;
  - linker `avr-gcc`;
  - `-mmcu=atmega1284p`;
  - linker garbage sections cleanup.
- Исправлен manifest `avr-device`: выбрана feature `atmega1284p`.
- Выполнена release-сборка без speculative AVR HAL API.

## Результат сборки

Команда:

```powershell
cargo build --release
```

Прошла успешно. Проверенный артефакт:

- `C:\Git\Rust\secu3\secu3app_rs\target\avr-none\release\secu3app_rs.elf`
- формат: `elf32-avr`
- архитектура: `avr:51`
- размеры: text 148, data 0, bss 0 bytes

## Следующий шаг

P0 core implementation в работе:

1. Реализовать virtual system timer на Timer2 с 10 ms tick.
2. Реализовать watchdog turn-off/start/reset.
3. Реализовать ADC sensor snapshot.
4. Перенести CKPS event state и engine rotation timeout.
5. Затем подключить engine state machine и основной loop.
