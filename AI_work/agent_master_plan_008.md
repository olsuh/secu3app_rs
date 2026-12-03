# agent_master_plan_008

Статус: Timer1 compare dispatch и injection COMPB event pipeline добавлены;
физические выходы остаются отключёнными

Дата: 2026-12-04

## Выполнено

- Добавлен Timer1 COMPA ISR через PAC-регистры ATmega1284P:
  dequeue из общей scheduled FIFO, публикация типизированного события и
  программирование следующего compare.
- Scheduled FIFO имеет полезную вместимость 3 события, как C ring queue;
  очередь защищена critical section и разделяется main-loop/ISR.
- Late-event compare применяет двухтактную коррекцию и 16-bit wrapping
  arithmetic; добавлены проверки нормального срока, просроченного события и wrap.
- Добавлен bounded dispatch FIFO вместимостью 4. При переполнении ISR выставляет
  sticky overflow, отключает дальнейший compare и не перезаписывает события.
  Main-loop видит overflow и запрещает ignition state.
- Добавлен Timer1 COMPB ISR, собираемый только с feature `fuel_inject`.
  Он отключает COMPB interrupt и публикует `InjectionStart` в dispatch FIFO;
  физический выход форсунки не переключается. Входной delay должен быть
  рассчитан injector planner, который ещё предстоит перенести.
- Main-loop удерживает событие в typed pending slot, пока следующий этап не
  добавит безопасный consumer/output policy.
- Таймерные регистры обращаются через generated PAC, без предположительных
  адресов. COMPA/COMPB ISR не выполняют GPIO/coil/injector callbacks.

## Граница этапа

Реализован compare queue/dispatch pipeline, но CKPS capture ещё не вычисляет
полный angle-to-spark/dwell plan и injection delay planner не перенесён.
Реальные ignition/injector outputs по-прежнему отключены. Перед их подключением
нужны C-derived vectors и отдельная проверка output policy.

## Проверки

- Host default features: `cargo test --lib --target x86_64-pc-windows-msvc` —
  12 passed.
- Host без default features: `cargo test --lib --no-default-features
  --target x86_64-pc-windows-msvc` — 11 passed.
- AVR без `fuel_inject`: сборка успешна; vector 13 реализован, vector 14 остаётся
  weak default handler.
- AVR с default features: `cargo build-avr` успешен; ELF содержит сильные
  `__vector_13` и `__vector_14`.
- Default AVR ELF: text 1454, data 52, bss 21 bytes.
