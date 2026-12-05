# Answer_040

Дата: 2026-12-05

Добавлен проверенный профиль параметров реальной прошивки **SECU-3 v4.9** для
дампов `Town_*`.

Layout снят с исторического `sources/tables.h` коммита `91569f4` (2022-01-03):
запись `params_t` начинается с EEPROM-адреса 1, payload 576 байт, CKPS-поля
лежат в payload по смещениям `cogs_btdc=108`, `ignit_cogs=109`,
`engine_cyl=110`, `cogs_num=111`, `miss_num=112`. Поля `ckps_mttf` в v4.9 нет,
поэтому порог пропуска задаётся формулой исходного C и для 60-2 равен Q8 `640`.

Новые типы: `CkpsParameterOffsetsV49` и `CkpsLegacyParameterProfile` с
константой `TOWN_V49` (запись 1/576, `skip_teeth=5`, порог 640). Профиль умеет
`decode` уже проверенного payload и `load` через reader с проверкой trailing
CRC; настройки не применяются к движку. Штатный `CkpsParameterSettings::decode`
по-прежнему читает `ckps_mttf`, а общая часть вынесена в `decode_fields`.

Тесты используют встроенные первые 579 байт реальных дампов `Town_003` и
`Town_0060`: проверены CRC и значения полей, декодирование трамблерного дампа
отклоняется как `UnsupportedWheelGeometry`, повреждённый CRC не маскируется.
Абсолютные пути к исходным файлам не используются.

Проверки: 96 host-тестов с default features и 86 без них, AVR-сборки default,
no-default, `hall_sync`, `bench_hall`, `bench_ckps` (с default features и без),
`cargo fmt --check`, `git diff --check`. `main.rs` EEPROM не читает, физические
выходы не затрагивались.

Следующий шаг: транспорт `DebugFrame` (USART0 или отдельный пин), затем
стендовое чтение EEPROM с `TOWN_V49` и отдельное согласование `Town_0060` с
`HALL_SYNC`.
