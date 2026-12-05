# Answer_038

Дата: 2026-12-05

Добавлена явная стендовая возможность `bench_ckps`: срез CKPS 60-2 → одно
событие зажигания → PD4. Штатная прошивка по-прежнему не активирует выход.
`bench_hall` и `bench_ckps` взаимоисключающие (общий PD4), это проверяется
`compile_error!` в `lib.rs`.

Новый `engine_core/bench_output.rs` хранит единственный
`IgnitionOutput<PortD4IgnitionPin>` и применяет события прямо из COMPA ISR.
`engine_core/bench.rs` переведён на этот общий драйвер.

Новый `engine_core/bench_ckps.rs` даёт `init`, `update_enable`, `apply`,
`force_off`. `TIMER1_COMPA` применяет `DwellStart`/`Spark` к PD4 в прерывании
для любой стендовой сборки. При остановке очередь событий снимается, чтобы
запоздавший `DwellStart` не поднял выход.

Добавлен `EngineCore::ignition_enable_conditions(capture_overflow, stopped)`:
он собирает синхронизацию, ошибку декодера, отказ планировщика,
переполнение захватов и остановку в `IgnitionEnableConditions`. Выход
разрешён только при синхронизации и отсутствии всех отказов.

`main.rs` при `bench_ckps` инициализирует штатный захват CKPS и PD4 до
включения прерываний, настраивает демонстрационное расписание (60-2, ВМТ на
20-м зубе, один канал, dwell 937, dead time 156), сбрасывает таймаут
вращения по захватам и выключает выход при остановке. Штатная ветка не
изменилась.

В CI добавлена AVR-сборка с `bench_ckps`.

Проверки: 90/80 host-тестов, AVR-сборки default, no-default, `hall_sync`,
`bench_hall` и `bench_ckps` (с default features и без), `cargo fmt --check`,
`git diff --check`. Демонстрационное расписание — не калибровка двигателя;
реальная плата не использовалась.
