# План этапа 016

Статус: **загрузка и CRC-проверка записи параметров объединены в loader;
fallback и применение runtime-настроек не активированы**

## Выполнено

- Добавлен `ParameterRecordConfig` для явного смещения записи и размера
  полезной части C `params_t`.
- Добавлен `load_parameter_record`, который читает абсолютные адреса через
  переданный callback, помещает payload и CRC в буфер и проверяет
  trailing little-endian CRC.
- Возвращаются отдельные ошибки читателя, записи, переполнения адреса и
  недостаточного размера буфера.
- Размер записи вычисляется как `payload_size + 2`; предполагаемый размер
  `params_t` не используется.
- Добавлены тесты успешной загрузки, повреждения CRC, малого буфера и ошибки
  low-level читателя.

## Граница этапа

- Loader не определяет точный размер C `params_t` целевого профиля и не знает
  резервную запись во flash.
- При ошибке CRC он не копирует резервные параметры и не меняет CKPS.
- `main.rs` не читает EEPROM автоматически.
- EEPROM-запись и асинхронная очередь сохранения параметров не реализованы.

## Проверки

- `cargo fmt --all -- --check` — успешно.
- `cargo test --lib --target x86_64-pc-windows-msvc` — 38 тестов пройдены.
- `cargo test --lib --no-default-features --target x86_64-pc-windows-msvc` —
  30 тестов пройдены.
- `cargo build-avr` — успешно.
- `cargo build --release --no-default-features --features avr-firmware
  -Zbuild-std=core --target avr-none` — успешно.
- `git diff --check` — успешно.
