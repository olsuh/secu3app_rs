# План этапа 038

Статус: **сквозной стендовый срез CKPS 60-2 → PD4**

Дата: 2026-12-05

## Причина

- `bench_hall` (этап 037) подключил к PD4 только трамблер. Основной срез
  `hardware_bringup_plan.md` — это CKPS 60-2 → синхронизация → одно событие
  зажигания → один вывод.
- Захват CKPS, декодер и планировщик уже были, но сработавшие события
  никто не применял к физическому выводу.
- Требовалась явная стендовая возможность, не меняющая штатную прошивку.

## Выполнено

### Возможность `bench_ckps`

- В `Cargo.toml` добавлена `bench_ckps = []`.
- `bench_hall` и `bench_ckps` взаимоисключающие: в `lib.rs` стоит
  `compile_error!`, потому что обе управляют одним PD4.
- Штатная сборка `cargo build-avr` не содержит стендового выхода.

### Общий драйвер PD4

- Новый `engine_core/bench_output.rs` хранит единственный
  `IgnitionOutput<PortD4IgnitionPin>`.
- `init`, `update_enable`, `apply`, `force_off` работают через `free`.
- Модуль компилируется только на AVR и только при одной из стендовых
  возможностей.
- `bench.rs` переведён на общий драйвер; поведение трамблера не изменилось.

### Стендовый срез CKPS

- Новый `engine_core/bench_ckps.rs`: `init`, `update_enable`, `apply`,
  `force_off`.
- `TIMER1_COMPA` теперь применяет событие к PD4 прямо в прерывании для любой
  стендовой возможности, поэтому dwell/spark не зависят от главного цикла.
- `bench_ckps::force_off` снимает очередь `timing::clear_scheduled`, чтобы
  запоздавшее событие не подняло PD4 после остановки.

### Политика разрешения

- Добавлен `EngineCore::ignition_enable_conditions(capture_overflow, stopped)`:
  собирает `synchronized`, `decoder_error`, `schedule_failed`,
  `capture_overflow` и `stopped` в `IgnitionEnableConditions`.
- Метод ничего не переключает и доступен на хосте для тестов; на AVR
  компилируется при `hall_sync` или `bench_ckps`.
- Выход разрешён только при синхронизации и отсутствии всех отказов.

### Главный цикл

- `main.rs` при `bench_ckps`:
  - вызывает `init_ckps_capture()` и создаёт драйвер PD4 до включения
    прерываний;
  - настраивает демонстрационное расписание: 60-2, ВМТ на 20-м зубе, один
    канал, dwell 937, dead time 156 тактов;
  - сбрасывает таймаут вращения по каждому обработанному захвату;
  - обновляет разрешение выхода через `ignition_enable_conditions`;
  - при остановке вызывает `force_off` и `engine_stopped`.
- Штатная ветка `main.rs` не изменилась.

### CI

- В `.github/workflows/ci.yml` добавлена AVR-сборка
  `--no-default-features --features avr-firmware,bench_ckps`.

## Граница этапа

- Демонстрационное расписание — не калибровка двигателя: параметры EEPROM
  не загружаются, таблицы УОЗ и накопления не подключены.
- Проверен только PD4 и только один канал; катушка, форсунки, окно
  детонации, MAP и стrobоскоп не подключены.
- `bench_ckps` использует штатный CKPS-захват по переднему фронту; режимы
  N+1, CAM и 2CH не затронуты.
- Реальная плата и генератор не использовались: проверка только host-тестами
  и сборкой AVR.
- Отладочный вывод `cog`, `cog360`, `rpm`, `synchronized` ещё не реализован.

## Проверки

- `cargo test --lib --target x86_64-pc-windows-msvc` — 90 passed.
- `cargo test --lib --no-default-features --target x86_64-pc-windows-msvc` —
  80 passed.
- `cargo build-avr` — успешно.
- `cargo build-avr --no-default-features` — успешно.
- `cargo build-avr --no-default-features --features hall_sync` — успешно.
- `cargo build-avr --no-default-features --features bench_hall` — успешно.
- `cargo build-avr --features bench_hall` — успешно.
- `cargo build-avr --no-default-features --features bench_ckps` — успешно,
  без предупреждений.
- `cargo build-avr --features bench_ckps` — успешно.
- `cargo fmt --all -- --check` — успешно.
- `git diff --check` — успешно.

## Следующая задача

Выполнить стенд по `AI_work/hardware_bringup_plan.md`:

1. `bench_ckps`: 60-2 на PD6, PD4 → светодиод, логический анализатор.
2. Проверить синхронизацию, dwell и положение искры при нескольких RPM.
3. Проверить fail-safe: потеря сигнала, переполнение очереди, сброс платы.
4. После этого — профиль реального EEPROM (`Town_*`, payload 576) и
   отладочный вывод состояния.
