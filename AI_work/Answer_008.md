# Answer_008

Дата: 2026-12-04

Подэтап Timer1 compare dispatch выполнен. COMPA теперь снимает событие из
общей очереди, публикует его для main-loop и программирует следующий compare
с wrap-safe late-event коррекцией. COMPB под feature `fuel_inject` публикует
типизированное событие начала впрыска. Очереди bounded; переполнение явно
фиксируется и запрещает ignition state.

Физические outputs не подключались. CKPS-to-spark/dwell planning и расчёт
injection delay по-прежнему требуют переноса из C; COMPB принимает заранее
рассчитанный delay.

Проверки: 12 host-тестов с default features, 11 — без них; AVR-сборки с
`fuel_inject` и без него успешны. В ELF с default features подтверждены
векторы 13/14; размер — text 1454, data 52, bss 21 bytes.
