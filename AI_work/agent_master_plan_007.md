# agent_master_plan_007

Статус: spark/dwell scheduler model реализована; hardware compare integration не включена

Дата: 2026-12-04

## Выполнено

- Реализована `WheelTiming` по C fixed-point формулам:
  - degrees-per-tooth и reciprocal;
  - нормализация tooth index по 720° циклу;
  - искровая задержка с 2-tick vector compensation;
  - dwell start delay, двухзубое окно и минимальный dwell dead time.
- Реализована bounded FIFO ignition queue с wrapping 16-bit deadline.
- Очередь выдаёт явную ошибку заполнения и очищается при останове двигателя.
- `EngineCore` предоставляет планирование spark/dwell событий.
- Реализованы reference/edge unit tests для геометрии, задержек, wraparound,
  полного queue и START/IDLE/WORK edge cases.

## Граница этапа

Timer1 COMPA/COMPB не подключены к физическим выходам. События остаются
типизированными записями в очереди; это позволяет тестировать арифметику без
включения зажигания на аппаратуре. Следующий подэтап:

1. Перенести Timer1 compare interrupt и dequeue semantics.
2. Увязать engine capture pipeline с `WheelTiming`.
3. Перенести injection COMPB schedule и обеспечить feature gate.
4. Добавить C-derived vectors перед включением output callbacks.

## Проверки

- Host: `cargo test --lib --target x86_64-pc-windows-msvc` — 9 passed.
- AVR: `cargo build-avr` — success.
- ELF: text 698, data 8, bss 20 bytes; vectors 11, 12, 24 присутствуют.
