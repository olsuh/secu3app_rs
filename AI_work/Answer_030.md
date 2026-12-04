# Итог этапа 030

Jumper policy теперь хранится отдельно как `CkpsStartupPolicySnapshot`.
Он содержит только source policy и не включает payload или адреса.

`PolicyReady` сохраняет snapshot, а `Applied(source)`/`Failed` очищают его
через единый status setter. Реальное чтение и применение параметров не
происходит.

Проверки завершены: 57/47 host-тестов, обе AVR-сборки, форматирование и
`git diff --check`.
