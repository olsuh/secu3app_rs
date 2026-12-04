# План этапа 029

Статус: **добавлен AVR snapshot jumper Default EEPROM с majority gate;
I/O EEPROM/flash не запускаются**

## Выполнено

- Добавлен модуль `jumper` с pure majority gate на трех boolean samples.
- Реализована AVR инициализация PC2/PC3 как входов с pull-up.
- В opt-in feature `ckps_startup_load` `main.rs` снимает jumper snapshot
  и устанавливает `CkpsStartupStatus::PolicyReady`.
- Open jumper выбирает EEPROM→flash policy, closed — flash reserve policy.
- Добавлены host-тесты majority gate и policy mapping.

## Граница этапа

- Snapshot не читает и не пишет EEPROM/flash.
- Реальный loader не вызывается из `main.rs`.
- Exact offsets/addresses и jumper behavior fallback не финализированы.
- Физические выходы и schedule не активируются.

## Проверки

- Host-тесты с и без default features прошли.
- Default и opt-in AVR-сборки прошли.
- Форматирование и `git diff --check` прошли.
