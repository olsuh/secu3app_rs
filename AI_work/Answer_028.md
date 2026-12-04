# Итог этапа 028

Добавлен opt-in Cargo feature `ckps_startup_load` и diagnostic status
startup-загрузки CKPS в `EngineCore`. При включении feature `main.rs`
устанавливает только PolicyReady marker EEPROM→flash reserve.

Реальное чтение, exact offsets/addresses, schedule и GPIO не активированы.
Startup loader теперь также переводит status в Applied или Failed.

Проверки проходят на host и двух AVR-конфигурациях; физические выходы
остаются отключёнными.
Проверено: 55/45 host-тестов, default и opt-in AVR-сборки, форматирование
и `git diff --check`.
