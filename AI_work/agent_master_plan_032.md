# План этапа 032

Статус: **загрузка по jumper snapshot получила явный метод с проверкой policy;
EEPROM/flash не вызываются до совпадения policy**

Дата: 2026-12-04

## Выполнено

- Добавлен `CkpsStartupPolicyLoadError` с вариантами `PolicyMismatch` и `Load`.
- Добавлен `EngineCore::load_startup_ckps_parameters_from_snapshot`.
- Snapshot сверяется с `CkpsStartupLoadConfig.source_policy` до первого
  callback чтения.
- При несовпадении выставляется `Failed`, CKPS-состояние не меняется,
  EEPROM/flash callbacks не вызываются.
- При совпадении вызов делегируется существующему
  `load_startup_ckps_parameters`.
- Добавлены host-тесты на отказ до I/O и на успешный handoff с `EepromOnly`.

## Граница этапа

- Метод не вызывается из `main.rs`.
- Реальные offsets, EEPROM/flash адреса и jumper-конфигурация остаются
  внешними входными данными.
- Физические выходы, Timer1 schedule и CKPS runtime по-прежнему отключены.

## Проверки

- Host-тесты с возможностями: 60 пройдены.
- Host-тесты без возможностей: 50 пройдены.
- Обе AVR-сборки прошли.
- `cargo fmt --all -- --check` и `git diff --check` пройдены.

## Примечание

Журнал этапа был оформлен после коммита `032` (задержка процесса); код и
тесты на момент коммита уже были зелёными.
