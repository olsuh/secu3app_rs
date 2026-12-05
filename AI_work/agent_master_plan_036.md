# План этапа 036

Статус: **драйвер одного выхода зажигания и политика разрешения**

Дата: 2026-12-05

## Причина

- Этап 035 дал только логические события `DwellStart`/`Spark`; выхода,
  который их применяет, не было.
- `hardware_bringup_plan.md` требует явный драйвер: `DwellStart` → высокий
  уровень, `Spark` → низкий, принудительный низкий при любой ошибке.
- Нужно было формализовать правило «выход разрешён только при
  синхронизации и отсутствии ошибок», не включая физический вывод
  автоматически.

## Выполнено

### `engine_core/output.rs`

- Трейт `IgnitionPin::set_level(high)` отделяет алгоритм от железа.
- `IgnitionOutput<P>`:
  - `new()` сразу выставляет неактивный уровень;
  - `set_enabled()` запрещает выход и немедленно выключает его;
  - `update_enable()` принимает полный набор условий;
  - `apply(DwellStart)` включает выход только при разрешении;
  - `apply(Spark)` всегда выключает;
  - `apply(InjectionStart)` не трогает выход зажигания;
  - `force_off()` принудительно выключает.
- `IgnitionEnableConditions` требует одновременно:
  `synchronized && !decoder_error && !schedule_failed &&
  !capture_overflow && !stopped`.
- `PortD4IgnitionPin` для AVR: PD4 (`IGN_OUT1`) настраивается как выход и
  сразу переводится в низкий уровень. Тип компилируется только для
  `target_arch = "avr"`.

### `engine_core/hall_ignition.rs`

- `HallIgnition<P>` объединяет `HallState` и `IgnitionOutput<P>`.
- `on_capture()` обрабатывает фронт и при ошибке декодера немедленно
  выключает выход.
- `set_enabled()` объединяет внешние условия с `decoder.error()`: ошибку
  трамблера нельзя замаскировать.
- `on_timer_event()` применяет событие, сработавшее по таймеру.
- `force_off()` доступен для остановки и fail-safe.

### Подключение в фасаде

- Модули `output` и `hall_ignition` добавлены в `engine_core/mod.rs` и
  повторно экспортируются: `IgnitionOutput`, `IgnitionPin`,
  `IgnitionEnableConditions`, `HallIgnition`, `PortD4IgnitionPin`.
- На хосте модули компилируются всегда, на AVR — с фичей `hall_sync`.
- Публичный путь `secu3app_core::engine_core::*` не изменился.

### Тесты

- Конструктор оставляет выход неактивным.
- `DwellStart` подавляется до разрешения.
- При разрешении `DwellStart` включает, `Spark` выключает.
- Инверсия активного уровня (`active_high = false`).
- Любое из условий ошибки выключает выход и запрещает повторное включение.
- `InjectionStart` не влияет на зажигание.
- Сквозной сценарий `HallIgnition`: фронт → события → накопление → искра.
- Ошибка декодера выключает выход и запрещает включение даже при
  `synchronized = true`.
- Остановка двигателя выключает выход.

## Граница этапа

- `main.rs` не создаёт `PortD4IgnitionPin` и не применяет события к PD4:
  физический выход по-прежнему не активируется автоматически.
- Захват Timer1 для `HALL_SYNC` (переключение ICES1, ISR, постановка
  событий) не подключён; это следующий этап.
- EEPROM/flash не читаются и не пишутся; runtime-параметры не загружаются.
- `PortD4IgnitionPin` проверен только сборкой AVR, не на реальной плате.

## Проверки

- `cargo test --lib --target x86_64-pc-windows-msvc` — 86 passed.
- `cargo test --lib --no-default-features --target x86_64-pc-windows-msvc` —
  76 passed.
- `cargo build-avr` — успешно.
- `cargo build-avr --no-default-features --features hall_sync` — успешно.
- `cargo fmt --all -- --check` — успешно.
- `git diff --check` — успешно.

## Следующая задача

Подключить `HallState` к захвату Timer1 (`ICES1` переключается на каждом
фронте), ставить `DwellStart`/`Spark` в очередь COMPA и в главном цикле
применять их к `PortD4IgnitionPin`. Активацию выхода сделать отдельной
явной возможностью стенда, чтобы обычная прошивка оставалась без
физического зажигания. Затем пройти шаги 0–4 из
`hardware_bringup_plan.md` со светодиодом вместо катушки.
