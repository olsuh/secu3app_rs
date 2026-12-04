# План этапа 028

Статус: **добавлен opt-in startup marker в main и diagnostic status в core;
реальное EEPROM/flash чтение не выполняется**

## Выполнено

- Добавлена Cargo feature `ckps_startup_load`, не включённая по умолчанию.
- Добавлен `CkpsStartupStatus` с состояниями NotAttempted, PolicyReady,
  Applied(source) и Failed.
- В `EngineCore` добавлено поле status и setter.
- При feature в `main.rs` устанавливается PolicyReady
  `EepromThenFlashReserve` marker.
- Startup loader обновляет status на Applied или Failed.
- Добавлен host-тест статусного API.
- Startup loader фиксирует `Applied(source)` и `Failed` в EngineCore status.

## Граница этапа

- Feature не вызывает EEPROM/flash reader и не применяет внешнюю конфигурацию.
- Main не читает jumper или реальные адреса.
- Physical CKPS/schedule и GPIO не изменяются.

## Проверки

- Host-тесты с и без default features прошли.
- Default AVR build прошёл.
- AVR opt-in сборка с `ckps_startup_load` прошла.
- 55 host-тестов с default features прошли.
- 45 host-тестов без default features прошли.
- Форматирование и diff-check прошли.
