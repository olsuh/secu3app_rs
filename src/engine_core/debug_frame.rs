//! Компактный кадр отладочного вывода состояния двигателя.
//!
//! Кадр имеет фиксированную длину и завершается CRC-16 тем же алгоритмом, что
//! и записи параметров. Он не привязан к транспорту: следующий этап сможет
//! передать `DebugFrame::as_bytes()` по UART или другому каналу, а принимающая
//! сторона проверит кадр через [`DebugFrame::decode`].
//!
//! Раскладка (little-endian):
//!
//! | Смещение | Размер | Поле |
//! |----------|--------|------|
//! | 0 | 1 | magic `0x5A` |
//! | 1 | 1 | версия формата |
//! | 2 | 1 | режим: 0 Start, 1 Idle, 2 Work |
//! | 3 | 1 | битовые флаги |
//! | 4 | 2 | `cog` |
//! | 6 | 2 | `cog360` |
//! | 8 | 2 | `rpm` |
//! | 10 | 2 | `advance_angle` (i16) |
//! | 12 | 6 | резерв, нули |
//! | 18 | 2 | CRC-16 по первым 18 байтам |
//!
//! Биты флагов: 0 — synchronized, 1 — ignition_enabled, 2 — decoder_error,
//! 3 — schedule_failed, 4 — capture_overflow, 5 — timed_event_overflow,
//! 6 — stopped. Остальные биты обязаны быть нулевыми при декодировании.

use super::EngineMode;
use super::snapshot::EngineStateSnapshot;
use crate::parameter_store::crc16;

/// Магический байт начала кадра.
pub const DEBUG_FRAME_MAGIC: u8 = 0x5a;
/// Версия формата кадра.
pub const DEBUG_FRAME_VERSION: u8 = 1;
/// Полная длина кадра вместе с CRC.
pub const DEBUG_FRAME_LEN: usize = 20;

const FLAG_SYNCHRONIZED: u8 = 1 << 0;
const FLAG_IGNITION_ENABLED: u8 = 1 << 1;
const FLAG_DECODER_ERROR: u8 = 1 << 2;
const FLAG_SCHEDULE_FAILED: u8 = 1 << 3;
const FLAG_CAPTURE_OVERFLOW: u8 = 1 << 4;
const FLAG_TIMED_EVENT_OVERFLOW: u8 = 1 << 5;
const FLAG_STOPPED: u8 = 1 << 6;
const FLAG_KNOWN_MASK: u8 = FLAG_SYNCHRONIZED
    | FLAG_IGNITION_ENABLED
    | FLAG_DECODER_ERROR
    | FLAG_SCHEDULE_FAILED
    | FLAG_CAPTURE_OVERFLOW
    | FLAG_TIMED_EVENT_OVERFLOW
    | FLAG_STOPPED;

/// Кадр отладочного вывода фиксированной длины.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DebugFrame {
    bytes: [u8; DEBUG_FRAME_LEN],
}

/// Причина отказа при разборе отладочного кадра.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugFrameError {
    /// Кадр короче `DEBUG_FRAME_LEN`.
    TooShort,
    /// Неверный магический байт.
    BadMagic,
    /// Неизвестная версия формата.
    BadVersion,
    /// Установлены неизвестные биты флагов.
    UnknownFlags,
    /// Режим вне диапазона 0..=2.
    InvalidMode(u8),
    /// CRC не совпал.
    ChecksumMismatch {
        /// CRC, прочитанный из кадра.
        stored: u16,
        /// CRC, вычисленный по содержимому.
        computed: u16,
    },
}

impl DebugFrame {
    /// Кодирует снимок в кадр.
    pub fn encode(snapshot: &EngineStateSnapshot) -> Self {
        let mut bytes = [0u8; DEBUG_FRAME_LEN];
        bytes[0] = DEBUG_FRAME_MAGIC;
        bytes[1] = DEBUG_FRAME_VERSION;
        bytes[2] = mode_to_byte(snapshot.mode);
        bytes[3] = flags(snapshot);
        bytes[4..6].copy_from_slice(&snapshot.cog.to_le_bytes());
        bytes[6..8].copy_from_slice(&snapshot.cog360.to_le_bytes());
        bytes[8..10].copy_from_slice(&snapshot.rpm.to_le_bytes());
        bytes[10..12].copy_from_slice(&snapshot.advance_angle.to_le_bytes());
        let crc = crc16(&bytes[..DEBUG_FRAME_LEN - 2]);
        bytes[DEBUG_FRAME_LEN - 2..].copy_from_slice(&crc.to_le_bytes());
        Self { bytes }
    }

    /// Байты кадра для передачи.
    pub fn as_bytes(&self) -> &[u8; DEBUG_FRAME_LEN] {
        &self.bytes
    }

    /// Разбирает кадр и проверяет magic, версию, флаги и CRC.
    pub fn decode(bytes: &[u8]) -> Result<EngineStateSnapshot, DebugFrameError> {
        if bytes.len() < DEBUG_FRAME_LEN {
            return Err(DebugFrameError::TooShort);
        }
        let bytes = &bytes[..DEBUG_FRAME_LEN];
        if bytes[0] != DEBUG_FRAME_MAGIC {
            return Err(DebugFrameError::BadMagic);
        }
        if bytes[1] != DEBUG_FRAME_VERSION {
            return Err(DebugFrameError::BadVersion);
        }

        let stored = u16::from_le_bytes([bytes[DEBUG_FRAME_LEN - 2], bytes[DEBUG_FRAME_LEN - 1]]);
        let computed = crc16(&bytes[..DEBUG_FRAME_LEN - 2]);
        if stored != computed {
            return Err(DebugFrameError::ChecksumMismatch { stored, computed });
        }

        let flag_bits = bytes[3];
        if flag_bits & !FLAG_KNOWN_MASK != 0 {
            return Err(DebugFrameError::UnknownFlags);
        }
        let mode = mode_from_byte(bytes[2])?;

        Ok(EngineStateSnapshot {
            mode,
            cog: u16::from_le_bytes([bytes[4], bytes[5]]),
            cog360: u16::from_le_bytes([bytes[6], bytes[7]]),
            rpm: u16::from_le_bytes([bytes[8], bytes[9]]),
            advance_angle: i16::from_le_bytes([bytes[10], bytes[11]]),
            synchronized: flag_bits & FLAG_SYNCHRONIZED != 0,
            ignition_enabled: flag_bits & FLAG_IGNITION_ENABLED != 0,
            decoder_error: flag_bits & FLAG_DECODER_ERROR != 0,
            schedule_failed: flag_bits & FLAG_SCHEDULE_FAILED != 0,
            capture_overflow: flag_bits & FLAG_CAPTURE_OVERFLOW != 0,
            timed_event_overflow: flag_bits & FLAG_TIMED_EVENT_OVERFLOW != 0,
            stopped: flag_bits & FLAG_STOPPED != 0,
        })
    }
}

fn flags(snapshot: &EngineStateSnapshot) -> u8 {
    let mut bits = 0u8;
    if snapshot.synchronized {
        bits |= FLAG_SYNCHRONIZED;
    }
    if snapshot.ignition_enabled {
        bits |= FLAG_IGNITION_ENABLED;
    }
    if snapshot.decoder_error {
        bits |= FLAG_DECODER_ERROR;
    }
    if snapshot.schedule_failed {
        bits |= FLAG_SCHEDULE_FAILED;
    }
    if snapshot.capture_overflow {
        bits |= FLAG_CAPTURE_OVERFLOW;
    }
    if snapshot.timed_event_overflow {
        bits |= FLAG_TIMED_EVENT_OVERFLOW;
    }
    if snapshot.stopped {
        bits |= FLAG_STOPPED;
    }
    bits
}

const fn mode_to_byte(mode: EngineMode) -> u8 {
    match mode {
        EngineMode::Start => 0,
        EngineMode::Idle => 1,
        EngineMode::Work => 2,
    }
}

fn mode_from_byte(value: u8) -> Result<EngineMode, DebugFrameError> {
    match value {
        0 => Ok(EngineMode::Start),
        1 => Ok(EngineMode::Idle),
        2 => Ok(EngineMode::Work),
        other => Err(DebugFrameError::InvalidMode(other)),
    }
}
