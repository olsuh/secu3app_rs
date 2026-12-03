# Answer_007

Дата: 2026-12-04

Следующий этап roadmap выполнен частично: добавлены fixed-point расчёты
искрового compare/dwell, 16-bit wrapping deadline и bounded FIFO ignition queue.
Очередь интегрирована в EngineCore и очищается при останове двигателя.

Проверки:

- Host unit tests: 9 passed.
- `cargo build-avr`: успешно.
- AVR ELF: text 698, data 8, bss 20 bytes; vectors 11/12/24 присутствуют.

Аппаратный Timer1 compare и injector COMPB пока не подключены; физические выходы
не активируются. Следующий подэтап — перенос compare ISR/queue dispatch и
injection timing, с тестами на C-derived vectors до включения выходов.
