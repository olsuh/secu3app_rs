# Итог этапа 023

`EngineCore::load_ckps_parameters` связывает reader, CRC-проверку,
decode CKPS-подмножества и atomic application. Неверный CRC или geometry
не изменяют текущее состояние; успех сбрасывает sync и старые schedules.

Метод остается API без автоматического вызова в startup. EEPROM-регистры
прошивки, flash fallback и физические выходы не подключены.

Проверки завершены: 48/38 host-тестов, обе AVR-сборки, форматирование и
`git diff --check`.
