# M004 — совместимость `secu3man_rs` с SECU-3 Lite (ATmega644)

## Цель

Сделать загрузчик `secu3man_rs` пригодным для существующей платы SECU-3 Lite
на ATmega644 и совместимым с загрузчиком `seculdr.asm` v2.2 из `secu3bld`,
не ослабляя защиту от записи в чужую платформу.

## Подтверждённые исходники

- `C:\Git\Rust\secu3\secu3bld\seculdr.asm`:
  - скорость 9600 бод (`UBR=0x103`, `U2X=1`, 20 МГц);
  - `PLATFORM_CODE`: `"644 "` для `_PLATFORM_M644_`, `"1284"` для
    `_PLATFORM_M1284_`;
  - для m644 номер страницы — 2 HEX-цифры, для m1284 — 3 (старшая в `RAMPZ`);
  - `!J`/`!W` работают с `EEPROMEND+1`: 2048 байт у m644, 4096 у m1284;
  - `!Y`/`!Z` адресуют блоки 32 байта двумя HEX-цифрами;
  - magic расположен в последних 4 байтах flash.
- `C:\Git\Rust\secu3\secu3man\sources\io-core\PlatformParamHolder.cpp`:
  размеры flash/EEPROM и magic для обеих платформ.
- `C:\secu\secu3l_schema_usb.pdf`: SECU-3 Lite rev 6 собрана на
  ATmega644-20AU, вход в загрузчик — перемычка J2 `Bootloader`.
- `C:\Git\Rust\secu3\secu3app\configure.bat`: m644 — `BL_START=F800`,
  `FWD_START=B410`, `EE_SIZE=2048`; m1284 — `BL_START=1F800`,
  `FWD_START=1B410`, `EE_SIZE=4096`.

## Что сделано

1. В `secu3man-bl` добавлен профиль `Platform`:
   - `ATMEGA644` — 64 КиБ flash, 2 КиБ EEPROM, 2 HEX-цифры, magic `"644 "`;
   - `ATMEGA1284P` — 128 КиБ flash, 4 КиБ EEPROM, 3 HEX-цифры, magic `"1284"`.
2. Все размеры и адреса страниц берутся из профиля, а не из глобальных
   констант 1284P. Запись в последние 2 КиБ flash запрещена для обеих платформ.
3. Добавлена безопасная идентификация только чтением:
   - `read_signature()` — `!I`;
   - `verify_platform(platform)` — `!I` + последняя страница flash + сверка
     magic;
   - `detect_platform()` — read-only автоопределение, сначала 1284, затем 644.
4. CLI:
   - скорость по умолчанию 9600;
   - `--mcu 644|1284|auto`, по умолчанию 644 (SECU-3 Lite);
   - команда `identify`;
   - `--mcu auto` разрешён только для чтения, для записи и `exit` требуется
     явный профиль;
   - `read-flash`, `read-eeprom`, `write-flash`, `write-eeprom`,
     `write-params` используют размеры выбранного профиля.
5. `plan_record_write` больше не требует EEPROM 4096 байт. Достаточно 2 КиБ
   SECU-3 Lite; образ должен содержать последний блок CRC целиком
   (минимум 608 байт).
6. Эмулятор поддерживает обе платформы, включая 2-цифровые адреса страниц,
   EEPROM 2048 байт и magic в конце flash.
7. Тесты: 31 host-тест `secu3man_rs` (13 параметров + 18 протокола), включая:
   - `!PF7`/`!R1F7`;
   - EEPROM 2048 и отказ для блока 64;
   - защиту страниц 248…255 у 644;
   - проверку magic и отказ при чужой платформе;
   - read-only автоопределение 644/1284;
   - план записи `TOWN_V49` на EEPROM 2048 байт.

## Проверки

```powershell
Set-Location C:\Git\Rust\secu3\secu3man_rs
cargo test
cargo fmt --all -- --check
```

Дополнительно вручную на эмуляторе:

```powershell
cargo run -p secu3man-cli -- identify --mock
cargo run -p secu3man-cli -- identify --mock --mcu 1284
cargo run -p secu3man-cli -- identify --mock --mcu auto
cargo run -p secu3man-cli -- read-eeprom --mock -o eeprom.bin
cargo run -p secu3man-cli -- write-params --mock `
  -i crates\secu3man-bl\tests\testdata\town_003_params.bin `
  --backup backup.bin --yes
```

`write-params` на эмуляторе 644 записал 19 блоков, CRC `0x3F6E`, резервная
копия — 2048 байт.

## Ограничения и следующий шаг

- На реальной плате SECU-3 Lite ничего ещё не проверялось.
- Не реализован автоматический вход в загрузчик из приложения
  (`BOOTLOADER` + `'l'`) и сброс платы.
- Запись flash/EEPROM на железе начинать только после проверки:
  1. `identify` на плате с перемычкой `Bootloader`;
  2. чтения flash и EEPROM с сравнением размера/содержимого;
  3. резервной копии EEPROM;
  4. только затем — `write-params` или `write-flash`.
- `secu3app_rs` по-прежнему собирается под ATmega1284P; перенос прошивки на
  ATmega644 — отдельная задача.
