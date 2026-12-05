//! Транспортно-независимая очередь и расписание отладочных кадров.
//!
//! Очередь хранит уже закодированные `DebugFrame` и не знает, каким
//! транспортом они будут отправлены. На AVR её забирает USART0 ISR, а на
//! хосте очередью и расписанием можно проверить порядок байт и период без
//! реального порта.

use super::debug_frame::DEBUG_FRAME_LEN;

/// Ёмкость очереди передачи: три полных кадра по 20 байт плюс резерв.
pub const DEBUG_TX_CAPACITY: usize = 64;

/// Период отправки кадра в тиках системного таймера (такт — 10 мс).
pub const DEBUG_FRAME_PERIOD_TICKS: u16 = 10;

/// Кольцевая очередь байт отладочных кадров.
///
/// Кадр добавляется только целиком: при нехватке места очередь не меняется,
/// поэтому принимающая сторона никогда не получит половину кадра.
#[derive(Debug)]
pub struct DebugFrameQueue<const N: usize> {
    bytes: [u8; N],
    head: usize,
    tail: usize,
    len: usize,
}

impl<const N: usize> DebugFrameQueue<N> {
    /// Создаёт пустую очередь.
    pub const fn new() -> Self {
        Self {
            bytes: [0; N],
            head: 0,
            tail: 0,
            len: 0,
        }
    }

    /// Сколько байт ещё помещается без потери кадра.
    pub fn free_room(&self) -> usize {
        N - self.len
    }

    /// Добавляет кадр целиком.
    ///
    /// Возвращает `false`, если в очереди недостаточно места; в этом случае
    /// содержимое очереди не изменяется.
    pub fn push_frame(&mut self, frame: &[u8; DEBUG_FRAME_LEN]) -> bool {
        if self.free_room() < DEBUG_FRAME_LEN {
            return false;
        }

        for &byte in frame {
            self.bytes[self.tail] = byte;
            self.tail = (self.tail + 1) % N;
            self.len += 1;
        }
        true
    }

    /// Извлекает следующий байт или `None`, если очередь пуста.
    pub fn pop(&mut self) -> Option<u8> {
        if self.len == 0 {
            return None;
        }

        let byte = self.bytes[self.head];
        self.head = (self.head + 1) % N;
        self.len -= 1;
        Some(byte)
    }
}

/// Расписание периодической отправки кадра по системному таймеру.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DebugFrameScheduler {
    next_tick: u16,
}

impl DebugFrameScheduler {
    /// Создаёт расписание без заданной точки старта.
    pub const fn new() -> Self {
        Self { next_tick: 0 }
    }

    /// Запускает расписание от текущего значения счётчика.
    pub fn start(&mut self, now: u16) {
        self.next_tick = now.wrapping_add(DEBUG_FRAME_PERIOD_TICKS);
    }

    /// Возвращает `true`, когда кадр пора отправить, и сдвигает срок.
    ///
    /// Сравнение через половину диапазона корректно переживает переполнение
    /// 16-битного счётчика системного таймера.
    pub fn due(&mut self, now: u16) -> bool {
        if now.wrapping_sub(self.next_tick) < 0x8000 {
            self.next_tick = now.wrapping_add(DEBUG_FRAME_PERIOD_TICKS);
            true
        } else {
            false
        }
    }
}
