# План этапа 033

Статус: **`engine_core` разложен на модули; мастер-план и README приведены в
соответствие с кодом; поведение не менялось**

Дата: 2026-12-04

## Причина

`src/engine_core.rs` вырос до 2 807 строк и смешивал декодер CKPS, планировщик
зажигания/впрыска, декодирование параметров, startup policy, инициализацию
Timer1 и тесты. Это противоречило ADR-002 (сохранять именованную модульную
декомпозицию) и мешало дальнейшему переводу.

## Выполнено

- `src/engine_core.rs` заменён каталогом `src/engine_core/`:
  - `mod.rs` — фасад `EngineCore`, `EngineMode`, `TimerContext`, capture-очередь
    и AVR Timer1 capture ISR;
  - `ckps.rs` — `CkpsConfig`, `CkpsState`, `PlannedTimerEvent`,
    `CkpsScheduleApplication`;
  - `parameters.rs` — `CkpsParameterSettings`, offsets, decode/load и ошибки;
  - `startup.rs` — startup status, policy, config, result и ошибки;
  - `injection.rs` — типизированные режимы и расписания впрыска;
  - `ignition.rs` — `IgnitionScheduleConfig`;
  - `tests.rs` — все прежние host-тесты без изменения логики.
- Публичный API `engine_core::*` сохранён повторным экспортом из `mod.rs`.
- Внутренние поля `CkpsState`, нужные фасаду и тестам, помечены `pub(crate)`.
- Внутренние помощники `InjectionFuel::index`, `InjectionConfigMode::from_nibble`
  и `CkpsState::mark_schedule_failed` получили crate-видимость.
- `agent_master_plan_000.md`: раздел 4 сжат до текущего состояния, раздел 5
  приведён к фактическим статусам, добавлен следующий приоритет.
- README: обновлена ссылка на ядро и добавлены этапы 032–033.

## Граница этапа

- Логика, тайминги, feature-наборы и тестовые значения не менялись.
- Реальные EEPROM/flash адреса, outputs и вызов loader из `main.rs` остаются
  отключёнными.

## Проверки

- `cargo test --lib --target x86_64-pc-windows-msvc` — 60 passed.
- `cargo test --lib --no-default-features --target x86_64-pc-windows-msvc` —
  50 passed.
- `cargo build-avr` и AVR-сборка без default features — успешно.
- `cargo fmt --all -- --check` — успешно.
- `git diff --check` — успешно.

## Следующая задача

Первый сквозной срез на железе: jumper → реальные EEPROM offsets → CKPS sync →
один GPIO/канал зажигания на стенде. До этого дальнейшее наращивание policy-слоя
не даёт проверяемого результата.
