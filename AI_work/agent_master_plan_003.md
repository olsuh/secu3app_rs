# agent_master_plan_003

Статус: P0 core implementation baseline собран

Дата: 2026-12-03

## Реализовано

- Virtual Timer2 system counter:
  - interrupt vector `TIMER2_OVF`, vector 11;
  - prescaler 128;
  - 10 ms tick через divider reload 5;
  - 16-bit system counter и `TimerContext` with atomic snapshot.
- Watchdog:
  - turn-off after reset;
  - 32 ms start configuration;
  - WDR reset API.
- ADC:
  - sequential channel cycle for MAP, voltage, coolant, TPS, ADD_I1, ADD_I2, knock;
  - ADC interrupt vector 24;
  - critical-section snapshot for main loop.
- CKPS baseline:
  - Timer1 input capture interrupt vector 12;
  - cog event counter;
  - EngineCore poll and stop timeout.
- Main loop:
  - watchdog reset;
  - cog polling;
  - rotation timeout state;
  - ADC snapshot read.

## Верификация

Команда `cargo build --release` прошла.

Проверенный ELF:

- text 698 bytes;
- data 8 bytes;
- bss 20 bytes;
- architecture `avr:51`;
- interrupt symbols:
  - `__vector_11`;
  - `__vector_12`;
  - `__vector_24`.

## Ограничения

- Capture/ADC регистры пока инициализированы напрямую, без полной `avr-hal`.
- Timer2 10 ms divider сохраняет исходную семантику C.
- Полный crankshaft algorithm, engine state machine и actuator timing ещё не
  перенесены.
