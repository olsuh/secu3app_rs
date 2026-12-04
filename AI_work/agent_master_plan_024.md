# План этапа 024

Статус: **добавлена типизированная fallback-политика EEPROM→flash reserve;
аппаратное чтение flash и startup selection остаются отдельными**

## Выполнено

- Добавлены `ParameterRecordSource`, `LoadedParameterRecord` и
  `ParameterFallbackError`.
- Добавлен `load_parameter_record_with_fallback`: EEPROM читает первой;
  при CRC mismatch запускается проверка flash reserve.
- Valid EEPROM не читает reserve callback.
- Read ошибки EEPROM не маскируются fallback.
- Ошибки flash CRC, reader и address/buffer разделены.
- Добавлены host-тесты valid EEPROM, CRC fallback и отказа flash/read.

## Граница этапа

- Функция использует переданные reader callbacks и не обращается к реальным
  EEPROM/flash регистрами.
- Не реализованы сигнатура flash reserve, jumper policy и magic platform check.
- Payload не декодируется и не применяется к CKPS.

## Проверки

- Host-тесты с возможностями: 51 пройдены.
- Host-тесты без возможностей: 41 пройдены.
- Обе AVR-сборки пройдены.
- Форматирование и `git diff --check` пройдены.
