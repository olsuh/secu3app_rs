# План этапа 040

Статус: **проверенный профиль параметров SECU-3 v4.9 для дампов `Town_*`**

Дата: 2026-12-05

## Причина

- Дампы `Town_*` сняты прошивкой **SECU-3 v4.9** (`Build [Jan 17 2022]`), а не
  текущим HEAD. Layout `params_t` в HEAD другой, поэтому смещения из HEAD к
  этим дампам применять нельзя.
- Раньше профиль откладывался: не было подтверждённого смещения `ckps_mttf`, а
  строить этап на догадке запрещено.
- Теперь исторический исходник найден: `sources/tables.h` коммита `91569f4`
  (2022-01-03) соответствует периоду сборки v4.9. По нему вычислен layout
  `params_t`: запись 578 байт, payload 576, CKPS-поля в payload 108…112.
  В v4.9 поля `ckps_mttf` ещё нет.
- CRC реальных дампов `Town_003`, `Town_004`, `Town_005`, `Town_0060`,
  `Town_0070` совпадает с сохранённым CRC по адресу 577–578. Значения
  CKPS-полей в них ожидаемые.

## Выполнено

### Legacy-смещения и профиль

- Новый `CkpsParameterOffsetsV49` — смещения CKPS-полей в `params_t` v4.9:
  `cogs_btdc=108`, `ignit_cogs=109`, `engine_cyl=110`, `cogs_num=111`,
  `miss_num=112` (в payload без CRC). При `fuel_inject` добавлены
  `inj_timing=271`, `inj_timing_crk=281`, `inj_anglespec=321`,
  `inj_config=231`.
- Новый `CkpsLegacyParameterProfile`: запись EEPROM (`offset=1`,
  `payload_size=576`), legacy-смещения, Q8-множитель порога пропуска и
  начальный `skip_teeth`.
- Константа `CkpsLegacyParameterProfile::TOWN_V49` описывает дампы `Town_*`:
  `missing_threshold_factor=640` (2,5 периода для 60-2 по формуле исходного C
  `(miss_num + 0.5) * p`) и `skip_teeth=5` (значение по умолчанию v4.9 из
  `sources/tables.c`).
- `CkpsLegacyParameterProfile::decode` и `::load` читают запись через
  назначенный reader, проверяют trailing CRC и декодируют только CKPS-поля.
  Настройки не применяются к движку.

### Декодирование без `ckps_mttf`

- `CkpsParameterSettings::decode` по-прежнему читает `ckps_mttf` по
  `CkpsParameterOffsets.mttf` для профилей, где поле есть.
- Общая часть вынесена в `decode_fields(..., missing_threshold_factor)`:
  legacy-профиль передаёт порог явно, поэтому отсутствующее поле не читается.
- `map_parameter_load_error` убирает дублирование преобразования ошибок между
  `CkpsParameterSettings::load` и legacy-профилем.

### Публичный API

- В `engine_core/mod.rs` реэкспортированы `CkpsLegacyParameterProfile` и
  `CkpsParameterOffsetsV49`. Путь `secu3app_core::engine_core::*` не менялся.

### Тесты и фикстуры

- Добавлены `src/engine_core/testdata/town_003_params.bin` и
  `town_0060_params.bin` — первые 579 байт реальных дампов (неиспользуемый
  байт 0 + запись `params_t`). Абсолютные пути в тестах не используются, в
  репозиторий не попали таблицы топлива и остальной EEPROM.
- `town_v49_profile_decodes_real_60_2_dump` — CRC и все CKPS-поля `Town_003`,
  включая `60/2/4`, `cogs_btdc=20`, `ignit_cogs=10` и инжекторные поля.
- `town_v49_profile_decodes_real_distributor_dump_and_rejects_it_as_ckps` —
  `Town_0060` декодируется как `4/0/4`, но `ckps_config()` возвращает
  `UnsupportedWheelGeometry`: это трамблер, а не колесо 60-2.
- `town_v49_profile_rejects_corrupted_dump_crc` — повреждённый payload не
  проходит CRC и не маскируется.

## Граница этапа

- Профиль не активируется в `main.rs`: EEPROM по-прежнему не читается штатной
  прошивкой, физические выходы не включаются.
- `TOWN_V49` описывает только v4.9. Для HEAD-профиля остаётся отдельный
  `CkpsParameterOffsets` с полем `mttf`.
- Профиль для 4-зубого трамблера (`Town_0060`) пока не превращается в
  `hall_sync`-конфигурацию: это отдельная задача согласования `HALL_SYNC`.
- Реальная плата не использовалась.

## Проверки

- `cargo test --lib --target x86_64-pc-windows-msvc` — 96 passed.
- `cargo test --lib --no-default-features --target x86_64-pc-windows-msvc` —
  86 passed.
- `cargo build-avr` — успешно.
- `cargo build-avr --no-default-features` — успешно.
- `cargo build-avr --no-default-features --features hall_sync` — успешно.
- `cargo build-avr --no-default-features --features bench_hall` — успешно.
- `cargo build-avr --no-default-features --features bench_ckps` — успешно.
- `cargo build-avr --features bench_ckps` — успешно.
- `cargo fmt --all -- --check` — успешно.
- `git diff --check` — успешно.

## Следующая задача

1. Подключить транспорт отладочного кадра (`DebugFrame`) — USART0 (PD1/TXD) в
   явной стендовой возможности или отдельный пин, не конфликтующий с PD4/PD6.
2. После этого — использовать `TOWN_V49` в стендовом чтении реального EEPROM с
   явным подтверждением перед применением.
3. Отдельно согласовать профиль трамблера `Town_0060` с `HALL_SYNC`.
