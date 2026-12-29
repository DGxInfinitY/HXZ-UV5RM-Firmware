//! APRS DIGI: Standalone WIDEn-N APRS Digipeater + 115200-baud Serial KISS TNC
//! for HXZ Firmware (BK4819 & BK4829).
//!
//! - RX: Configures BK4819 hardware FFSK 1200/2400 (or direct FSK 1200) FIFO
//!   with 0x7E7E sync, runs NRZI decode + HDLC un-stuffing + AX.25 CRC-16 FCS.
//! - DIGI: Fill-in WIDE1-1 or WIDE1+WIDE2 New n-N digipeating with a 16-entry
//!   30-second duplicate suppression cache and RSSI CSMA clear-channel wait.
//! - KISS: Bidirectional standard KISS frames over USART1 (115200 baud on K1
//!   cable) for PC/Pi APRS-IS iGate, APRX, YAAC, Xastir, or kiss_igate.py.
//! - Reads your saved callsign/SSID/lat/lon automatically from APRS (0x1F7000).

use bf5rh_abi::{Api, AppEvent, AppResult};

#[cfg(target_os = "none")]
mod hw {
    use core::ptr::{read_volatile, write_volatile};

    const A: usize = 0x4800_0000;
    const C: usize = 0x4800_0800;
    const CFGR: usize = 0x00;
    const PULL: usize = 0x0C;
    const IDT: usize = 0x10;
    const SCR: usize = 0x18;
    const CLR: usize = 0x28;
    const LE: u32 = 1 << 13;
    const SCK: u32 = 1 << 2;
    const SDA: u32 = 1 << 3;
    const SDA_FIELD: u32 = 3 << 6;

    const USART1: usize = 0x4001_3800;
    const U_STS: usize = 0x00;
    const U_DT: usize = 0x04;
    const U_CTRL1: usize = 0x0C;

    const SYST_CSR: *mut u32 = 0xE000_E010 as *mut u32;
    const SYST_RVR: *mut u32 = 0xE000_E014 as *mut u32;
    const SYST_CVR: *mut u32 = 0xE000_E018 as *mut u32;

    fn set(port: usize, bit: u32, high: bool) {
        let reg = port + if high { SCR } else { CLR };
        unsafe { write_volatile(reg as *mut u32, bit) };
    }

    fn pause() {
        for _ in 0..38 {
            unsafe { core::arch::asm!("nop") };
        }
    }

    fn bits(byte: u8) {
        let mut mask = 0x80u8;
        while mask != 0 {
            set(A, SCK, false);
            set(A, SDA, byte & mask != 0);
            pause();
            set(A, SCK, true);
            pause();
            mask >>= 1;
        }
    }

    fn sda_output(output: bool) {
        unsafe {
            let cfg = read_volatile((A + CFGR) as *const u32) & !SDA_FIELD;
            write_volatile((A + CFGR) as *mut u32, cfg | if output { 1 << 6 } else { 0 });
            let pull = read_volatile((A + PULL) as *const u32) & !SDA_FIELD;
            write_volatile((A + PULL) as *mut u32, pull | if output { 0 } else { 1 << 6 });
        }
    }

    pub fn rf_write(addr: u8, value: u16) {
        set(C, LE, false);
        pause();
        bits(addr & 0x7F);
        bits((value >> 8) as u8);
        bits(value as u8);
        set(C, LE, true);
        pause();
        set(A, SCK, false);
    }

    pub fn rf_read(addr: u8) -> u16 {
        set(C, LE, false);
        pause();
        bits(addr | 0x80);
        set(A, SCK, false);
        pause();
        sda_output(false);
        pause();
        let mut data = 0u16;
        for _ in 0..16 {
            data <<= 1;
            set(A, SCK, true);
            if unsafe { read_volatile((A + IDT) as *const u32) } & SDA != 0 {
                data |= 1;
            }
            pause();
            set(A, SCK, false);
            pause();
        }
        sda_output(true);
        set(C, LE, true);
        pause();
        set(A, SDA, false);
        set(A, SCK, false);
        data
    }

    pub fn uart_set_rx_irq(enabled: bool) {
        unsafe {
            let c1 = read_volatile((USART1 + U_CTRL1) as *const u32);
            let next = if enabled { c1 | (1 << 5) } else { c1 & !(1 << 5) };
            write_volatile((USART1 + U_CTRL1) as *mut u32, next);
        }
    }

    pub fn uart_try_read() -> Option<u8> {
        unsafe {
            let sts = read_volatile((USART1 + U_STS) as *const u32);
            if sts & (1 << 5) != 0 {
                Some((read_volatile((USART1 + U_DT) as *const u32) & 0xFF) as u8)
            } else {
                if sts & (1 << 3) != 0 {
                    // Clear overrun error
                    let _ = read_volatile((USART1 + U_DT) as *const u32);
                }
                None
            }
        }
    }

    pub fn uart_write(b: u8) {
        unsafe {
            while read_volatile((USART1 + U_STS) as *const u32) & (1 << 7) == 0 {}
            write_volatile((USART1 + U_DT) as *mut u32, b as u32);
        }
    }

    pub fn syst_start() -> u32 {
        unsafe {
            write_volatile(SYST_CSR, 0);
            write_volatile(SYST_RVR, 0x00FF_FFFF);
            write_volatile(SYST_CVR, 0);
            write_volatile(SYST_CSR, 0x05); // 120 MHz core clock, enable, no IRQ
            read_volatile(SYST_CVR) & 0x00FF_FFFF
        }
    }

    pub fn syst_wait(prev: u32, ticks: u32) -> u32 {
        unsafe {
            while prev.wrapping_sub(read_volatile(SYST_CVR)) & 0x00FF_FFFF < ticks {}
        }
        prev.wrapping_sub(ticks) & 0x00FF_FFFF
    }

    pub fn syst_stop() {
        unsafe { write_volatile(SYST_CSR, 0); }
    }
}

#[cfg(not(target_os = "none"))]
mod hw {
    pub fn rf_write(_a: u8, _v: u16) {}
    pub fn rf_read(_a: u8) -> u16 { 0 }
    pub fn uart_set_rx_irq(_e: bool) {}
    pub fn uart_try_read() -> Option<u8> { None }
    pub fn uart_write(_b: u8) {}
    pub fn syst_start() -> u32 { 0 }
    pub fn syst_wait(_p: u32, _t: u32) -> u32 { 0 }
    pub fn syst_stop() {}
}

// Keys
const KIND_SINGLE: u8 = 2;
const KIND_REPEAT: u8 = 4;
const KEY_STAR: u8 = 10;
const KEY_POUND: u8 = 11;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;
const KEY_BAND: u8 = 18;

// Colors (HXZ Tactical Amber & Black)
const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const GRAY: u16 = 0x8410;
const GREEN: u16 = 0x07E0;
const RED: u16 = 0xF800;
const TITLE_BG: u16 = 0x2945;
const SELECT_BG: u16 = 0x6A40;
const AMBER: u16 = 0xFDC0;

const F5: u8 = 0;
const F6: u8 = 1;
const SCREEN_W: u16 = 160;
const VISIBLE_ROWS: usize = 7;
const ROW_Y: i16 = 39;
const ROW_H: i16 = 11;
const VALUE_X: i16 = 96;

// BK4819 registers
const R_INT: u8 = 0x02;
const R_STATUS: u8 = 0x0C;
const R_FILTER: u8 = 0x2B;
const R_STATE: u8 = 0x30;
const R_IRQ_EN: u8 = 0x3F;
const R_FSK: u8 = 0x58;
const R_CTRL: u8 = 0x59;
const R_SYNC1: u8 = 0x5A;
const R_SYNC2: u8 = 0x5B;
const R_CRC: u8 = 0x5C;
const R_SIZE: u8 = 0x5D;
const R_THRESH: u8 = 0x5E;
const R_FIFO: u8 = 0x5F;
const R_TONE_GAIN: u8 = 0x70;
const R_TONE_FREQ: u8 = 0x71;
const R_BAUD: u8 = 0x72;

const STATE_TX_TONE: u16 = 0xC3FA;
const TONE_MARK_1200: u16 = 12_389;
const TONE_SPACE_2200: u16 = 22_714;
const CYCLES_PER_BIT: u32 = 100_000; // 120 MHz / 1200 bps
const BAUD_1200_WORD: u16 = 0x3065;  // BK4819 1200 bps FSK/FFSK word

// KISS protocol bytes
const KISS_FEND: u8 = 0xC0;
const KISS_FESC: u8 = 0xDB;
const KISS_TFEND: u8 = 0xDC;
const KISS_TFESC: u8 = 0xDD;

// Flash storage addresses
const APRS_CFG_ADDR: u32 = 0x1F_7000; // Read user's callsign/SSID/lat/lon
const DIGI_CFG_ADDR: u32 = 0x1F_9000;
const DIGI_MAGIC: [u8; 4] = *b"DIG1";
const SETTINGS_BYTES: usize = 168;
const SAVE_MSG_100US: u32 = 15_000;

const FREQ_PRESETS: [u32; 4] = [144_390_000, 145_825_000, 144_800_000, 0];
const FREQ_NAMES: [&[u8]; 4] = [b"144.390 US", b"145.825 ISS", b"144.800 EU", b"MASTER VFO"];
const DIGI_NAMES: [&[u8]; 3] = [b"OFF", b"WIDE1 FILL", b"WIDE1+2"];
const ID_MINS: [u8; 4] = [0, 10, 15, 30];

const MAX_FRAME: usize = 148;
const DUP_SLOTS: usize = 6;
const DUP_TTL_100US: u32 = 300_000; // 30 seconds

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    DigiMode,
    KissUart,
    Freq,
    RxModem,
    Power,
    ToneGain,
    IdBeacon,
    SendTest,
}

const ROWS: [Row; 8] = [
    Row::DigiMode,
    Row::KissUart,
    Row::Freq,
    Row::RxModem,
    Row::Power,
    Row::ToneGain,
    Row::IdBeacon,
    Row::SendTest,
];

#[derive(Clone, Copy)]
struct Config {
    digi_mode: u8, // 0=OFF, 1=WIDE1 fill-in, 2=WIDE1+WIDE2
    kiss_en: bool, // Enable 115200-baud KISS serial TNC on USART1
    freq_idx: u8,  // 0..=3
    fsk_direct: bool, // false=FFSK 1200/2400 (Bell202 exp), true=Direct FSK 1200
    power: u8,     // 0=High, 1=Mid, 2=Low
    tone_gain: u8, // 20..=90
    id_idx: u8,    // 0..=3 index into ID_MINS
    tx_delay: u8,  // KISS TXDELAY (10 ms units, default 25 = 250 ms)
    slot_time: u8, // KISS SLOTTIME (10 ms units, default 2 = 20 ms CSMA step)
    tx_tail: u8,   // KISS TXTAIL (10 ms units, default 3 = 30 ms)
}

impl Config {
    const DEFAULT: Self = Config {
        digi_mode: 1,
        kiss_en: true,
        freq_idx: 0,
        fsk_direct: false,
        power: 2,
        tone_gain: 56,
        id_idx: 2, // 15 min ID beacon
        tx_delay: 25,
        slot_time: 2,
        tx_tail: 3,
    };

    fn to_bytes(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0..4].copy_from_slice(&DIGI_MAGIC);
        b[4] = self.digi_mode;
        b[5] = self.kiss_en as u8;
        b[6] = self.freq_idx;
        b[7] = self.fsk_direct as u8;
        b[8] = self.power;
        b[9] = self.tone_gain;
        b[10] = self.id_idx;
        b[11] = self.tx_delay;
        b[12] = self.slot_time;
        b[13] = self.tx_tail;
        let mut chk: u8 = 0x6D;
        for i in 0..15 { chk = chk.wrapping_add(b[i]); }
        b[15] = chk;
        b
    }

    fn from_bytes(b: &[u8; 16]) -> Option<Self> {
        if b[0..4] != DIGI_MAGIC { return None; }
        let mut chk: u8 = 0x6D;
        for i in 0..15 { chk = chk.wrapping_add(b[i]); }
        if b[15] != chk { return None; }
        Some(Config {
            digi_mode: b[4].min(2),
            kiss_en: b[5] != 0,
            freq_idx: b[6].min(3),
            fsk_direct: b[7] != 0,
            power: b[8].min(2),
            tone_gain: b[9].clamp(20, 90),
            id_idx: b[10].min(3),
            tx_delay: if b[11] == 0 { 25 } else { b[11].clamp(5, 100) },
            slot_time: if b[12] == 0 { 2 } else { b[12].clamp(1, 50) },
            tx_tail: if b[13] == 0 { 3 } else { b[13].clamp(1, 50) },
        })
    }
}

const CLEAN_OFFS: [usize; 7] = [1, 5, 6, 9, 10, 15, 18];

struct State {
    master_hz: u32,
    cfg: Config,
    call: [u8; 6],
    call_len: u8,
    ssid: u8,
    lat_1e4: i32,
    lon_1e4: i32,
    sel: usize,
    scroll: usize,
    saved_7: [u8; 7],
    has_saved_settings: bool,
    rx_count: u16,
    digi_count: u16,
    kiss_tx_count: u16,
    last_heard: [u8; 16],
    last_len: u8,
    dup_hashes: [u32; DUP_SLOTS],
    dup_ages: [u32; DUP_SLOTS],
    dup_next: usize,
    id_100us: u32,
    save_banner: u32,
    tx_active: bool,
    sync_flash: u32,
    sync_pol: bool,
    sync_age: u32,
    full_dirty: bool,
    header_dirty: bool,
    list_dirty: bool,
    footer_dirty: bool,
}

static mut STATE: State = State {
    master_hz: 144_390_000,
    cfg: Config::DEFAULT,
    call: *b"N0CALL",
    call_len: 6,
    ssid: 1,
    lat_1e4: 0,
    lon_1e4: 0,
    sel: 0,
    scroll: 0,
    saved_7: [0; 7],
    has_saved_settings: false,
    rx_count: 0,
    digi_count: 0,
    kiss_tx_count: 0,
    last_heard: *b"LISTENING...    ",
    last_len: 12,
    dup_hashes: [0; DUP_SLOTS],
    dup_ages: [0; DUP_SLOTS],
    dup_next: 0,
    id_100us: 0,
    save_banner: 0,
    tx_active: false,
    sync_flash: 0,
    sync_pol: false,
    sync_age: 0,
    full_dirty: true,
    header_dirty: true,
    list_dirty: true,
    footer_dirty: true,
};

fn st() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}

pub fn entry(api: &Api, ev: AppEvent) -> AppResult {
    match ev {
        AppEvent::Enter => enter(api),
        AppEvent::Key { id, kind } => key(api, id, kind),
        AppEvent::Tick { dt_100us } => tick(api, dt_100us),
        AppEvent::Draw => draw(api),
        AppEvent::Leave => {
            leave(api);
            AppResult::Continue
        }
    }
}

fn active_freq(s: &State) -> u32 {
    let p = FREQ_PRESETS[s.cfg.freq_idx as usize & 3];
    if p == 0 { s.master_hz } else { p }
}

fn arm_fsk_rx(api: &Api) {
    let s = st();
    let hz = active_freq(s);
    (api.set_modulation)(0);
    (api.set_rx_freq)(hz);
    (api.set_tx_freq)(hz);
    (api.set_bandwidth)(true);
    (api.set_power)(s.cfg.power);
    (api.set_subaudio_rx)(0);
    (api.set_subaudio_tx)(0);
    (api.set_sql_level)(0);
    (api.enter_rx)();
    (api.set_holds_rx)(false);
    (api.set_af_out)(false);

    // Disable RX voice filters that distort 1200/2200 Hz tones
    hw::rf_write(R_FILTER, 0x0700);
    hw::rf_write(R_TONE_GAIN, (1 << 7) | 96);
    // REG_58: FFSK 1200/2400 RX (0x1321) or direct FSK 1200 (0x0301, proven in textapp)
    hw::rf_write(R_FSK, if s.cfg.fsk_direct { 0x0301 } else { 0x1321 });
    hw::rf_write(R_BAUD, BAUD_1200_WORD);
    // AX.25 0x7E flags after NRZI encoding are 0x01010101 or 0xFEFEFEFE on the air!
    let sync_word: u16 = if s.sync_pol { 0xFEFE } else { 0x0101 };
    hw::rf_write(R_SYNC1, sync_word);
    hw::rf_write(R_SYNC2, sync_word);
    hw::rf_write(R_CRC, 0x5625); // Disable HW CRC while preserving BK4819 FSK bias bits
    hw::rf_write(R_SIZE, 128u16 << 8);
    hw::rf_write(R_THRESH, (64 << 3) | 1); // Interrupt on every 1 received word
    // Clear RX FIFO, then enable RX (4-byte sync = 0x0008 for zero static false-triggers)
    hw::rf_write(R_CTRL, 0x4008);
    hw::rf_write(R_CTRL, 0x0008);
    hw::rf_write(R_INT, 0x0000);
    hw::rf_write(R_IRQ_EN, (1 << 13) | (1 << 12) | (1 << 1)); // RX_DONE | ALMOST_FULL | SYNC
    hw::rf_write(R_CTRL, 0x1008);
}

fn load_aprs_identity(api: &Api, s: &mut State) {
    let mut b = [0u8; 32];
    if (api.nor_read)(APRS_CFG_ADDR, b.as_mut_ptr(), 32) && b[0..4] == *b"APR1" {
        let mut chk: u8 = 0xA5;
        for i in 0..31 { chk = chk.wrapping_add(b[i]); }
        if b[31] == chk {
            s.call.copy_from_slice(&b[5..11]);
            s.call_len = b[11].min(6);
            s.ssid = b[12].min(15);
            s.lat_1e4 = i32::from_le_bytes([b[15], b[16], b[17], b[18]]);
            s.lon_1e4 = i32::from_le_bytes([b[19], b[20], b[21], b[22]]);
        }
    }
}

fn enter(api: &Api) -> AppResult {
    let s = st();
    s.master_hz = (api.get_master_freq)();

    let mut clean = [0u8; SETTINGS_BYTES];
    s.has_saved_settings = (api.settings_read)(clean.as_mut_ptr(), SETTINGS_BYTES as u16);
    if s.has_saved_settings {
        for (i, &off) in CLEAN_OFFS.iter().enumerate() {
            s.saved_7[i] = clean[off];
            clean[off] = 0;
        }
        (api.settings_preview)(clean.as_ptr(), SETTINGS_BYTES as u16);
    }

    load_aprs_identity(api, s);

    let mut dbuf = [0u8; 16];
    s.cfg = if (api.nor_read)(DIGI_CFG_ADDR, dbuf.as_mut_ptr(), 16) {
        Config::from_bytes(&dbuf).unwrap_or(Config::DEFAULT)
    } else {
        Config::DEFAULT
    };

    (api.set_tx_enabled)(false);
    (api.set_backlight_hold)(true);
    hw::uart_set_rx_irq(!s.cfg.kiss_en);

    s.sel = 0;
    s.scroll = 0;
    s.rx_count = 0;
    s.digi_count = 0;
    s.kiss_tx_count = 0;
    s.id_100us = 0;
    s.save_banner = 0;
    s.tx_active = false;
    s.sync_flash = 0;
    s.full_dirty = true;
    s.header_dirty = true;
    s.list_dirty = true;
    s.footer_dirty = true;

    arm_fsk_rx(api);
    AppResult::Continue
}

fn leave(api: &Api) {
    let s = st();
    hw::rf_write(R_FSK, 0x0000);
    hw::rf_write(R_IRQ_EN, 0x0000);
    hw::rf_write(R_FILTER, 0x0000);
    hw::uart_set_rx_irq(true); // Always restore CPS serial RX interrupt on exit!
    (api.set_tx_enabled)(false);
    if s.has_saved_settings {
        let mut rest = [0u8; SETTINGS_BYTES];
        if (api.settings_read)(rest.as_mut_ptr(), SETTINGS_BYTES as u16) {
            for (i, &off) in CLEAN_OFFS.iter().enumerate() {
                rest[off] = s.saved_7[i];
            }
            (api.settings_preview)(rest.as_ptr(), SETTINGS_BYTES as u16);
        }
    }
    (api.enter_rx)();
}

// --- AX.25 CRC-16, KISS Serial, and Bell 202 TX ---

fn ax25_crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= byte as u16;
        for _ in 0..8 {
            if crc & 1 != 0 { crc = (crc >> 1) ^ 0x8408; } else { crc >>= 1; }
        }
    }
    crc ^ 0xFFFF
}

fn kiss_send_frame(ax25_no_fcs: &[u8]) {
    hw::uart_write(KISS_FEND);
    hw::uart_write(0x00); // Port 0, Data frame
    for &b in ax25_no_fcs {
        if b == KISS_FEND {
            hw::uart_write(KISS_FESC);
            hw::uart_write(KISS_TFEND);
        } else if b == KISS_FESC {
            hw::uart_write(KISS_FESC);
            hw::uart_write(KISS_TFESC);
        } else {
            hw::uart_write(b);
        }
    }
    hw::uart_write(KISS_FEND);
}

/// Transmit an AX.25 frame (without FCS; FCS is computed and appended here) in
/// crystal-timed 1200-baud Bell 202 AFSK after checking clear channel (CSMA).
fn transmit_ax25(api: &Api, frame_no_fcs: &[u8]) {
    let s = st();
    if frame_no_fcs.len() < 16 || frame_no_fcs.len() + 2 > MAX_FRAME {
        return;
    }

    // CSMA: wait for channel to go quiet using configured KISS SLOTTIME (10 ms units)
    let slot_ms = (s.cfg.slot_time as u32).clamp(1, 50) * 10;
    for _ in 0..40 {
        if (api.read_rssi)() < 75 {
            break;
        }
        (api.delay_ms)(slot_ms);
    }

    let mut buf = [0u8; MAX_FRAME];
    let n = frame_no_fcs.len();
    buf[..n].copy_from_slice(frame_no_fcs);
    let fcs = ax25_crc16(&buf[..n]);
    buf[n] = (fcs & 0xFF) as u8;
    buf[n + 1] = (fcs >> 8) as u8;
    let total = n + 2;

    let hz = active_freq(s);
    hw::rf_write(R_FSK, 0x0000);
    hw::rf_write(R_IRQ_EN, 0x0000);
    (api.set_modulation)(0);
    (api.set_tx_freq)(hz);
    (api.set_bandwidth)(true);
    (api.set_power)(s.cfg.power);
    (api.set_subaudio_tx)(0);
    (api.set_tx_enabled)(true);
    (api.set_ptt)(true);
    if (api.tx_state)() & 1 == 0 {
        (api.set_tx_enabled)(false);
        arm_fsk_rx(api);
        return;
    }
    s.tx_active = true;
    text(api, 124, 1, b"   TX", RED, TITLE_BG, F6);

    // Flat TX Bell 202 AFSK: bypass TX pre-emphasis/HPF, set tone gain,
    // reset REG_30 to 0 before STATE_TX_TONE (required by BK4819!).
    hw::rf_write(R_FILTER, 0x0005);
    hw::rf_write(R_TONE_GAIN, 0x8000 | ((s.cfg.tone_gain as u16) << 8));
    hw::rf_write(R_STATE, 0x0000);
    hw::rf_write(R_STATE, STATE_TX_TONE);
    hw::rf_write(R_TONE_FREQ, TONE_MARK_1200);
    (api.delay_ms)(20);

    let mut tick_ref = hw::syst_start();
    let mut mark = true;
    let mut ones = 0u8;

    let send_bit = |bit: u8, mark: &mut bool, tick_ref: &mut u32| {
        if bit == 0 {
            *mark = !*mark;
            hw::rf_write(R_TONE_FREQ, if *mark { TONE_MARK_1200 } else { TONE_SPACE_2200 });
        }
        *tick_ref = hw::syst_wait(*tick_ref, CYCLES_PER_BIT);
    };

    let send_flags = |count: u16, mark: &mut bool, tick_ref: &mut u32| {
        for _ in 0..count {
            let mut b = 0x7Eu8;
            for _ in 0..8 { send_bit(b & 1, mark, tick_ref); b >>= 1; }
        }
    };

    // 1 HDLC flag = 8 bits @ 1200 bps = 6.67 ms -> flags = tx_delay(10ms) * 3 / 2
    let pre_flags = ((s.cfg.tx_delay as u16).clamp(5, 100) * 3) / 2;
    send_flags(pre_flags, &mut mark, &mut tick_ref);
    for i in 0..total {
        let mut b = buf[i];
        for _ in 0..8 {
            let bit = b & 1;
            b >>= 1;
            send_bit(bit, &mut mark, &mut tick_ref);
            if bit == 1 {
                ones += 1;
                if ones == 5 { send_bit(0, &mut mark, &mut tick_ref); ones = 0; }
            } else {
                ones = 0;
            }
        }
    }
    let tail_flags = (((s.cfg.tx_tail as u16).clamp(1, 50) * 3) / 2).max(2);
    send_flags(tail_flags, &mut mark, &mut tick_ref);
    hw::syst_stop();

    hw::rf_write(R_TONE_GAIN, 0x0000);
    hw::rf_write(R_TONE_FREQ, 0x0000);
    (api.set_ptt)(false);
    (api.set_tx_enabled)(false);
    s.tx_active = false;
    s.header_dirty = true;
    arm_fsk_rx(api);
}

// --- Digipeater Logic (New n-N Paradigm + 30s Duplicate Suppression) ---

fn hash_packet(frame: &[u8]) -> u32 {
    // Hash destination + source + info field (ignore digi path so looped hops match)
    let mut h: u32 = 0x811C_9DC5;
    for &b in &frame[..14.min(frame.len())] {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    // Find end of address list (LSB == 1)
    let mut pos = 13usize;
    while pos < frame.len() && (frame[pos] & 1) == 0 {
        pos += 7;
    }
    if pos + 1 < frame.len() {
        for &b in &frame[pos + 1..] {
            h ^= b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
    }
    h | 1
}

fn is_duplicate_or_remember(s: &mut State, h: u32) -> bool {
    for i in 0..DUP_SLOTS {
        if s.dup_hashes[i] == h && s.dup_ages[i] > 0 {
            return true;
        }
    }
    let idx = s.dup_next % DUP_SLOTS;
    s.dup_hashes[idx] = h;
    s.dup_ages[idx] = DUP_TTL_100US;
    s.dup_next = (idx + 1) % DUP_SLOTS;
    false
}

fn call_matches_shifted(field7: &[u8], ascii: &[u8]) -> bool {
    for i in 0..6 {
        let want = if i < ascii.len() { ascii[i] } else { b' ' };
        if (field7[i] >> 1) != want {
            return false;
        }
    }
    true
}

fn write_shifted_call(dst: &mut [u8], call: &[u8], ssid: u8, h_bit: bool, last: bool) {
    for i in 0..6 {
        let ch = if i < call.len() && call[i] != 0 { call[i] } else { b' ' };
        dst[i] = ch << 1;
    }
    dst[6] = 0x60 | ((ssid & 0x0F) << 1) | if h_bit { 0x80 } else { 0 } | if last { 1 } else { 0 };
}

fn handle_valid_rx_frame(api: &Api, frame_no_fcs: &[u8]) {
    let s = st();
    if frame_no_fcs.len() < 16 {
        return;
    }
    s.rx_count = s.rx_count.wrapping_add(1);

    // Record source callsign on screen
    let mut lh = [b' '; 16];
    let mut n = 0usize;
    for i in 0..6 {
        let c = frame_no_fcs[7 + i] >> 1;
        if c > b' ' && c < 0x7F { lh[n] = c; n += 1; }
    }
    let src_ssid = (frame_no_fcs[13] >> 1) & 0x0F;
    if src_ssid > 0 {
        lh[n] = b'-'; n += 1;
        if src_ssid >= 10 { lh[n] = b'0' + src_ssid / 10; n += 1; }
        lh[n] = b'0' + src_ssid % 10; n += 1;
    }
    s.last_heard = lh;
    s.last_len = n as u8;
    s.header_dirty = true;

    // 1. Emit KISS frame over USART1 to PC/Pi iGate
    if s.cfg.kiss_en {
        kiss_send_frame(frame_no_fcs);
    }

    // 2. Smart WIDEn-N Digipeater
    if s.cfg.digi_mode == 0 {
        return;
    }
    // Don't digipeat our own callsign
    let my_call_buf = s.call;
    let my_call = &my_call_buf[..s.call_len as usize];
    if call_matches_shifted(&frame_no_fcs[7..14], my_call) {
        return;
    }
    let h = hash_packet(frame_no_fcs);
    if is_duplicate_or_remember(s, h) {
        return;
    }

    // Find first unused digipeater slot (starts at offset 14 if src byte 13 has LSB==0)
    if frame_no_fcs[13] & 1 != 0 {
        return; // Direct packet, no digi path
    }
    let mut off = 14usize;
    while off + 7 <= frame_no_fcs.len() {
        let ctrl = frame_no_fcs[off + 6];
        let used = (ctrl & 0x80) != 0;
        let is_last = (ctrl & 1) != 0;
        if !used {
            let ssid = (ctrl >> 1) & 0x0F;
            let is_wide1 = call_matches_shifted(&frame_no_fcs[off..off + 7], b"WIDE1") && ssid >= 1;
            let is_wide2 = s.cfg.digi_mode == 2
                && call_matches_shifted(&frame_no_fcs[off..off + 7], b"WIDE2")
                && ssid >= 1;
            if is_wide1 || is_wide2 {
                let mut out = [0u8; MAX_FRAME];
                let mut olen = frame_no_fcs.len();
                out[..olen].copy_from_slice(frame_no_fcs);
                let new_ssid = ssid - 1;
                if new_ssid == 0 {
                    // Replace WIDEn-1 in place with our callsign* (H-bit set)
                    write_shifted_call(&mut out[off..off + 7], my_call, s.ssid, true, is_last);
                } else if olen + 7 <= MAX_FRAME - 2 {
                    // Decrement WIDEn-N and insert our callsign* ahead of it
                    out[off + 6] = (ctrl & !0x1E) | (new_ssid << 1);
                    for j in (off..olen).rev() {
                        out[j + 7] = out[j];
                    }
                    write_shifted_call(&mut out[off..off + 7], my_call, s.ssid, true, false);
                    olen += 7;
                }
                s.digi_count = s.digi_count.wrapping_add(1);
                s.header_dirty = true;
                transmit_ax25(api, &out[..olen]);
            }
            return;
        }
        if is_last { break; }
        off += 7;
    }
}

/// Try decoding raw FIFO bytes using NRZI + HDLC un-stuffing + AX.25 CRC-16.
fn try_decode_raw(api: &Api, raw: &[u8], msb_first: bool) -> bool {
    let mut frame = [0u8; MAX_FRAME];
    let mut flen = 0usize;
    let mut cur_byte = 0u8;
    let mut bit_pos = 0u8;
    let mut ones = 0u8;
    let mut prev_lvl = false;
    let mut in_frame = true; // We synced on 0x7E7E

    for &b in raw {
        for i in 0..8u8 {
            let shift = if msb_first { 7 - i } else { i };
            let lvl = ((b >> shift) & 1) != 0;
            let bit: u8 = if lvl == prev_lvl { 1 } else { 0 };
            prev_lvl = lvl;

            if bit == 1 {
                ones += 1;
                if ones >= 7 {
                    in_frame = false;
                    flen = 0; bit_pos = 0; cur_byte = 0;
                } else if in_frame {
                    cur_byte |= 1 << bit_pos;
                    bit_pos += 1;
                    if bit_pos == 8 {
                        if flen < MAX_FRAME { frame[flen] = cur_byte; flen += 1; }
                        cur_byte = 0; bit_pos = 0;
                    }
                }
            } else {
                if ones == 6 {
                    // 0x7E HDLC Flag!
                    if in_frame && flen >= 18 {
                        let got_fcs = u16::from_le_bytes([frame[flen - 2], frame[flen - 1]]);
                        if ax25_crc16(&frame[..flen - 2]) == got_fcs {
                            handle_valid_rx_frame(api, &frame[..flen - 2]);
                            return true;
                        }
                    }
                    in_frame = true;
                    flen = 0; bit_pos = 0; cur_byte = 0;
                } else if ones == 5 {
                    // HDLC stuffed 0 bit — drop it
                } else if in_frame {
                    bit_pos += 1;
                    if bit_pos == 8 {
                        if flen < MAX_FRAME { frame[flen] = cur_byte; flen += 1; }
                        cur_byte = 0; bit_pos = 0;
                    }
                }
                ones = 0;
            }
        }
    }
    false
}

fn poll_rf_fifo(api: &Api) {
    let s = st();
    if hw::rf_read(R_STATUS) & 1 == 0 {
        return;
    }
    // BK4819 requires writing 0 to R_INT *before* reading R_INT to latch flags!
    hw::rf_write(R_INT, 0x0000);
    let irq = hw::rf_read(R_INT);
    if irq & ((1 << 1) | (1 << 12) | (1 << 13)) == 0 {
        return;
    }
    s.sync_flash = 5_000;
    s.header_dirty = true;

    // Drain incoming packet bytes and decode immediately once the closing 0x7E
    // + valid CRC-16 arrives (avoids waiting ~600 ms for trailing static to fill 144 B).
    let mut raw = [0u8; 144];
    let mut n = 0usize;
    let mut f = irq;
    let mut idle_ms = 0u16;
    let mut decoded = false;
    while n + 2 <= raw.len() && idle_ms < 50 {
        if f & ((1 << 12) | (1 << 13)) != 0 {
            let w = hw::rf_read(R_FIFO);
            raw[n] = (w & 0xFF) as u8;
            raw[n + 1] = (w >> 8) as u8;
            n += 2;
            idle_ms = 0;
            f = 0;
            if n >= 22 && (n & 3) == 0 {
                if try_decode_raw(api, &raw[..n], true) || try_decode_raw(api, &raw[..n], false) {
                    decoded = true;
                    break;
                }
            }
        } else if hw::rf_read(R_STATUS) & 1 != 0 {
            hw::rf_write(R_INT, 0x0000);
            f = hw::rf_read(R_INT);
            continue;
        } else {
            (api.delay_ms)(1);
            idle_ms += 1;
        }
    }
    if !decoded && n >= 20 {
        if !try_decode_raw(api, &raw[..n], true) {
            let _ = try_decode_raw(api, &raw[..n], false);
        }
    }
    // Re-arm RX FIFO cleanly (4-byte sync)
    hw::rf_write(R_CTRL, 0x4008);
    hw::rf_write(R_CTRL, 0x0008);
    hw::rf_write(R_INT, 0x0000);
    hw::rf_write(R_CTRL, 0x1008);
}

fn poll_kiss_uart(api: &Api) {
    let s = st();
    if !s.cfg.kiss_en {
        return;
    }
    let Some(first) = hw::uart_try_read() else { return; };
    if first != KISS_FEND {
        return;
    }

    // Tight 115200-baud KISS frame capture (~110 ms idle timeout for guaranteed PC wake capture)
    let mut buf = [0u8; MAX_FRAME];
    let mut n = 0usize;
    let mut in_esc = false;
    let mut got_cmd = false;
    let mut cmd = 0u8;
    let mut idle_loops = 0u32;

    while idle_loops < 2_000_000 {
        if let Some(b) = hw::uart_try_read() {
            idle_loops = 0;
            if b == KISS_FEND {
                if got_cmd {
                    let c = cmd & 0x0F;
                    if c == 0 && n >= 16 {
                        s.kiss_tx_count = s.kiss_tx_count.wrapping_add(1);
                        s.header_dirty = true;
                        transmit_ax25(api, &buf[..n]);
                        return;
                    } else if c == 1 && n >= 1 {
                        s.cfg.tx_delay = buf[0].clamp(5, 100);
                        return;
                    } else if c == 3 && n >= 1 {
                        s.cfg.slot_time = buf[0].clamp(1, 50);
                        return;
                    } else if c == 4 && n >= 1 {
                        s.cfg.tx_tail = buf[0].clamp(1, 50);
                        return;
                    } else if c == 6 && n >= 1 {
                        match buf[0] {
                            1 if n >= 2 => s.cfg.digi_mode = buf[1].min(2),
                            2 if n >= 2 => s.cfg.power = buf[1].min(2),
                            3 if n >= 2 => s.cfg.tone_gain = buf[1].clamp(20, 90),
                            4 if n >= 2 => { s.cfg.freq_idx = buf[1].min(3); arm_fsk_rx(api); }
                            5 if n >= 2 => { s.cfg.fsk_direct = buf[1] != 0; arm_fsk_rx(api); }
                            0x10 => send_id_beacon(api),
                            0x11 => save_cfg(api),
                            _ => {}
                        }
                        s.header_dirty = true;
                        s.list_dirty = true;
                        return;
                    }
                }
                // Leading FEND — stay ready for frame body
                got_cmd = false;
                n = 0;
                in_esc = false;
                continue;
            }
            let val = if in_esc {
                in_esc = false;
                if b == KISS_TFEND { KISS_FEND }
                else if b == KISS_TFESC { KISS_FESC }
                else { b }
            } else if b == KISS_FESC {
                in_esc = true;
                continue;
            } else {
                b
            };
            if !got_cmd {
                cmd = val;
                got_cmd = true;
            } else if n < MAX_FRAME - 2 {
                buf[n] = val;
                n += 1;
            }
        } else {
            idle_loops += 1;
        }
    }
}

fn push_two_digits(out: &mut [u8], pos: &mut usize, v: u32) {
    out[*pos] = b'0' + ((v / 10) % 10) as u8;
    out[*pos + 1] = b'0' + (v % 10) as u8;
    *pos += 2;
}

fn send_id_beacon(api: &Api) {
    let s = st();
    let mut frame = [0u8; 96];
    let mut n = 0usize;
    write_shifted_call(&mut frame[0..7], b"APZ001", 0, false, false);
    n += 7;
    write_shifted_call(&mut frame[n..n + 7], &s.call[..s.call_len as usize], s.ssid, false, false);
    n += 7;
    write_shifted_call(&mut frame[n..n + 7], b"WIDE1", 1, false, true);
    n += 7;
    frame[n] = 0x03; n += 1;
    frame[n] = 0xF0; n += 1;
    frame[n] = b'!'; n += 1;

    let lat_abs = s.lat_1e4.unsigned_abs();
    let lat_min_100 = (lat_abs % 10_000) * 60 / 100;
    push_two_digits(&mut frame, &mut n, lat_abs / 10_000);
    push_two_digits(&mut frame, &mut n, lat_min_100 / 100);
    frame[n] = b'.'; n += 1;
    push_two_digits(&mut frame, &mut n, lat_min_100 % 100);
    frame[n] = if s.lat_1e4 >= 0 { b'N' } else { b'S' }; n += 1;
    frame[n] = b'/'; n += 1;

    let lon_abs = s.lon_1e4.unsigned_abs();
    let lon_min_100 = (lon_abs % 10_000) * 60 / 100;
    frame[n] = b'0' + ((lon_abs / 1_000_000) % 10) as u8; n += 1;
    push_two_digits(&mut frame, &mut n, (lon_abs / 10_000) % 100);
    push_two_digits(&mut frame, &mut n, lon_min_100 / 100);
    frame[n] = b'.'; n += 1;
    push_two_digits(&mut frame, &mut n, lon_min_100 % 100);
    frame[n] = if s.lon_1e4 >= 0 { b'E' } else { b'W' }; n += 1;
    frame[n] = b'#'; n += 1; // Official APRS Digipeater green star symbol

    for &c in b"HXZ DIGI/KISS" {
        frame[n] = c; n += 1;
    }

    transmit_ax25(api, &frame[..n]);
}

fn tick(api: &Api, dt_100us: u32) -> AppResult {
    let s = st();
    // Age duplicate cache
    for age in s.dup_ages.iter_mut() {
        *age = age.saturating_sub(dt_100us);
    }

    poll_kiss_uart(api);
    poll_rf_fifo(api);

    // Alternate NRZI preamble sync polarity (0x0101 vs 0xFEFE) every 50 ms
    // so both Mark-first and Space-first 0x7E preambles lock within ~80 ms.
    s.sync_age += dt_100us;
    if s.sync_age >= 500 {
        s.sync_age = 0;
        s.sync_pol = !s.sync_pol;
        let w: u16 = if s.sync_pol { 0xFEFE } else { 0x0101 };
        hw::rf_write(R_SYNC1, w);
        hw::rf_write(R_SYNC2, w);
    }

    let mins = ID_MINS[s.cfg.id_idx as usize & 3];
    if mins > 0 {
        s.id_100us += dt_100us;
        if s.id_100us >= mins as u32 * 600_000 {
            s.id_100us = 0;
            send_id_beacon(api);
        }
    }

    if s.sync_flash > 0 {
        s.sync_flash = s.sync_flash.saturating_sub(dt_100us);
        if s.sync_flash == 0 { s.header_dirty = true; }
    }
    if s.save_banner > 0 {
        s.save_banner = s.save_banner.saturating_sub(dt_100us);
        if s.save_banner == 0 { s.header_dirty = true; }
    }
    AppResult::Continue
}

fn save_cfg(api: &Api) {
    let s = st();
    let b = s.cfg.to_bytes();
    if (api.nor_erase_sector)(DIGI_CFG_ADDR) {
        let _ = (api.nor_write)(DIGI_CFG_ADDR, b.as_ptr(), b.len() as u32);
        s.save_banner = SAVE_MSG_100US;
        s.header_dirty = true;
    }
}

fn ensure_visible(s: &mut State) {
    if s.sel < s.scroll { s.scroll = s.sel; }
    else if s.sel >= s.scroll + VISIBLE_ROWS { s.scroll = s.sel + 1 - VISIBLE_ROWS; }
}

fn step_row(api: &Api, row: Row, up: bool) {
    let s = st();
    let c = &mut s.cfg;
    match row {
        Row::DigiMode => c.digi_mode = if up { (c.digi_mode + 1) % 3 } else { (c.digi_mode + 2) % 3 },
        Row::KissUart => {
            c.kiss_en = !c.kiss_en;
            hw::uart_set_rx_irq(!c.kiss_en);
        }
        Row::Freq => {
            c.freq_idx = if up { (c.freq_idx + 1) % 4 } else { (c.freq_idx + 3) % 4 };
            arm_fsk_rx(api);
        }
        Row::RxModem => {
            c.fsk_direct = !c.fsk_direct;
            arm_fsk_rx(api);
        }
        Row::Power => {
            c.power = match (c.power, up) {
                (2, true) => 1, (1, true) => 0, (0, true) => 2,
                (2, false) => 0, (0, false) => 1, _ => 2,
            };
        }
        Row::ToneGain => {
            c.tone_gain = if up { (c.tone_gain + 2).min(90) } else { c.tone_gain.saturating_sub(2).max(20) };
        }
        Row::IdBeacon => {
            c.id_idx = if up { (c.id_idx + 1) % 4 } else { (c.id_idx + 3) % 4 };
            s.id_100us = 0;
        }
        Row::SendTest => {
            if up { send_id_beacon(api); }
        }
    }
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    if kind != KIND_SINGLE && kind != KIND_REPEAT {
        return AppResult::Continue;
    }
    let s = st();
    let row = ROWS[s.sel];
    match id {
        KEY_UP => { s.sel = (s.sel + ROWS.len() - 1) % ROWS.len(); ensure_visible(s); }
        KEY_DOWN => { s.sel = (s.sel + 1) % ROWS.len(); ensure_visible(s); }
        KEY_POUND => step_row(api, row, true),
        KEY_STAR => step_row(api, row, false),
        KEY_BAND if kind == KIND_SINGLE => send_id_beacon(api),
        KEY_MENU if kind == KIND_SINGLE => {
            if row == Row::SendTest { send_id_beacon(api); } else { save_cfg(api); }
        }
        KEY_EXIT if kind == KIND_SINGLE => {
            leave(api);
            return AppResult::Exit;
        }
        _ => return AppResult::Continue,
    }
    s.header_dirty = true;
    s.list_dirty = true;
    AppResult::Continue
}

// --- UI ---

struct Buf { b: [u8; 28], n: usize }
impl Buf {
    fn new() -> Self { Buf { b: [0; 28], n: 0 } }
    fn s(&mut self, t: &[u8]) {
        for &c in t { if self.n < self.b.len() { self.b[self.n] = c; self.n += 1; } }
    }
    fn pad(&mut self, target: usize) {
        while self.n < target && self.n < self.b.len() { self.b[self.n] = b' '; self.n += 1; }
    }
    fn u(&mut self, mut v: u32) {
        let mut tmp = [0u8; 10];
        let mut i = tmp.len();
        loop { i -= 1; tmp[i] = b'0' + (v % 10) as u8; v /= 10; if v == 0 { break; } }
        self.s(&tmp[i..]);
    }
}

fn text(api: &Api, x: i16, y: i16, s: &[u8], fg: u16, bg: u16, font: u8) {
    (api.draw_text)(x, y, s.as_ptr(), s.len() as u16, fg, bg, font);
}

fn row_label(row: Row) -> &'static [u8] {
    match row {
        Row::DigiMode => b"DIGI MODE",
        Row::KissUart => b"KISS 115200",
        Row::Freq => b"APRS FREQ",
        Row::RxModem => b"RX MODEM",
        Row::Power => b"TX POWER",
        Row::ToneGain => b"AFSK GAIN",
        Row::IdBeacon => b"ID BEACON",
        Row::SendTest => b"SEND ID/TEST",
    }
}

fn format_val(row: Row, s: &State, b: &mut Buf) {
    let c = &s.cfg;
    match row {
        Row::DigiMode => b.s(DIGI_NAMES[c.digi_mode as usize % 3]),
        Row::KissUart => b.s(if c.kiss_en { b"ON (K1)" } else { b"OFF" }),
        Row::Freq => b.s(FREQ_NAMES[c.freq_idx as usize & 3]),
        Row::RxModem => b.s(if c.fsk_direct { b"FSK 1200" } else { b"FFSK EXP" }),
        Row::Power => b.s(match c.power { 0 => b"HIGH", 1 => b"MID", _ => b"LOW" }),
        Row::ToneGain => b.u(c.tone_gain as u32),
        Row::IdBeacon => {
            let m = ID_MINS[c.id_idx as usize & 3];
            if m == 0 { b.s(b"OFF"); } else { b.u(m as u32); b.s(b" MIN"); }
        }
        Row::SendTest => b.s(b"PRESS MENU"),
    }
}

fn draw(api: &Api) -> AppResult {
    let s = st();
    if !s.full_dirty && !s.header_dirty && !s.list_dirty && !s.footer_dirty {
        return AppResult::Continue;
    }

    if s.full_dirty {
        s.full_dirty = false;
        (api.fill_rect)(0, 0, SCREEN_W, 128, BLACK);
        (api.fill_rect)(0, 0, SCREEN_W, 12, TITLE_BG);
        (api.fill_rect)(0, 12, SCREEN_W, 1, AMBER);
        text(api, 4, 1, b"HXZ APRS DIGI", AMBER, TITLE_BG, F6);
    }

    if s.header_dirty {
        s.header_dirty = false;
        let (badge, bfg): (&[u8], u16) = if s.save_banner > 0 {
            (b"SAVED", AMBER)
        } else if s.tx_active {
            (b"   TX", RED)
        } else if s.sync_flash > 0 {
            (b" SYNC", AMBER)
        } else {
            (b"  MON", GREEN)
        };
        text(api, 124, 1, badge, bfg, TITLE_BG, F6);

        // Line 1: Freq + Counters (RX / DG / KS)
        let mut f = [0u8; 12];
        let fn_ = (api.fmt_freq)(active_freq(s), f.as_mut_ptr()) as usize;
        let mut l1 = Buf::new();
        l1.s(&f[..fn_.min(8)]);
        l1.s(b" R:"); l1.u(s.rx_count as u32);
        l1.s(b" D:"); l1.u(s.digi_count as u32);
        l1.s(b" K:"); l1.u(s.kiss_tx_count as u32);
        l1.pad(28);
        text(api, 4, 15, &l1.b[..28], WHITE, BLACK, F5);

        // Line 2: Callsign + Last Heard
        let mut l2 = Buf::new();
        l2.s(&s.call[..s.call_len as usize]);
        l2.s(b"-"); l2.u(s.ssid as u32);
        l2.s(b" > ");
        l2.s(&s.last_heard[..s.last_len as usize]);
        l2.pad(28);
        text(api, 4, 26, &l2.b[..28], AMBER, BLACK, F5);
    }

    if s.list_dirty {
        s.list_dirty = false;
        for vis in 0..VISIBLE_ROWS {
            let idx = s.scroll + vis;
            let y = ROW_Y + vis as i16 * ROW_H;
            if idx >= ROWS.len() {
                (api.fill_rect)(0, y, SCREEN_W, ROW_H as u16, BLACK);
                continue;
            }
            let row = ROWS[idx];
            let bg = if idx == s.sel { SELECT_BG } else { BLACK };
            let mut lb = Buf::new();
            lb.s(row_label(row));
            lb.pad(18);
            let mut vb = Buf::new();
            format_val(row, s, &mut vb);
            vb.pad(12);

            (api.fill_rect)(0, y, SCREEN_W, 2, bg);
            (api.fill_rect)(0, y + 10, SCREEN_W, 1, bg);
            (api.fill_rect)(0, y + 2, 4, 8, bg);
            text(api, 4, y + 2, &lb.b[..18], WHITE, bg, F5);
            let vfg = if row == Row::SendTest { AMBER } else { GREEN };
            text(api, VALUE_X - 2, y + 2, &vb.b[..12], vfg, bg, F5);
            (api.fill_rect)(VALUE_X + 58, y + 2, 6, 8, bg);
        }
    }

    if s.footer_dirty {
        s.footer_dirty = false;
        (api.fill_rect)(0, 118, SCREEN_W, 10, BLACK);
        text(api, 4, 118, b"BAND TX  */# ADJ  MENU SAVE", GRAY, BLACK, F5);
    }
    AppResult::Continue
}
