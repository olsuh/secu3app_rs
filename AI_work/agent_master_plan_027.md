# План этапа 027

Статус: **добавлена явная startup source policy; jumper/I/O и реальные
адреса параметры не подключены**

## Выполнено

- Добавлен enum `CkpsStartupSourcePolicy`: EEPROM-only, flash-only и
  EEPROM→flash reserve.
- Policy включена в `CkpsStartupLoadConfig`.
- Реализованы три ветки startup loader:
  EEPROM без fallback, только flash reserve, EEPROM с CRC fallback.
- Добавлен host-тест flash-only, подтверждающий отсутствие EEPROM read.
- Сохранен host-тест EEPROM-first с отсутствием flash read при valid CRC.

## Граница этапа

- `main.rs` не выбирает policy по jumper и не читает реальные источники.
- Точные EEPROM/flash addresses и offsets остаются явными входными данными.
- Flash reserve не подключен к linker layout C firmware.
- Физические выходы и расписания не активируются.

## Проверки

- Host-тесты с возможностями: 54 пройдены.
- Host-тесты без возможностей: 44 пройдены.
- Обе AVR-сборки пройдены.
- Форматирование и `git diff --check` пройдены.
