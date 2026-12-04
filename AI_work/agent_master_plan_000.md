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


## 4. Что уже сделано

- Создан мастер-план и зафиксировано текущее состояние репозитория.
- Cargo-проект содержит цель ATmega1284P и feature-наборы.
- Проанализирован главный loop оригинала: watchdog, cog/rotation timeout, sampling,
  suspended operations, engine state machine, actuators, stroke events и timing update.
- Найдена блокирующая ошибка манифеста: в `Cargo.toml` была указана недоступная
  версия `avr-device = 0.10`; установлена совместимая версия `0.9`.
- В открытом registry не найден пакет `avr-hal`; на bootstrap-этапе dependency
  временно ограничена подтверждённым `avr-device = 0.9`, без speculative HAL API.
- Хостовая smoke-проверка `cargo check` проходит с feature `atmega1284p`;
  реальная AVR link/build verification ещё не выполнена.
- P0 toolchain baseline выполнен: nightly использует `avr-none`,
  `-Zbuild-std=core`, `target-cpu=atmega1284p` и AVR-GCC 16.1.0.
- Исходный Rust `main.rs` сведён к минимальному no_std entry point без фиктивных
  модулей, чтобы заготовка не скрывала незавершённый перенос.
- Для стандартного CKPS 60-2 добавлены фиксация угла и отсчёт текущего угла,
  а также расчёт накопления катушки и искры по алгоритму C. Физические выходы
  остаются отключёнными; параметры ВМТ и накопления катушки не загружаются.
- При возможности `fuel_inject` добавлены расчёт фазы по каналам и планирование
  начала импульса через Timer1 COMPB. Физические выходы форсунок отключены,
  параметры впрыска пока не загружаются.
- Добавлена проверяемая модель параметров CKPS/впрыска, соответствующая
  используемым полям C `params_t`; преобразование не подключает EEPROM,
  не задаёт калибровки и не активирует расписания автоматически.
- Перенесён CRC-16 `params_t` и проверка записи, завершающейся `uint16_t crc`.
  Аппаратный EEPROM I/O и полный layout параметров не подключены.
- Добавлен расчёт карты полей `eeprom_data_t` для размеров, явно полученных из
  конкретного C-профиля; аппаратный доступ и подтверждённые размеры SECU-3 не
  подключены.
- Добавлено чтение байтов EEPROM ATmega1284P через `EEAR`/`EECR`/`EEDR`.
  Запись, загрузка параметров и применение к CKPS пока не подключены.
- Добавлен loader записи `params_t`: читатель байтов привязан к известному
  смещению и размеру полезной части, затем завершающий CRC проверяется явно;
  fallback из flash и применение к runtime пока не реализованы.
- Добавлен декодер CKPS-подмножества payload: смещения передаются явно для
  сверенного C-профиля, поле читается с точным размером и little-endian;
  настройки пока не применяются к runtime.
- Добавлен атомарный application-метод CKPS-настроек: invalid config сохраняет
  предыдущее состояние, а success сбрасывает sync, counters и schedules.
  Автоприменение из EEPROM и `main.rs` не добавлено.
- Добавлены декодирование и хранение `ckps_ignit_cogs` как длительности
  импульса зажигания в зубьях. Реальный dwell/output и offset целевого C build
  не фиксируются догадками.
- Добавлены типизированные режимы `inj_config[2]` и проверка числа впрысков;
  physical injector/mask и runtime-применение не подключены.
- Добавлен атомарный `CkpsScheduleApplication`: geometry, dwell, tooth period,
  ignition channel и injection schedule валидируются до mutation;
  EEPROM/`main.rs` и физические выходы остаются отключёнными.
- Добавлен pipeline `CkpsParameterSettings::load`: reader, CRC и decode
  объединены с typed errors; exact C layout и runtime-применение не включены.
- Добавлен `EngineCore::load_ckps_parameters`: successful load/decode атомарно
  применяет CKPS geometry, а load/CRC/decode/parameter errors сохраняют
  предыдущее состояние. Автозапуск и fallback не подключены.
- Добавлена модель EEPROM→flash reserve fallback для параметров:
  valid EEPROM выбирается без чтения reserve, CRC mismatch запускает
  проверку flash, read errors не маскируются. Аппаратный flash/EEPROM I/O
  и startup selection не активированы.
- Добавлен AVR `ELPM/RAMPZ` reader флеша по явному byte-адресу и границам
  128 КБ; конкретный адрес reserve `fw_data.def_param` и startup не подключены.
- Добавлен `EngineCore::load_startup_ckps_parameters`: EEPROM→flash reserve,
  CRC, CKPS decode и atomic geometry application объединены в явном config;
  реальные offsets/addresses и вызов из `main.rs` не подставляются.
- Добавлена startup policy: EEPROM-only, flash reserve-only и EEPROM→flash;
  policies проходят host/AVR verification без real jumper/I/O integration.
- Добавлен opt-in feature `ckps_startup_load` и diagnostic status в `EngineCore`;
  `main.rs` устанавливает только PolicyReady marker, реальное чтение не выполняется.
  - Добавлено чтение триады PC2 jumper с majority gate и policy mapping;
    под feature marker записывается в EngineCore, EEPROM/flash I/O не запускается.
  - Добавлен неприкладной `CkpsStartupPolicySnapshot` в EngineCore;
    `PolicyReady` сохраняет policy, `Applied/Failed` очищают snapshot.
  - Добавлен однократный `take_ckps_startup_policy` и проверка совпадения
    snapshot с явной load policy; повторный consumer не получает stale snapshot.


## 5. Очередь работ

| приоритет | задача | критерий готовности |
|---|---|---|
| P0 | Настроить и проверить Rust-toolchain/target для AVR | **Выполнено:** есть воспроизводимая `cargo build --release` и `.elf` для ATmega1284P |
| P0 | Реализовать Timer2/Watchdog/ADC/CKPS baseline | **Выполнено частично:** 10 ms Timer2, WDT API, sequential ADC snapshot и Timer1 capture FIFO с C-совместимой настройкой таймера собраны в ELF; полный CKPS state/angle algorithm остаётся в работе |
| P0 | Перенести полный CKPS algorithm и engine state machine | **Выполнено для стандартного CKPS 60-2:** sync/missing-tooth state, recovered teeth, tooth-latch/current-angle, planned dwell/spark и START/IDLE/WORK transitions; другие CKP-варианты остаются отдельной работой |
| P1 | Исправить host тестирование | **Выполнено:** добавлена core library и отключён test harness binary; 3 unit-теста проходят на Windows |
| P0 | Реализовать virtual 10 ms system timer и watchdog API | Main loop может безопасно выполняться по исходной семантике |
| P0 | Реализовать ADC и усреднение sensor values | Измерения возвращают ожидаемые scaled значения с snapshot для ISR |
| P0 | Перенести CKPS/cam synchronization | Есть unit-тесты порогов зубьев и обработка cog/stroke |
| P0 | Перенести engine state machine в Rust | START/IDLE/WORK получает те же границы и corrections |
| P1 | Перенести timing, injection и dwell | **В работе:** планирование COMPA/COMPB и валидируемое преобразование подмножества C-параметров реализованы; загрузка EEPROM/runtime-настроек и физические выходы не подключены |
| P1 | Перенести EEPROM/flash параметры и таблицы | **В работе:** CRC, карта `eeprom_data_t` и чтение byte/region EEPROM реализованы; точные C-размеры, загрузка параметров, таблицы и запись ещё не подключены |
| P1 | Перенести UART/protocol и suspended operations | Round-trip protocol тесты и no panic in hot paths |
| P1 | Перенести actuator control modules | Все feature gates соответствуют Makefile/PIN config |
| P2 | Перенести diagnostics, OBD, LTFT и optional modules | Feature сборки и README-инструкции готовы |
| P2 | Differential verification и flash-image checks | Отчёт показывает parity по алгоритмам и размеру бинарника |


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
- [ADC implementation](C:\Git\Rust\secu3\secu3app\sources\adc.c)
- [Virtual timers](C:\Git\Rust\secu3\secu3app\sources\vstimer.c)


