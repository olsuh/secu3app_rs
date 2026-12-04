# Итог этапа 027

Добавлена явная startup policy CKPS-параметров для EEPROM-only,
flash reserve-only и EEPROM→flash fallback. Loader не читает реальный
jumper, EEPROM или flash автоматически.

Host-тесты проверяют отсутствие нежелательного чтения EEPROM/flash:
EEPROM-first не читает flash при валидном CRC, а flash-only не читает EEPROM.

Проверки завершены: 54/44 host-теста, обе AVR-сборки, форматирование и
`git diff --check`.
