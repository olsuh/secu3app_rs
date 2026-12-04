# План этапа 031

Статус: **policy snapshot стал однократным handoff с явной проверкой совпадения
policy; загрузка и I/O не вызвана**

## Выполнено

- Добавлен метод `CkpsStartupPolicySnapshot::validate`.
- Добавлен однократный `EngineCore::take_ckps_startup_policy`.
- Повторный take до нового `PolicyReady` возвращает `None`.
- Snapshot отделён от payload, offsets и flash/EEPROM address.
- Добавлен host-тест successful validate/mismatch и повторного consumer.

## Граница этапа

- Loader не вызывает take автоматически.
- Exact EEPROM/flash config пока не передается из jumper.
- Реальные I/O и schedule/outputs отключены.

## Проверки

- Host-тесты с возможностями: 58 пройдены.
- Host-тесты без возможностей: 48 пройдены.
- Обе AVR-сборки прошли.
- Форматирование и diff-check прошли.
