# План этапа 039

Статус: **переносимый снимок состояния и отладочный кадр с CRC**

Дата: 2026-12-05

## Причина

- Стендовые сборки `bench_ckps` и `bench_hall` уже управляют PD4, но
  наблюдать `cog`, `cog360`, `rpm`, `synchronized` и признаки отказов было
  нечем: `hardware_bringup_plan.md` прямо указывал, что отладочный вывод не
  реализован.
- Для следующего шага нужен стабильный формат, не привязанный к конкретному
  транспорту, и host-тесты, которые проверяют его без платы.
- Профиль EEPROM `Town_*` в этом этапе не трогался: исходников старой
  прошивки на диске нет, а точное смещение `ckps_mttf` в дампах не
  подтверждается. Строить этап на догадке нельзя.

## Выполнено

### Снимок состояния

- Новый `engine_core/snapshot.rs`:
  - `EngineFaults` — явные признаки переполнения захватов, переполнения
    очереди событий и остановки;
  - `EngineStateSnapshot` — режим, `cog`, `cog360`, `rpm`, синхронизация,
    угол, разрешение зажигания, ошибка декодера, отказ планировщика и
    переданные отказы;
  - `faulted()` и `output_allowed()` повторяют политику разрешения выхода.
- `EngineCore::snapshot(faults)` только читает поля и ничего не переключает.
  Флаги передаются явно, потому что на AVR они живут в статике прерываний, а
  на хосте очередей нет.

### Отладочный кадр

- Новый `engine_core/debug_frame.rs`:
  - `DebugFrame` фиксированной длины 20 байт;
  - magic `0x5A`, версия 1, режим, битовые флаги, `cog`, `cog360`, `rpm`,
    `advance_angle` и резерв;
  - CRC-16 тем же алгоритмом, что и записи параметров;
  - `decode` проверяет длину, magic, версию, неизвестные биты флагов и CRC.
- Кадр не привязан к транспорту: следующий этап сможет отправить
  `DebugFrame::as_bytes()` по UART или другому каналу.

### Публичный API

- В `engine_core/mod.rs` добавлены `pub mod snapshot`, `pub mod debug_frame`
  и реэкспорт `EngineFaults`, `EngineStateSnapshot`, `DebugFrame`,
  `DebugFrameError`, `DEBUG_FRAME_*`.
- Существующий путь `secu3app_core::engine_core::*` не менялся.

### Тесты

- `snapshot_reflects_engine_state_and_faults` — поля снимка и политика
  `output_allowed`.
- `debug_frame_round_trips_snapshot` — кодирование и разбор без потерь.
- `debug_frame_rejects_invalid_frames` — короткий кадр, неверные magic,
  версия, режим, неизвестные флаги и повреждённый CRC.
- Заодно убран предупреждение `unused import ANGLE_MULTIPLIER` в
  host-тестах без `fuel_inject`.

## Граница этапа

- Транспорт отладочного вывода (UART/пин) не подключён.
- Физические выходы не затрагиваются; штатная прошивка по-прежнему не
  активирует PD4.
- Снимок не заменяет `ignition_enable_conditions`: это отдельное
  представление для наблюдения.
- Реальная плата не использовалась.

## Проверки

- `cargo test --lib --target x86_64-pc-windows-msvc` — 93 passed.
- `cargo test --lib --no-default-features --target x86_64-pc-windows-msvc` —
  83 passed.
- `cargo test --lib --features bench_ckps --target x86_64-pc-windows-msvc` —
  93 passed.
- `cargo build-avr` — успешно.
- `cargo build-avr --no-default-features` — успешно.
- `cargo build-avr --no-default-features --features hall_sync` — успешно.
- `cargo build-avr --no-default-features --features bench_hall` — успешно.
- `cargo build-avr --no-default-features --features bench_ckps` — успешно.
- `cargo build-avr --features bench_ckps` — успешно.
- `cargo fmt --all -- --check` — успешно.
- `git diff --check` — успешно.

## Следующая задача

1. Подключить транспорт отладочного кадра: USART0 (PD1/TXD) в явной
   стендовой возможности или отдельный пин, не конфликтующий с PD4/PD6.
2. Вывести `DebugFrame` периодически и по событию синхронизации.
3. После этого — вернуться к профилю реального EEPROM, когда будет
   подтверждён `ckps_mttf` для дампов `Town_*`.
