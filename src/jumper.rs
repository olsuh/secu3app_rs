//! Startup jumper snapshot for selecting CKPS parameter source.

use crate::engine_core::{CkpsStartupSourcePolicy, CkpsStartupStatus};

/// Three PINC2 samples converted to an existing startup policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefaultEepromJumperSnapshot {
    samples: [bool; 3],
}

impl DefaultEepromJumperSnapshot {
    /// Создает снимок из трех дискретных состояний контакта jumper.
    pub const fn new(samples: [bool; 3]) -> Self {
        Self { samples }
    }

    /// Majority gate из исходного C `jumper_get_defeeprom_state`.
    pub const fn jumper_open(self) -> bool {
        (self.samples[0] && self.samples[1])
            || (self.samples[1] && self.samples[2])
            || (self.samples[0] && self.samples[2])
    }

    /// Переводит состояние jumper в безопасную startup policy.
    ///
    /// Open: EEPROM-first с flash reserve fallback.
    /// Closed: flash reserve-only на чтение только после дополнительной
    /// подтвержденной C-конфигурации. Этот snapshot не читает/не пишет EEPROM.
    pub const fn policy(self) -> CkpsStartupSourcePolicy {
        if self.jumper_open() {
            CkpsStartupSourcePolicy::EepromThenFlashReserve
        } else {
            CkpsStartupSourcePolicy::FlashReserveOnly
        }
    }

    pub const fn status(self) -> CkpsStartupStatus {
        CkpsStartupStatus::PolicyReady(self.policy())
    }
}

#[cfg(target_arch = "avr")]
/// Инициализирует PC2/PC3 как входы с pull-up и снимает три PINC2 samples.
///
/// Режим повторяет C: DDRC PC2/PC3 очищается, PORTC PC2/PC3 устанавливается,
/// после двух nop-циклов выполняется majority gate.
pub fn init_default_eeprom_jumper(
    portc: &avr_device::atmega1284p::PORTC,
) -> DefaultEepromJumperSnapshot {
    portc.ddrc().modify(|_, w| {
        w.pc2().clear_bit();
        w.pc3().clear_bit();
        w
    });
    portc.portc().modify(|_, w| {
        w.pc2().set_bit();
        w.pc3().set_bit();
        w
    });
    avr_device::asm::nop2();

    let samples = [
        portc.pinc().read().pc2().bit_is_set(),
        portc.pinc().read().pc2().bit_is_set(),
        portc.pinc().read().pc2().bit_is_set(),
    ];
    DefaultEepromJumperSnapshot::new(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn majority_gate_matches_three_sample_c_rule() {
        assert!(DefaultEepromJumperSnapshot::new([true, true, false]).jumper_open());
        assert!(DefaultEepromJumperSnapshot::new([true, false, true]).jumper_open());
        assert!(!DefaultEepromJumperSnapshot::new([true, false, false]).jumper_open());
        assert!(!DefaultEepromJumperSnapshot::new([false, false, false]).jumper_open());
    }

    #[test]
    fn jumper_maps_to_safe_startup_policy() {
        let open = DefaultEepromJumperSnapshot::new([true, true, true]);
        assert_eq!(
            open.policy(),
            CkpsStartupSourcePolicy::EepromThenFlashReserve
        );
        assert_eq!(
            open.status(),
            CkpsStartupStatus::PolicyReady(CkpsStartupSourcePolicy::EepromThenFlashReserve)
        );

        let closed = DefaultEepromJumperSnapshot::new([false, false, false]);
        assert_eq!(closed.policy(), CkpsStartupSourcePolicy::FlashReserveOnly);
    }
}
