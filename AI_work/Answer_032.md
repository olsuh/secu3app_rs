# Answer_032

Дата: 2026-12-04

Добавлен явный путь загрузки CKPS-параметров по однократному jumper snapshot:
`EngineCore::load_startup_ckps_parameters_from_snapshot`. Policy сверяется с
конфигурацией до первого чтения; при несовпадении выставляется `Failed`,
состояние CKPS сохраняется, EEPROM/flash не читаются. При совпадении вызов
делегируется существующему startup-loader.

`main.rs` метод не вызывает, реальные адреса и outputs не подключены.

Проверки: 60/50 host-тестов, обе AVR-сборки, форматирование и `git diff --check`.
