# agent_master_plan_010

Статус: CKPS tooth-latch/current-angle и C-derived dwell/spark scheduling
реализованы для стандартного колеса 60-2; outputs остаются отключёнными

Дата: 2026-12-04

## Выполнено

- Добавлены CKPS latch point в 66° до ВМТ, buffered advance angle и countdown
  текущего угла в той же fixed-point шкале, что и C (`ANGLE_MULTIPLIER = 32`).
- Перенесены планирование dwell с C-derived fixed-point delay/dead-time и
  планирование spark в пределах двух зубьев до заданного TDC cog.
- Восстановленные пропущенные зубья при стандартном 60-2 теперь проходят через
  tooth-processing путь до реального захвата. Для синтетических tooth callbacks
  события привязаны к оценённому Timer1 timestamp, а не к более позднему gap
  capture.
- Планируемые события проходят в существующую bounded Timer1 queue; overflow
  фиксируется fail-safe. Первое compare учитывает задержку main-loop.
- Добавлены host-тесты для gap recovery, synthetic timestamps, dwell/spark
  порядка и переполнения.

## Граница этапа

- Schedule требует явного TDC cog, канала, dwell и dead-time. В `main.rs`
  runtime-параметры пока не подключены, поэтому производственная конфигурация
  не вооружает этот planner по предположительным значениям.
- Физические ignition/injector outputs не подключались.
- Injector phase/delay planner и альтернативные CKP-варианты не входят в этот
  этап. Bounded planner накапливает до шести событий за gap recovery для
  стандартной схемы с двумя missing teeth; overflow запрещает дальнейшее
  планирование.

## Проверки

- `cargo fmt --all -- --check` — success.
- Host default features: `cargo test --lib --target x86_64-pc-windows-msvc` —
  18 passed.
- Host без default features: `cargo test --lib --no-default-features
  --target x86_64-pc-windows-msvc` — 17 passed.
- AVR-сборки с default features и без них — success.
- ELF default features: Timer1 vectors 12/13/14 проверены; no-default сборка
  оставляет COMPB weak default vector, как ожидается без `fuel_inject`.
- ELF sizes: default features — text 1636, data 52, bss 40 bytes; без default
  features — text 1592, data 52, bss 40 bytes.
