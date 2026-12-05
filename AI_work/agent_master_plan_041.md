# План этапа 041

Статус: **стендовая передача `DebugFrame` по USART0 (PD1/TXD)**

Дата: 2026-12-06

## Причина

- Этап 039 подготовил `EngineStateSnapshot` и `DebugFrame` с CRC, но кадр
  никуда не передавался: на стенде оставался только логический анализатор и
  PD4.
- Условие этапа — не занимать PD4 и PD6, которые уже используются стендовыми
  `bench_hall`/`bench_ckps` (PD4 — выход зажигания, PD6/ICP1 — вход CKPS).
- Нельзя активировать передачу в штатной прошивке: любая инициализация USART0
  и уровня на PD1 должна быть явной стендовой возможностью.

## Решение

### Транспортно-независимый слой

- Новый `engine_core/debug_transport.rs` содержит:
  - `DebugFrameQueue<N>` — кольцевая очередь байт с постановкой только целого
    кадра. Если свободного места меньше 20 байт, кадр не пишется вовсе, поэтому
    приёмник никогда не получает половину кадра.
  - `DebugFrameScheduler` — период `DEBUG_FRAME_PERIOD_TICKS = 10` тиков
    системного таймера (100 мс). Сравнение через `wrapping_sub` и половину
    диапазона корректно переживает переполнение 16-битного счётчика.
  - `DEBUG_TX_CAPACITY = 64` — три полных кадра плюс резерв 4 байта.
- Модуль компилируется на хосте всегда и покрыт тестами; на AVR — только при
  `bench_debug_uart`, поэтому штатный бинарник не тянет лишний код.

### AVR-драйвер USART0

- Новый `engine_core/bench_uart.rs` существует только на AVR и только при
  `bench_debug_uart`.
- USART0 настраивается только на передачу: `TXEN0`, 8N1 (`UCSZ01|UCSZ00`),
  `U2X` и `UBRR=21` — 115200 бод при 20 МГц (та же формула и то же значение,
  что в `sources/uart.c`, ошибка около −1,4 %). Приёмник не включается, PD0 не
  используется.
- `poll(snapshot)` вызывается из главного цикла. Раз в 100 мс кадр кодируется
  и целиком копируется в очередь. Байты выдвигает `USART0_UDRE` ISR: главный
  цикл не блокируется на ~1,7 мс передачи кадра.
- Постановка кадра и разрешение `UDRIE` выполняются в одной критической
  секции, извлечение байта и выключение `UDRIE` — тоже. Иначе ISR мог
  опустошить очередь и выключить прерывание между этими действиями, и только
  что поставленный кадр ждал бы следующего периода.

### Интеграция

- `main.rs` вызывает `bench_uart::init()` до глобального включения прерываний
  и `bench_uart::poll(&engine.snapshot(faults))` в конце итерации главного
  цикла.
- Флаги отказов для снимка берутся из уже существующих методов
  (`capture_overflowed`, `timed_event_overflowed`) и из `stopped`, который
  вычисляется один раз до `engine_stopped()`. Поведение стендовых веток
  `bench_hall`/`bench_ckps` не изменилось.
- Новых физических выходов нет: PD1 в штатной сборке не инициализируется,
  запись в EEPROM/flash и автозагрузка параметров не появляются.

### Совместимость распиновки

- PD4 — выход зажигания `bench_hall`/`bench_ckps`, не затрагивается.
- PD6/ICP1 — вход CKPS, не затрагивается.
- PD1/TXD — только передача, поэтому не конфликтует со стендовыми входами и
  выходами. `bench_debug_uart` комбинируется и с `bench_hall`, и с
  `bench_ckps`; `bench_hall` и `bench_ckps` по-прежнему взаимоисключающие.

## Тесты

- `debug_frame_queue_preserves_frame_order` — два кадра выходят в порядке
  постановки, очередь затем пуста.
- `debug_frame_queue_never_stores_partial_frame` — четвёртый кадр при
  заполненной очереди отклоняется, ранее записанный кадр не повреждён; после
  освобождения места кадр снова принимается.
- `debug_frame_scheduler_respects_period_and_wraparound` — период 10 тиков,
  отсутствие повторной отправки на том же тике и переход через переполнение
  счётчика.
- `debug_frame_queue_delivers_decodable_frame` — кадр, прошедший очередь
  байт-в-байт, декодируется `DebugFrame::decode` в исходный снимок с флагами
  отказов.

## Граница этапа

- Передача включается только `bench_debug_uart`; штатная сборка USART0 не
  инициализирует.
- Приём команд, протокол параметров и загрузчик не реализуются: это следующие
  задачи.
- Реальная плата не использовалась.

## Проверки

- `cargo test --lib --target x86_64-pc-windows-msvc` — 100 passed.
- `cargo test --lib --no-default-features --target x86_64-pc-windows-msvc` —
  90 passed.
- `cargo build-avr` — успешно.
- `cargo build-avr --no-default-features` — успешно.
- `cargo build-avr --no-default-features --features hall_sync` — успешно.
- `cargo build-avr --no-default-features --features bench_hall` — успешно.
- `cargo build-avr --no-default-features --features bench_ckps` — успешно.
- `cargo build-avr --no-default-features --features bench_debug_uart` —
  успешно.
- `cargo build-avr --no-default-features --features bench_hall,bench_debug_uart`
  — успешно.
- `cargo build-avr --no-default-features --features bench_ckps,bench_debug_uart`
  — успешно.
- `cargo build-avr --features bench_ckps,bench_debug_uart` — успешно.
- `cargo fmt --all -- --check` — успешно.
- `git diff --check` — успешно.

## Следующая задача

1. Первый сквозной стенд по `AI_work/hardware_bringup_plan.md`: 60-2 → PD6,
   PD1 → USB-UART 115200, разбор кадров и сверка `cog360`/RPM с генератором.
2. Затем начать `secu3man_rs`: bootloader-протокол `!P/!R/!E/!W/!S/!X`,
   CLI только чтение по умолчанию, запись — явными флагами с проверкой.
3. После загрузчика — протокол параметров и `TOWN_V49`, GUI последним.
