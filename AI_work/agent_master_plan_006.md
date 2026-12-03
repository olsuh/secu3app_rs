# agent_master_plan_006

Статус: исправлен host/AVR target выбор в Cargo

Дата: 2026-12-04

## Причина

Глобальный `[build] target = "avr-none"` направлял обычные Cargo и IDE builds на
AVR. `avr-none` не имеет prebuilt `core`, поэтому такие команды завершались
`can't find crate for core`. AVR требует nightly `-Zbuild-std=core`.

## Изменения

- Убран глобальный default AVR target.
- Добавлен alias `cargo build-avr`, включающий feature firmware, `avr-none` и
  `-Zbuild-std=core`.
- AVR-only dependencies переведены под `cfg(target_arch = "avr")`.
- Firmware binary запускается только при feature `avr-firmware`.
- Обычные host build и IDE analysis больше не требуют AVR `core`.

## Проверки

- `cargo build --release` — успешно.
- `cargo test --lib --target x86_64-pc-windows-msvc` — 3 passed.
- `cargo build-avr` — успешно.

## Команды

- Host library: `cargo build --release`
- Host tests: `cargo test --lib --target x86_64-pc-windows-msvc`
- ATmega1284P firmware: `cargo build-avr`
