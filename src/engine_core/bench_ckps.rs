//! Стендовая активация CKPS 60-2 с выходом на PD4.
//!
//! Модуль существует только при возможности `bench_ckps`. Штатная прошивка
//! его не содержит и физическое зажигание не включает.
//!
//! Путь среза: `TIMER1_CAPT` → очередь захватов `EngineCore::poll_cog_changed`
//! → планирование `DwellStart`/`Spark` → COMPA → PD4. Событие применяется
//! прямо в COMPA ISR через общий [`super::bench_output`], поэтому дрожание не
//! зависит от главного цикла.
//!
//! Выход разрешён только при синхронизации CKPS, отсутствии ошибки декодера,
//! отсутствии переполнения очередей и вращении вала. При остановке или ошибке
//! PD4 принудительно выключается, а запланированные события снимаются.

use super::bench_output;
use super::output::IgnitionEnableConditions;
use crate::timing::IgnitionAction;

/// Создаёт драйвер PD4 и сразу выставляет неактивный уровень.
///
/// Вызывается до глобального включения прерываний.
pub fn init(active_high: bool) {
    bench_output::init(active_high);
}

/// Обновляет разрешение выхода по состоянию CKPS и остановке.
///
/// Условия формирует `EngineCore::ignition_enable_conditions`; модуль только
/// передаёт их драйверу.
pub fn update_enable(conditions: IgnitionEnableConditions) {
    bench_output::update_enable(conditions);
}

/// Применяет сработавшее событие к PD4. Вызывается из COMPA ISR.
pub fn apply(action: IgnitionAction) {
    bench_output::apply(action);
}

/// Принудительно выключает PD4 и снимает запланированные события.
pub fn force_off() {
    crate::timing::clear_scheduled();
    bench_output::force_off();
}
