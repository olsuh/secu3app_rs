# План этапа 026

Статус: **добавлен единый startup loader CKPS-параметров с EEPROM/flash
fallback; main и реальные адреса не подключены**

## Выполнено

- Добавлены `CkpsStartupLoadConfig`, `CkpsStartupLoadResult` и
  `CkpsStartupLoadError`.
- Добавлен `EngineCore::load_startup_ckps_parameters`.
- Startup loader вызывает EEPROM→flash reserve fallback, декодирует
  CKPS-подмножество и применяет geometry только после успешной validation.
- Результат сообщает source записи и декодированные settings.
- Любая reader/CRC/decode/parameter ошибка сохраняет текущее CKPS state.
- Добавлен host-тест valid EEPROM без чтения flash и применение settings.

## Граница этапа

- Exact EEPROM/flash offsets и payload size остаются входными данными.
- Реальный flash address callback не привязан к linker section.
- `main.rs` не вызывает startup loader.
- Flash reserve не применяется без подтвержденного C layout.
- Schedule inp/ign outputs не активируются.

## Проверки

- Host-тесты с возможностями: 53 пройдены.
- Host-тесты без возможностей: 43 пройдены.
- Обе AVR-сборки пройдены.
- Форматирование и `git diff --check` пройдены.
