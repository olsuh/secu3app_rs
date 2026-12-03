# agent_master_plan_009

Статус: CKPS capture mailbox и Timer1 input-capture timing приведены к C profile;
angle-based spark scheduling ещё не подключён

Дата: 2026-12-04

## Выполнено

- Заменён счётчик CKP-прерываний на bounded FIFO из четырёх 16-bit ICR1
  timestamps. Main-loop обрабатывает исходные захваты по порядку, не читая
  позднее текущее значение ICR1 вместо потерянного исторического значения.
- Переполнение FIFO не перезаписывает записи; sticky error блокирует ignition
  state. Буфер и error сбрасываются только при обработке остановки двигателя.
- Timer1 CKPS init перенесён на generated PAC и соответствует стандартному
  `ckps.c`: normal compare-output mode, noise cancel, rising-edge capture,
  prescaler 64 (312.5 kHz при F_CPU=20 MHz), capture interrupt enable.
- Остальная обработка CKPS остаётся в main-loop; никаких GPIO/ignition output
  actions не добавлено.

## Граница этапа

Этот этап устраняет потерю точных timestamps между input-capture ISR и
main-loop и исправляет Timer1 tick scale для будущего angle planner.
Он не переносит `process_ckps_cogs`, tooth-latch/current-angle math,
spark/dwell scheduling от crank angle или injector phase planner.

Очередь имеет фиксированную глубину 4; при backlog больше вместимости ignition
inhibit остаётся активным до перехода в engine-stopped reset/resynchronization.

## Проверки

- Host default features: `cargo test --lib --target x86_64-pc-windows-msvc` —
  13 passed.
- Host без default features: `cargo test --lib --no-default-features
  --target x86_64-pc-windows-msvc` — 12 passed.
- AVR: `cargo build-avr` — success.
- ELF: text 1636, data 52, bss 40 bytes; Timer1 vectors 12/13/14 присутствуют.
