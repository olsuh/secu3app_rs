# agent_master_plan_001

Статус: завершён шаг первичного анализа и bootstrap

Дата: 2026-12-03

## Цель

Преобразовать заготовку Rust-проекта в воспроизводимый базовый firmware skeleton,
затем переносить исходные C-модули одним контролируемым слоем за раз.

## Результаты анализа C

1. Основной цикл находится в `C:\Git\Rust\secu3\secu3app\sources\secu3.c`
   и содержит watchdog-сбросы, управление rotation timeout, sampling, UART,
   state machine, actuators, stroke notification и обновление ignition/injection.
2. GCC-профиль собирает ATmega1284P с F_CPU 20 МГц, 115200 baud и набором
   SECU-3T feature macros. Профиль включает hall-independent и optional modules
   через compile-time define.
3. Критичные группы переноса:
   - `ckps*.c`, `camsens.c`, `hall.c` — синхронизация и interrupts;
   - `adc.c`, `measure.c`, `mathemat.c`, `funconv.c` — sensors и fixed-point;
   - `eculogic.c`, `ecudata.c`, `injector.c`, `knklogic.c` — engine logic;
   - `params.c`, `eeprom.c`, `tables.c`, `ecudata.c` — persistence/layout;
   - `uart.c`, `procuart.c`, `obd.c`, `bluetooth.c` — protocols;
   - `suspendop.c`, `ce_errors.c`, `diagnost.c`, `vstimer.c`, `wdt.c` — system services.
4. Основной архитектурный риск — непосредственное сравнение interrupt-изменяемого
   состояния в C и Rust. Для Rust нужен explicit snapshot/bounded atomic protocol.

## Решения

- Сохранить последовательность основного loop оригинала как спецификацию.
- Не переносить все 60 модулей одной большой заменой.
- Вводить модули в порядке:
  1. toolchain и build baseline;
  2. timer/watchdog and types;
  3. ADC/sensor snapshot;
  4. crank/cam synchronization;
  5. engine state machine;
  6. injection/ignition;
  7. EEPROM/tables/protocol;
  8. optional modules and differential verification.
- Cargo features должны соответствовать C compile-time options, а не только
  существующему текущему GCC-профилю.
- Каждое портирование сопровождается unit test либо reference-data test.

## Выполнено в данном шаге

- Разбор main loop и build profile.
- Заполнение разделов архитектуры, решений, очереди, рисков и проверок в
  `agent_master_plan_000.md`.
- Исправление dependency-имени/версии до доступного `avr-device = 0.9`.
- Удаление speculative `avr-hal` dependency: bootstrap оставлен на подтверждённом
  `avr-device = 0.9` до точного выбора поддерживаемого MCU HAL.
- Удаление фиктивных импортов и модулей из `src/main.rs`.
- Минимизация entry point до единственного no_std loop для будущего boot baseline.

## Следующая задача

P0: получить воспроизводимую AVR-сборку. Это включает локальный AVR Rust target,
`avr-hal` compatibility check и устранение manifest/API issues.

## Проверка шага

- `cargo check` завершился успешно для минимального no_std entry point.
- Реальный `.elf` для ATmega1284P пока не собран: локально установленный
  Rust toolchain не содержит AVR target.
- Зависимости приведены к доступным registry versions; MCU feature
  `atmega1284p` добавлен для `avr-device`.
