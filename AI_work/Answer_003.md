# Answer_003

Дата: 2026-12-03

P0 core baseline реализован и собирается под ATmega1284P.

Добавлены:

- Timer2 virtual 10 ms system timer;
- watchdog turn-off/start/reset;
- sequential ADC snapshot;
- Timer1 CKPS capture events;
- engine cog/rotation baseline.

Проверенная сборка:

- `cargo build --release`;
- ELF text 698 bytes, data 8 bytes, bss 20 bytes;
- в ELF присутствуют vectors 11, 12 и 24.

Следующий этап: перенос полной CKPS logic и engine state machine.
