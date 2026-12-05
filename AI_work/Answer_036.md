# Answer_036

Дата: 2026-12-05

Добавлен `engine_core/output.rs`: драйвер одного выхода зажигания с трейтом
`IgnitionPin`, `IgnitionOutput` и политикой `IgnitionEnableConditions`.
Выход разрешён только при `synchronized && !decoder_error &&
!schedule_failed && !capture_overflow && !stopped`. `DwellStart` включает
выход только при разрешении, `Spark` и любая ошибка всегда выключают.
Для AVR добавлен `PortD4IgnitionPin` (PD4, `IGN_OUT1`), который при
инициализации сразу выставляет низкий уровень.

Добавлен `engine_core/hall_ignition.rs`: `HallIgnition` связывает `HallState`
и `IgnitionOutput`. Ошибка декодера немедленно выключает выход и не может
быть замаскирована внешним `synchronized = true`.

Модули подключены в `engine_core/mod.rs` и повторно экспортированы. На хосте
они компилируются всегда, на AVR — с фичей `hall_sync`. Публичный путь
`engine_core::*` не изменился.

`main.rs` не активирует PD4: физический выход по-прежнему не включается
автоматически, захват Timer1 для `HALL_SYNC` — следующий этап.

Тесты: подавление до разрешения, включение/выключение, инверсия уровня,
все условия ошибки, `InjectionStart`, сквозной сценарий `HallIgnition`,
ошибка декодера и остановка — всего 11 новых тестов.

Проверки: 86/76 host-тестов, AVR-сборка с default features и с
`hall_sync`, `cargo fmt --check`, `git diff --check`.
