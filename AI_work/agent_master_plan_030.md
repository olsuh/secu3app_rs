# План этапа 030

Статус: **policy snapshot отделён от loading/application и очищается после
Applied/Failed; EEPROM/flash не вызываются**

## Выполнено

- Добавлен `CkpsStartupPolicySnapshot` с одной selected policy.
- В `EngineCore` добавлено поле `ckps_startup_policy: Option<_>`.
- `PolicyReady` сохраняет snapshot.
- `Applied(source)` и `Failed` очищают snapshot через общий setter.
- Поле не содержит payload, offsets, address или decoded settings.
- Обновлен host-тест status/policy lifecycle.

## Граница этапа

- Snapshot не запускает loader и не изменяет CKPS.
- Реальные jumper/EEPROM/flash значения не финализированы.
- Schedule, Timer1 и GPIO остаются отключенными.

## Проверки

- Host-тесты с возможностями: 57 пройдены.
- Host-тесты без возможностей: 47 пройдены.
- Обе AVR-сборки прошли.
- Форматирование и `git diff --check` прошли.
