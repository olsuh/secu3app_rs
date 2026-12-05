# План этапа 037

Статус: **стендовая активация HALL_SYNC на AVR: захват Timer1 и PD4**

Дата: 2026-12-05

## Причина

- Этап 035 дал расчёт задержек трамблера, этап 036 — драйвер выхода, но
  между ними не было связи с реальным Timer1.
- Для стенда нужно: фронт ICP1 → `HallState::on_edge` → события
  `DwellStart`/`Spark` → COMPA → PD4.
- Обычная прошивка не должна включать физический выход: активация должна
  быть явной и отдельной от штатной сборки.

## Выполнено

### Возможность `bench_hall`

- В `Cargo.toml` добавлена `bench_hall = ["hall_sync"]`.
- Модуль `engine_core/bench.rs` существует только для
  `target_arch = "avr"` и только с `bench_hall`.
- Штатная сборка `cargo build-avr` не содержит стендового захвата и не
  трогает PD4.

### Захват Timer1

- `bench::init(config, active_high)`:
  - создаёт `HallState` и `IgnitionOutput<PortD4IgnitionPin>`;
  - настраивает `TCCR1A = 0`, `TCCR1B` с шумоподавлением и делителем /64;
  - выставляет `ICES1` по `config.reference_edge` (для падающего — 0);
  - очищает `ICF1` и включает `ICIE1`.
- `TIMER1_CAPT` в стендовой сборке:
  - читает `ICR1`;
  - определяет фронт по текущему `ICES1`;
  - переключает `ICES1` на противоположный;
  - вызывает `HallState::on_edge`;
  - ставит `DwellStart`/`Spark` в очередь COMPA через
    `timing::enqueue_ignition`.
- При ошибке декодера новые события не ставятся, а уже запланированные
  снимаются (`timing::clear_scheduled`), чтобы запоздавший `DwellStart` не
  поднял PD4. То же делает переполнение очереди: PD4 выключается, очередь
  очищается.

### Выход в COMPA ISR

- В стендовой сборке `TIMER1_COMPA` применяет сработавшее событие к PD4
  прямо в прерывании, а не через главный цикл. Так дрожание не зависит от
  `poll_*` и ADC.
- Очередь `DISPATCHED` в этом режиме не используется, поэтому она не
  переполняется.
- `bench::apply` берёт `IgnitionOutput` из статика и применяет
  `DwellStart`/`Spark`.

### Политика разрешения и остановка

- `bench::update_enable(stopped)` объединяет:
  - `HallState::synchronized()` (период измерен, ошибки нет);
  - `decoder_error`;
  - `schedule_failed` (не удалось поставить событие);
  - `stopped` (таймаут вращения).
- `HallState::synchronized()` добавлен в `hall.rs`: после первого фронта
  периода ещё нет (`0xFFFF`), поэтому синхронизация появляется со второго
  опорного фронта.
- `HallEdge::from_rising_capture` и `next_capture_rising` описывают связь
  фронта с `ICES1` и покрыты host-тестами.
- Главный цикл сбрасывает `rotation_timeout` по каждому фронту; при
  остановке вызывает `bench::force_off()`.

### Главный цикл

- `main.rs` при `bench_hall`:
  - инициализирует стендовый конфиг 4-цилиндрового трамблера;
  - не вызывает `init_ckps_capture()`;
  - обновляет разрешение выхода и таймаут вращения.
- Штатная ветка `main.rs` не изменилась: CKPS 60-2 и отсутствие
  физического зажигания.

### CI

- В `.github/workflows/ci.yml` добавлена сборка
  `--no-default-features --features avr-firmware,bench_hall`.

## Граница этапа

- Стендовый конфиг (`4 цилиндра`, окно 0, 60° BTDC, dwell 937, dead time
  156) — демонстрационный, а не калибровка двигателя. Runtime-параметры
  EEPROM не загружаются.
- Проверен только PD4 и только один канал; катушка, форсунки, окно
  детонации, MAP и стробоскоп не подключены.
- `HallState` после ошибки остаётся в fail-safe до сброса/перезапуска.
- Реальная плата и генератор не использовались: проверка только сборкой
  AVR и host-тестами.

## Проверки

- `cargo test --lib --target x86_64-pc-windows-msvc` — 88 passed.
- `cargo test --lib --no-default-features --target x86_64-pc-windows-msvc` —
  78 passed.
- `cargo build-avr` — успешно.
- `cargo build-avr --no-default-features` — успешно.
- `cargo build-avr --no-default-features --features hall_sync` — успешно.
- `cargo build-avr --no-default-features --features bench_hall` — успешно,
  без предупреждений.
- `cargo build-avr --features bench_hall` — успешно.
- `cargo fmt --all -- --check` — успешно.
- `git diff --check` — успешно.

## Следующая задача

Стенд по `AI_work/hardware_bringup_plan.md`: генератор 4 импульса на 720°,
PD4 → светодиод с резистором, логический анализатор. Проверить фронты,
период, dwell и искру при нескольких RPM. После этого — профиль реального
EEPROM и отладочный вывод состояния.
