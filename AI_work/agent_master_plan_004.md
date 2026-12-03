# agent_master_plan_004

Статус: CKPS/engine state baseline перенесён

Дата: 2026-12-03

## Реализовано

- Типизированная конфигурация CKPS:
  - число зубьев;
  - число пропущенных зубьев;
  - стартовый пропуск зубьев;
  - factor missing-tooth threshold.
- CKPS state machine:
  - unsynchronized startup;
  - поиск синхронизации по периоду;
  - reset 360-degree cog;
  - gap detection;
  - stroke event;
  - synchronization error;
  - advance angle buffer;
  - ignition enable state.
- Engine state machine:
  - START -> IDLE по RPM и flood-clear permission;
  - IDLE -> WORK по throttle;
  - WORK -> IDLE при закрытом throttle.
- Timer1 capture интерпретируется как capture event и передаёт ICR1 в CKPS state.

## Ограничения следующего этапа

Полный C CKPS содержит dwell/compare scheduling, cylinder channels и injection
timing. Rust baseline пока переносит модель синхронизации и state transitions;
hardware compare queues остаются отдельной P1 задачей.
