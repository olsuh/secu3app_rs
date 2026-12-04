# План этапа 021

Статус: **добавлен атомарный request для применения CKPS geometry и schedules;
EEPROM, Timer1 output и GPIO остаются отключёнными**

## Выполнено

- Добавлены `CkpsScheduleApplication` и
  `CkpsScheduleApplicationError`.
- Request содержит settings, dwell/dead-time, measured tooth period,
  ignition channel и при `fuel_inject` — fuel, operation и pulse width.
- Добавлены `CkpsState::apply_schedule_application` и
  `EngineCore::apply_ckps_schedule`.
- Все geometry/schedule параметры строятся до mutation state.
- Успешный request сбрасывает sync/counters, устанавливает tooth period,
  rebuild ignition schedule и при feature — injection schedule.
- Неудачный injection config не меняет прежнюю CKPS geometry/state.

## Граница этапа

- Метод не читает EEPROM и не декодирует CRC-record самостоятельно.
- Middle/End привязка требует переданного ненулевого периода.
- Timer1 peripheral и физические ignition/injection GPIO не включаются.
- `main.rs` не вызывает snapshot application автоматически.

## Проверки

- Host-тесты с возможностями: 45 пройдены.
- Host-тесты без возможностей: 35 пройдены.
- Обе AVR-сборки пройдены.
- Форматирование и `git diff --check` пройдены.
