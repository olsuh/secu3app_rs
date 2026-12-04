# План этапа 022

Статус: **добавлен объединённый pipeline чтения, CRC-проверки и декодирования
CKPS-параметров; runtime-применение не выполнено**

## Выполнено

- Добавлена `CkpsParameterLoadConfig`, объединяющая EEPROM record, offsets
  CKPS-полей и skip_teeth.
- Добавлен `CkpsParameterLoadError` с разделением Read, Record/CRC,
  Address/Buffer и Decode.
- Добавлен `CkpsParameterSettings::load`: callback reader читает record,
  выполняется CRC-проверка и затем payload декодируется в типы CKPS.
- Добавлен host-тест полного pipeline для feature и no-feature конфигураций.
- README описывает границу: exact payload size и offsets остаются входными
  данными подтверждённого C-pрофиля.

## Граница этапа

- Pipeline не читает реальные EEPROM-регистры автоматически.
- Он не применяет settings к `CkpsState` или schedule snapshot.
- Не добавлены fallback flash parameters и jumper logic.
- Физические выходы не подключены.

## Проверки

- Host-тесты с возможностями: 46 пройдены.
- Host-тесты без возможностей: 36 пройдены.
- Обе AVR-сборки пройдены.
- Форматирование и `git diff --check` пройдены.
