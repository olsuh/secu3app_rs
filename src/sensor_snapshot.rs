use avr_device::interrupt::{Mutex, free};
use core::cell::Cell;

#[derive(Clone, Copy, Default)]
pub struct SensorSnapshot {
    pub map: u16,
    pub voltage: u16,
    pub coolant: u16,
    pub tps: u16,
    pub add_i1: u16,
    pub add_i2: u16,
    pub knock: u16,
}

static SNAPSHOT: Mutex<Cell<SensorSnapshot>> = Mutex::new(Cell::new(SensorSnapshot {
    map: 0,
    voltage: 0,
    coolant: 0,
    tps: 0,
    add_i1: 0,
    add_i2: 0,
    knock: 0,
}));

const ADC_CHANNELS: [u8; 7] = [2, 1, 0, 7, 6, 5, 3];

/// Настраивает ADC и запускает последовательный опрос каналов.
///
/// Используются регистры PAC `avr-device`, а не сырые адреса: набор каналов,
/// делитель 128 и одиночный запуск (`ADATE = 0`) соответствуют исходной
/// последовательности C. Следующий канал запускается из ISR вручную.
pub fn init(adc: &avr_device::atmega1284p::adc::RegisterBlock) {
    adc.admux().write(|w| w);
    adc.adcsra().write(|w| w.aden().set_bit().adsc().set_bit());
    adc.adcsrb().write(|w| w);
    start_channel(adc, ADC_CHANNELS[0]);
}

pub fn snapshot() -> SensorSnapshot {
    free(|cs| SNAPSHOT.borrow(cs).get())
}

fn start_channel(adc: &avr_device::atmega1284p::adc::RegisterBlock, channel: u8) {
    adc.admux().write(|w| w.mux().set(channel & 0x07));
    adc.adcsra().write(|w| {
        w.aden()
            .set_bit()
            .adsc()
            .set_bit()
            .adie()
            .set_bit()
            .adps()
            .prescaler_128()
    });
}

#[avr_device::interrupt(atmega1284p)]
fn ADC() {
    static CHANNEL_INDEX: Mutex<Cell<usize>> = Mutex::new(Cell::new(0));

    let adc = unsafe { &*avr_device::atmega1284p::ADC::ptr() };
    let value = adc.adc().read().adc().bits();
    free(|cs| {
        let index = CHANNEL_INDEX.borrow(cs);
        let current = index.get();
        let snapshot = SNAPSHOT.borrow(cs);
        let mut next = snapshot.get();

        match ADC_CHANNELS[current] {
            2 => next.map = value,
            1 => next.voltage = value,
            0 => next.coolant = value,
            7 => next.tps = value,
            6 => next.add_i1 = value,
            5 => next.add_i2 = value,
            3 => next.knock = value,
            _ => {}
        }
        snapshot.set(next);

        let following = (current + 1) % ADC_CHANNELS.len();
        index.set(following);
        start_channel(adc, ADC_CHANNELS[following]);
    });
}
