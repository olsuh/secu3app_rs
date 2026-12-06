# agent_master_plan_000 — ROADMAP SECU-3 Firmware (C → Rust)

Статус: **живой документ**, а не журнал.
Это главный мастер план (версионируемый) перевода фьюрмвара **SECU-3** с языка C на Rust в директории
`C:\Git\Rust\secu3\secu3app_rs`.

## 1. Как читать
Приоритеты:

| метка | смысл |
|---|---|
| P0 | блокирует порт или может повредить мотор/процессор |
| P1 | необходимый baseline поведения и конфигурации |
| P2 | расширения и feature-перевод |
| P3 | оптимизация и улучшения после функционального parity |


## 2. Что это за проект

SECU-3 — engine control unit (ECU) firmware for ATMega1284 (AVR, F_CPU = 20 000 000 Hz).
Написан на C, содержит ~100 источников (`sources/*.c`), подключение к портам, ADC, Bluetooth,
CAN, UART и множество lookup-tables для цифровых сигналов.
Цель: перенести на язык Rust, соблюдая принцип Rust Zero Cost

Исходный GCC-сценарий собирает 60 модулей для AVR-GCC; ключевой цикл находится в
`C:\Git\Rust\secu3\secu3app\sources\secu3.c`. Профиль сборки использует
ATmega1284P, 20 МГц, 115200 baud и набор функций SECU-3T.

## 3. Архитектурные решения (ADR)

| № | Решение | Почему и что из этого следует |
|---|---|---|
| ADR-001 | Rust `no_std`, одно ядро, прерывания обрабатывают короткие критичные события | Совместимость с MCU и детерминированная модель времени |
| ADR-002 | Сохранить именованную модульную декомпозицию C перед переписыванием алгоритмов | Уменьшает риск пропуска веток и облегчает differential review |
| ADR-003 | Fixed-point и целочисленная арифметика там, где они есть в C | Избежать f32/f64 и preserve scaling |
| ADR-004 | Публичное состояние инкапсулировать в типах с явными пограничными атомарными snapshot | Исключить data races между ISR и main-loop |
| ADR-005 | Признаки сборки отражать Cargo feature-ами | Сохранить вариативность firmware и отсекать неиспользуемые modules |
| ADR-006 | Не переводить первые 125 строк или C-комментарии механически | Переносить алгоритмы с проверкой масштабов, состояния и interrupt semantics |


## 4. Текущее состояние

Последний этап: **041** (`agent_master_plan_041.md`). История — в
`agent_master_plan_0NN.md`, краткие итоги — в `Answer_0NN.md`.
Журнал этапа 005 не сохранился, есть только `Answer_005.md`.

### 4.1 Инфраструктура и сборка

- P0 toolchain baseline: nightly, `avr-none`, `-Zbuild-std=core`,
  `target-cpu=atmega1284p`, AVR-GCC 16.1.0.
- Host-тесты и AVR-сборки воспроизводимы; ELF `elf32-avr`, архитектура `avr:51`.
- Host: 100 тестов с default features, 90 без default features.
- CI `.github/workflows/ci.yml`: fmt, оба host-набора, AVR-сборка и
  стендовые AVR-сборки с `bench_hall`, `bench_ckps` и их комбинациями с
  `bench_debug_uart`.
- Неиспользуемые зависимости удалены; `Cargo.lock` сокращён на 185 строк.
- `main.rs` — минимальный no_std entry point без фиктивных модулей.

### 4.2 Ядро и планирование

- Timer2 10 ms, watchdog API, ADC snapshot, Timer1 capture FIFO.
- CKPS 60-2: sync, missing-tooth recovery, tooth-latch/current-angle,
  dwell/spark planning.
- HALL_SYNC (трамблер, N импульсов на 720°) и DWELL_CONTROL: измерение
  периода хода, выбор опорного/противоположного фронта, предсказание и
  логические события `DwellStart`/`Spark`.
- Драйвер одного выхода зажигания `IgnitionOutput` и политика
  `IgnitionEnableConditions`; `PortD4IgnitionPin` для AVR. Выход не
  активируется без явной синхронизации и разрешения.
- Стендовая возможность `bench_hall`: захват ICP1 для `HALL_SYNC`,
  переключение `ICES1`, COMPA и PD4 прямо в прерывании. Штатная сборка
  выход не активирует.
- Стендовая возможность `bench_ckps`: CKPS 60-2 → COMPA → PD4 через общий
  `bench_output`; разрешение выхода собирает
  `EngineCore::ignition_enable_conditions`. `bench_hall` и `bench_ckps`
  взаимоисключающие.
- При `fuel_inject` — фаза по каналам и COMPB-планирование впрыска.
- Engine state machine START/IDLE/WORK.
- Все планировщики работают в bounded-очередях; overflow фиксируется fail-safe.
- Штатные выходы зажигания и форсунок не подключены; PD4 доступен только в
  явных стендовых сборках `bench_hall` и `bench_ckps`.
- `EngineStateSnapshot` и `EngineFaults` собирают переносимый снимок
  состояния; `DebugFrame` кодирует его в кадр фиксированной длины с CRC-16.
- Стендовая возможность `bench_debug_uart`: USART0 TX (PD1/TXD), 115200 8N1,
  кадр раз в 100 мс через очередь и `USART0_UDRE` ISR. Штатная сборка USART0
  не инициализирует и PD1 не трогает.

### 4.3 Параметры и хранение

- CRC-16 `params_t`, карта `eeprom_data_t`, чтение EEPROM, ELPM/RAMPZ flash.
- Загрузка CKPS-подмножества, startup policy EEPROM/flash, jumper PC2.
- Параметры применяются атомарно; ошибки сохраняют прежнее состояние.
- Профиль HEAD-исходника вычислен: `sizeof(params_t)=568`, payload 566,
  CKPS 109…113, `param`=1. Дампы `Town_*` сняты другой версией: payload 576,
  CKPS 108…112; профиль передаётся явно, а не берётся из HEAD.
- Профиль v4.9 подтверждён историческим `tables.h` (`91569f4`): запись 1/576,
  поля 108…112, `ckps_mttf` отсутствует. `CkpsLegacyParameterProfile::TOWN_V49`
  задаёт порог 640 и `skip_teeth=5`; CRC пяти реальных дампов совпадает.
- Реальные offsets/адреса и вызов loader из `main.rs` не подключены.

### 4.4 Структура кода

- `engine_core/` разложен: `mod.rs` (фасад), `ckps.rs`, `hall.rs`,
  `hall_ignition.rs`, `output.rs`, `bench_output.rs`, `bench.rs` (только AVR +
  `bench_hall`), `bench_ckps.rs` (только AVR + `bench_ckps`),
  `bench_uart.rs` (только AVR + `bench_debug_uart`), `debug_transport.rs`
  (очередь и расписание кадров), `snapshot.rs`, `debug_frame.rs`,
  `parameters.rs`, `startup.rs`, `injection.rs`, `ignition.rs`, `tests.rs`;
  `testdata/` хранит первые 579 байт реальных дампов `Town_003`/`Town_0060`
  для host-тестов профиля v4.9.
- Отдельные модули: `timing.rs`, `parameter_store.rs`, `eeprom.rs`,
  `eeprom_layout.rs`, `flash.rs`, `jumper.rs`, `sensor_snapshot.rs`,
  `system_timer.rs`, `watchdog.rs`.
- `sensor_snapshot` работает через PAC-регистры ADC; сырые адреса не
  используются.


## 5. Очередь работ

| приоритет | задача | критерий готовности |
|---|---|---|
| P0 | Настроить и проверить Rust-toolchain/target для AVR | **Выполнено (002):** воспроизводимая AVR-сборка и `.elf` для ATmega1284P |
| P0 | Timer2/Watchdog/ADC/CKPS baseline | **Выполнено (003, 009, 034):** 10 ms Timer2, WDT API, ADC snapshot через PAC, Timer1 capture FIFO |
| P0 | Полный CKPS algorithm и engine state machine | **Выполнено для 60-2 (004, 010):** sync, recovered teeth, tooth-latch/angle, dwell/spark, START/IDLE/WORK; другие колёса — P2 |
| P1 | Host-тестирование | **Выполнено (005/006/035–041):** core library, `test = false` для binary; 100/90 тестов |
| P1 | CI и гигиена зависимостей | **Выполнено (034):** GitHub Actions fmt + host-тесты + AVR-сборка; неиспользуемые зависимости удалены |
| P0 | Virtual 10 ms system timer и watchdog API | **Выполнено (003)** |
| P0 | ADC и усреднение sensor values | **Частично (003):** sequential snapshot есть; scaled-значения и усреднение с C ещё не сверены |
| P0 | CKPS/cam synchronization | **Выполнено для 60-2 (004, 010) и HALL_SYNC-трамблера (035);** cam/N+1 — P2 |
| P0 | Engine state machine | **Выполнено (004)** |
| P1 | Timing, injection и dwell | **Частично (010, 011, 035–038):** планирование, `DWELL_CONTROL`, драйвер выхода, политика разрешения и стендовый PD4 есть; runtime-настройки и штатные выходы не подключены |
| P1 | EEPROM/flash параметры и таблицы | **Частично (013–034, 040):** CRC, layout, чтение, startup policy и атомарное применение есть; профиль v4.9 `TOWN_V49` подтверждён реальными дампами, но таблицы, запись и вызов из `main.rs` — нет |
| P1 | Отладочный вывод состояния | **Выполнено (039, 041):** `EngineStateSnapshot` и `DebugFrame` с CRC покрыты host-тестами; стендовая передача по USART0 (PD1/TXD) включается только `bench_debug_uart` |
| P1 | UART/protocol и suspended operations | **Частично (M001–M004):** отдельный `secu3man_rs` реализует подтверждённый протокол загрузчика `P/R/J/W/Y/Z/I/T`, профили ATmega644 (flash 64 КиБ, EEPROM 2 КиБ, 2 HEX-цифры) и ATmega1284P (128 КиБ, 4 КиБ, 3 цифры), проверку платформы по magic только чтением, CLI на 9600 бод и эмулятор; есть разбор `TOWN_V49` (CRC, CKPS, впрыск) по реальным дампам и безопасная запись только этой записи с `--yes`, `--backup` и проверкой всего EEPROM. Вход в загрузчик из прошивки и GUI — нет |
| P1 | Actuator control modules | Не начато |
| P2 | Diagnostics, OBD, LTFT и optional modules | Не начато |
| P2 | Differential verification и flash-image checks | Не начато |
| **P0** | **Первый сквозной срез на железе** | **Следующая задача:** стенд по `AI_work/hardware_bringup_plan.md` со сборками `bench_ckps`/`bench_hall` плюс `bench_debug_uart`: генератор → PD6, PD4 → светодиод, PD1 → USB-UART, замер фронтов/dwell/искры и разбор кадров. Загрузчик для прошивки — `secu3man_rs` (M001) |


## 6. Rust Zero Cost

Запрещённые шаблоны на первом этапе:

- heap allocation и динамические dispatch в interrupt/main hot paths;
- скрытая двойная или плавающая точность для fixed-point таблиц;
- копирование больших ECU structures из ISR;
- `unwrap`/`expect` в runtime cycle для чувствительной логики;
- безусловные feature-модули вне Cargo feature gates.

Разрешено: типизированные enum-состояния, const tables, small stack buffers,
`#[repr(C)]` только для wire/layout compatibility, и monomorphization.


## 7. Ограничения и риски

- `avr-hal 0.8` и установленный AVR Rust toolchain должны быть подтверждены под
  ATmega1284P; хостовая cargo-сборка не является hardware verification.
- C использует низкоуровневую I/O и 61 единицу прерываний/таймеров; дословная
  текстовая конвертация без проверки interrupt priorities будет небезопасна.
- EEPROM и таблицы занимают ограниченный flash/RAM; размер и `.eeprom` layout
  должны отслеживаться на каждом milestone.
- Исходный C содержит несколько взаимоисключающих алгоритмов CKP
  (2CH/HALL/N+1/CAM/ODD); их нужно закладывать как отдельные feature paths.
- Задача является большим переносом и требует поэтапной верификации вместо
  однократной замены всего кода.


## 8. Быстрая проверка

Для текущего этапа ожидается команда:

```powershell
Set-Location C:\Git\Rust\secu3\secu3app_rs
cargo build --release
cargo test --lib --target x86_64-pc-windows-msvc
cargo build-avr
```

`cargo build` и тесты используют host target. Для прошивки применяйте alias
`cargo build-avr`, который задаёт `avr-none` и `-Zbuild-std=core`.
Не запускайте голый `cargo build --target avr-none`: target не имеет готовой
`core` библиотеки и требует сборки sysroot из `rust-src`.

Результат AVR baseline: ELF `target\avr-none\release\secu3app_rs.elf`,
формат `elf32-avr`, архитектура `avr:51`.

Полная AVR-сборка должна добавить и проверить цель AVR, например
`rustup target add avr-unknown-gnu-atmega1284p` только после подтверждения
наличия поддерживаемого target в локальной toolchain.


## 9. Ссылки

- [Исходный главный loop](C:\Git\Rust\secu3\secu3app\sources\secu3.c)
- [GCC build profile](C:\Git\Rust\secu3\secu3app\Makefile_gcc)
- [Engine logic](C:\Git\Rust\secu3\secu3app\sources\eculogic.c)
- [Crankshaft algorithm](C:\Git\Rust\secu3\secu3app\sources\ckps.c)
- [Distributor/HALL_SYNC algorithm](C:\Git\Rust\secu3\secu3app\sources\hall.c)
- [ADC implementation](C:\Git\Rust\secu3\secu3app\sources\adc.c)
- [Virtual timers](C:\Git\Rust\secu3\secu3app\sources\vstimer.c)


