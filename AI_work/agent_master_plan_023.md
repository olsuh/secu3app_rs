# План этапа 023

Статус: **добавлена загрузка CKPS-подмножества из callback reader с атомарным
применением; startup и flash fallback не активированы**

## Выполнено

- Добавлен `EngineCkpsLoadError` с разделением load/decode ошибок и validation
  CKPS geometry.
- Добавлен `EngineCore::load_ckps_parameters`: он читает payload через
  callback, проверяет CRC, декодирует settings и применяет их к CKPS.
- При любой load/record/decode/parameter ошибке старое CKPS-состояние остается
  неизменным.
- Успешное применение сбрасывает sync, counters и old schedules.
- Добавлены host-тесты успешной загрузки и отказа при CRC corruption.

## Граница этапа

- `main.rs` не вызывает метод при startup.
- `eeprom.read_byte` не передается в основную прошивку автоматически.
- Flash reserve и jumper selection не реализованы.
- Сchedules впрыска/зажигания не восстанавливаются этим методом.
- Exact C layout остаётся явной входной конфигурацией.

## Проверки

- Host-тесты с возможностями: 48 пройдены.
- Host-тесты без возможностей: 38 пройдены.
- Обе AVR-сборки пройдены.
- Форматирование и `git diff --check` пройдены.
