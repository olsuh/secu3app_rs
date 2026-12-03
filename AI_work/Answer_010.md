# Answer_010

Дата: 2026-12-04

Выполнен перенос CKPS tooth-latch/current-angle и C-derived spark/dwell
scheduling для стандартного колеса 60-2. Планировщик учитывает buffered
advance, dwell dead-time и обработку synthetic tooth callbacks для двух
пропущенных зубьев; события привязываются к соответствующим Timer1 timestamps.

Планировщик остаётся невооружённым в рабочем `main.rs`, поскольку runtime
TDC/dwell параметры ещё не подключены. Физические ignition/injector outputs не
подключались. Injector phase planner и альтернативные CKP-варианты остаются
следующими этапами.

Проверки: 18 host-тестов с default features, 17 без них; AVR-сборки с default
features и без них успешны. Векторы Timer1 подтверждены, COMPB остаётся weak
default vector без `fuel_inject`.
