# Итог этапа 026

Добавлен единый startup loader CKPS-параметров. Он выполняет EEPROM/flash
fallback, decode и atomic CKPS geometry application, сохраняя source записи
и декодированные settings в успешном результате.

При ошибке старое CKPS-состояние не заменяется. Реальные offsets, flash
address и вызов из `main.rs` не установлены.

Проверки завершены: 53/43 host-тестов, обе AVR-сборки, форматирование и
`git diff --check`.
