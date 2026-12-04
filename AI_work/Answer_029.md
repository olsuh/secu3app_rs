# Итог этапа 029

Перенесен startup jumper PC2 с трехразовым majority gate. Opt-in feature
`ckps_startup_load` преобразует snapshot в policy status `EngineCore`,
не вызывая загрузку параметров.

Открытый jumper выбирает EEPROM→flash policy, закрытый — flash reserve
diagnostic policy. Реальные EEPROM/flash I/O и физические выходы остаются
отключенными.

Проверки прошли: host suites, обе AVR-сборки, форматирование и diff-check.
