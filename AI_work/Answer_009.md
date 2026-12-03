# Answer_009

Дата: 2026-12-04

Выполнен следующий prerequisite для CKPS angle planner: capture ISR теперь
сохраняет реальные 16-bit ICR1 timestamps в bounded FIFO, а main-loop
обрабатывает их по порядку. Потеря timestamp из-за чтения ICR1 позже устранена;
переполнение очереди явно блокирует ignition до сброса CKPS при остановке.

Настройка Timer1 приведена к стандартному C-профилю: input noise cancel,
rising-edge capture и prescaler 64 (312.5 kHz для 20 MHz). Физические outputs
не затрагивались.

Проверки: 13 host-тестов с default features, 12 без них; `cargo build-avr`
успешен. Размер ELF: text 1636, data 52, bss 40 bytes. Следующий подэтап —
перенос tooth-latch/current-angle и C-совместимого spark/dwell scheduling.
