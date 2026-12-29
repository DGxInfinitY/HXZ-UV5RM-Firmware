//! PACKET: Flat-audio modem mode for 9600-baud G3RUH packet, Data2G FM, VARA FM,
//! and 1200-baud AFSK on both BK4819 (0x4819) and BK4829 (0x4829) UV-5RM boards.
//!
//! Controls the RF transceiver's complete TX/RX audio chain directly over the 3-wire
//! GPIO bus (REG_2B filters, REG_43 RF BW + TX LPF2 + polarity, REG_7D mic sensitivity,
//! REG_40 deviation, REG_48 RX AF/DAC gain, REG_7E TX/RX DC filters + AGC lock, REG_31
//! compander off, and 300 Hz / 3 kHz EQ trims), while temporarily suppressing squelch
//! tail elimination (STE), dual-standby, power-save, VOX, roger tones, and key beeps.
//! Everything is restored cleanly on Exit; press MENU to persist your profile to flash.

use bf5rh_abi::{Api, AppEvent, AppResult};

#[cfg(target_os = "none")]
mod bus {
    use core::ptr::{read_volatile, write_volatile};

    const A: usize = 0x4800_0000;
    const C: usize = 0x4800_0800;
    const CFGR: usize = 0x00;
    const PULL: usize = 0x0C;
    const IDT: usize = 0x10;
    const SCR: usize = 0x18;
    const CLR: usize = 0x28;
    const LE: u32 = 1 << 13; // PC13
    const SCK: u32 = 1 << 2; // PA2
    const SDA: u32 = 1 << 3; // PA3
    const SDA_FIELD: u32 = 3 << 6;

    fn set(port: usize, bit: u32, high: bool) {
        let reg = port + if high { SCR } else { CLR };
        unsafe { write_volatile(reg as *mut u32, bit) };
    }

    fn pause() {
        for _ in 0..40 {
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

    pub fn write(addr: u8, value: u16) {
        set(C, LE, false);
        pause();
        bits(addr & 0x7F);
        bits((value >> 8) as u8);
        bits(value as u8);
        set(C, LE, true);
        pause();
        set(A, SCK, false);
    }

    pub fn read(addr: u8) -> u16 {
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
}

#[cfg(not(target_os = "none"))]
mod bus {
    pub fn write(addr: u8, value: u16) {
        crate::sim_rf_write(addr, value);
    }
    pub fn read(addr: u8) -> u16 {
        crate::sim_rf_read(addr)
    }
}

// Keys
const KIND_SINGLE: u8 = 2;
const KIND_REPEAT: u8 = 4;
const KEY_0: u8 = 0;
const KEY_STAR: u8 = 10;
const KEY_POUND: u8 = 11;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;
const KEY_AB: u8 = 17;

// Colors (RGB565) — HXZ Tactical Amber & Black
const BLACK: u16 = 0x0000;
const WHITE: u16 = 0xFFFF;
const GRAY: u16 = 0x8410;
const GREEN: u16 = 0x07E0;
const RED: u16 = 0xF800;
const TITLE_BG: u16 = 0x2945; // deep charcoal
const SELECT_BG: u16 = 0x6A40; // warm dark amber-bronze
const YELLOW: u16 = 0xFDC0; // tactical amber (#FFB800)
const CYAN: u16 = 0xFDC0; // tactical amber accent

const F5: u8 = 0;
const F6: u8 = 1;
const SCREEN_W: u16 = 160;
const VISIBLE_ROWS: usize = 8;
const ROW_Y: i16 = 27;
const ROW_H: i16 = 11;
const VALUE_X: i16 = 102;

// BK4819 / BK4829 registers
const R_FILTER: u8 = 0x2B;
const R_COMP_SCR: u8 = 0x31;
const R_DEV: u8 = 0x40;
const R_BW: u8 = 0x43;
const R_TX300_1: u8 = 0x44;
const R_TX300_2: u8 = 0x45;
const R_AF_OUT: u8 = 0x47;
const R_VOL: u8 = 0x48;
const R_RX300_1: u8 = 0x54;
const R_RX300_2: u8 = 0x55;
const R_TX3K: u8 = 0x74;
const R_RX3K: u8 = 0x75;
const R_MIC: u8 = 0x7D;
const R_DC_AGC: u8 = 0x7E;

const SAVED_REGS: [u8; 14] = [
    R_FILTER, R_COMP_SCR, R_DEV, R_BW, R_TX300_1, R_TX300_2, R_AF_OUT, R_VOL,
    R_RX300_1, R_RX300_2, R_TX3K, R_RX3K, R_MIC, R_DC_AGC,
];

// REG_2B filter-bypass bits (1 = disabled/bypassed)
const OFF_TX_PRE: u16 = 1 << 0;
const OFF_TX_LPF1: u16 = 1 << 1;
const OFF_TX_HPF: u16 = 1 << 2;
const OFF_RX_DEEMPH: u16 = 1 << 8;
const OFF_RX_LPF: u16 = 1 << 9;
const OFF_RX_HPF: u16 = 1 << 10;
const OFF_RX_DC_AF: u16 = 1 << 14;
const OFF_RX_DC_CTC: u16 = 1 << 15;

// REG_43[8:6] TX LPF2 bandwidths ordered monotonically: 2.5 .. 4.5 kHz
const LPF2_BITS: [u16; 8] = [1, 2, 0, 3, 7, 6, 5, 4];
const LPF2_NAMES: [&[u8]; 8] = [
    b"2.5K", b"2.75K", b"3.0K", b"3.5K", b"3.75K", b"4.0K", b"4.25K", b"4.5K",
];

// REG_43[14:12] RF filter BW with bit 5 (x2) set: 3.4 .. 9.0 kHz
const RFBW_NAMES: [&[u8]; 8] = [
    b"3.4K", b"4.0K", b"5.0K", b"6.0K", b"7.5K", b"8.0K", b"8.5K", b"9.0K",
];

// 3 kHz EQ trim table ordered -3 .. +4 dB (index 3 = 0 dB flat)
const EQ3K: [u16; 8] = [
    0xFEF0, 0xFCFA, 0xFA02, 0xF50B, 0xE61C, 0xDF22, 0xD42D, 0xCC35,
];
// 300 Hz EQ trim table ordered -3 .. +4 dB (index 3 = 0 dB flat)
const EQ300: [(u16, u16); 8] = [
    (0x935A, 0x2EFF),
    (0x920B, 0x3010),
    (0x91C1, 0x3040),
    (0x9009, 0x31A9),
    (0x8F90, 0x31F3),
    (0x8F46, 0x31E7),
    (0x8ED8, 0x3232),
    (0x8D8F, 0x3359),
];
const EQ_FLAT: u8 = 3;

const AGC_INDEX_BY_RANK: [u16; 8] = [3, 2, 1, 0, 7, 6, 5, 4];

// Persistent storage in unused app-data sector (0x1F5000 >= OVERLAY_DATA_ADDR 0x194000)
const CFG_FLASH_ADDR: u32 = 0x1F_5000;
const CFG_MAGIC: [u8; 4] = *b"PKT1";
const SETTINGS_BYTES: usize = 168;

const CHECK_100US: u32 = 200; // 20 ms
const RSSI_100US: u32 = 3000; // 300 ms
const SAVE_MSG_100US: u32 = 15_000; // 1.5 s

#[derive(Clone, Copy, PartialEq, Eq)]
enum Preset {
    Flat9600 = 0,
    Data2g = 1,
    Afsk1200 = 2,
    Voice = 3,
}

impl Preset {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Flat9600,
            1 => Self::Data2g,
            2 => Self::Afsk1200,
            _ => Self::Voice,
        }
    }
    fn label(self) -> &'static [u8] {
        match self {
            Self::Flat9600 => b"FLAT 9600",
            Self::Data2g => b"DATA2G",
            Self::Afsk1200 => b"1200 AFSK",
            Self::Voice => b"VOICE",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Preset,
    Power,
    RxGate,
    MicGain,
    TxDev,
    TxPre,
    TxLpf1,
    TxLpf2,
    TxHpf,
    TxDc,
    TxEq300,
    TxEq3k,
    RxGain,
    RxDac,
    RxDeemph,
    RxLpf,
    RxHpf,
    RfBw,
    RxDc,
    RxAgc,
    RxEq300,
    RxEq3k,
    AfInv,
}

const ROWS: [Row; 23] = [
    Row::Preset,
    Row::Power,
    Row::RxGate,
    Row::MicGain,
    Row::TxDev,
    Row::TxPre,
    Row::TxLpf1,
    Row::TxLpf2,
    Row::TxHpf,
    Row::TxDc,
    Row::TxEq300,
    Row::TxEq3k,
    Row::RxGain,
    Row::RxDac,
    Row::RxDeemph,
    Row::RxLpf,
    Row::RxHpf,
    Row::RfBw,
    Row::RxDc,
    Row::RxAgc,
    Row::RxEq300,
    Row::RxEq3k,
    Row::AfInv,
];

#[derive(Clone, Copy, PartialEq, Eq)]
struct Config {
    preset: u8,
    power: u8,      // 0=High, 1=Mid, 2=Low (matches abi::set_power)
    rx_gate: u8,    // 0=OPEN (audio always on), 1..=9=SQL level
    mic_gain: u8,   // 0..=31 on BK4819 (0.5dB), 0..=127 on BK4829
    tx_dev: u16,    // 200..=3000 (REG_40[11:0])
    tx_pre: bool,   // true = filter ON, false = bypassed/flat
    tx_lpf1: bool,
    tx_lpf2: u8,    // 0..=7 index into LPF2_BITS (7 = 4.5 kHz)
    tx_hpf: bool,
    tx_dc: u8,      // 0..=7 (REG_7E[5:3])
    tx_eq300: u8,   // 0..=7 (-3..+4 dB)
    tx_eq3k: u8,    // 0..=7 (-3..+4 dB)
    rx_gain: u8,    // 0..=63 (REG_48[9:4])
    rx_dac: u8,     // 0..=15 (REG_48[3:0])
    rx_deemph: bool,
    rx_lpf: bool,
    rx_hpf: bool,
    rf_bw: u8,      // 0..=7 (REG_43[14:12] & [11:9], x2 -> 3.4..9.0 kHz)
    rx_dc: u8,      // 0..=7 (REG_7E[2:0])
    rx_agc: u8,     // 0 = AUTO, 1..=8 = FIX 0..7
    rx_eq300: u8,   // 0..=7
    rx_eq3k: u8,    // 0..=7
    af_inv: bool,   // REG_43 bit 4
}

impl Config {
    const fn preset_cfg(p: Preset, bk4819: bool) -> Self {
        match p {
            Preset::Flat9600 => Config {
                preset: 0,
                power: 2, // Low by default (safe for bench/modem testing)
                rx_gate: 0, // Open squelch
                mic_gain: if bk4819 { 12 } else { 40 },
                tx_dev: 1300,
                tx_pre: false,
                tx_lpf1: false,
                tx_lpf2: 7, // 4.5 kHz max
                tx_hpf: false,
                tx_dc: 0,
                tx_eq300: EQ_FLAT,
                tx_eq3k: EQ_FLAT,
                rx_gain: 34,
                rx_dac: 12,
                rx_deemph: false,
                rx_lpf: false,
                rx_hpf: false,
                rf_bw: 7, // 9.0 kHz max
                rx_dc: 0,
                rx_agc: 0, // AUTO
                rx_eq300: EQ_FLAT,
                rx_eq3k: EQ_FLAT,
                af_inv: false,
            },
            Preset::Data2g => Config {
                preset: 1,
                power: 2,
                rx_gate: 0,
                mic_gain: if bk4819 { 10 } else { 32 },
                tx_dev: 1200,
                tx_pre: false,
                tx_lpf1: false,
                tx_lpf2: 7, // 4.5 kHz
                tx_hpf: false,
                tx_dc: 0,
                tx_eq300: EQ_FLAT,
                tx_eq3k: EQ_FLAT,
                rx_gain: 32,
                rx_dac: 12,
                rx_deemph: false,
                rx_lpf: false,
                rx_hpf: false,
                rf_bw: 7, // 9.0 kHz
                rx_dc: 0,
                rx_agc: 0,
                rx_eq300: EQ_FLAT,
                rx_eq3k: EQ_FLAT,
                af_inv: false,
            },
            Preset::Afsk1200 => Config {
                preset: 2,
                power: 2,
                rx_gate: 0,
                mic_gain: if bk4819 { 14 } else { 48 },
                tx_dev: 1300,
                tx_pre: true,
                tx_lpf1: true,
                tx_lpf2: 2, // 3.0 kHz
                tx_hpf: true,
                tx_dc: 2,
                tx_eq300: EQ_FLAT,
                tx_eq3k: EQ_FLAT,
                rx_gain: 32,
                rx_dac: 12,
                rx_deemph: true,
                rx_lpf: true,
                rx_hpf: true,
                rf_bw: 3, // 6.0 kHz
                rx_dc: 2,
                rx_agc: 0,
                rx_eq300: EQ_FLAT,
                rx_eq3k: EQ_FLAT,
                af_inv: false,
            },
            Preset::Voice => Config {
                preset: 3,
                power: 1,
                rx_gate: 3,
                mic_gain: if bk4819 { 28 } else { 127 },
                tx_dev: 1302,
                tx_pre: true,
                tx_lpf1: true,
                tx_lpf2: 2, // 3.0 kHz
                tx_hpf: true,
                tx_dc: 7,
                tx_eq300: EQ_FLAT,
                tx_eq3k: EQ_FLAT,
                rx_gain: 45,
                rx_dac: 15,
                rx_deemph: false,
                rx_lpf: false,
                rx_hpf: true,
                rf_bw: 3, // 6.0 kHz
                rx_dc: 6,
                rx_agc: 0,
                rx_eq300: EQ_FLAT,
                rx_eq3k: EQ_FLAT,
                af_inv: false,
            },
        }
    }

    fn to_bytes(&self) -> [u8; 32] {
        let mut b = [0u8; 32];
        b[0..4].copy_from_slice(&CFG_MAGIC);
        b[4] = self.preset;
        b[5] = self.power;
        b[6] = self.rx_gate;
        b[7] = self.mic_gain;
        b[8] = (self.tx_dev & 0xFF) as u8;
        b[9] = (self.tx_dev >> 8) as u8;
        let flags: u8 = (self.tx_pre as u8)
            | ((self.tx_lpf1 as u8) << 1)
            | ((self.tx_hpf as u8) << 2)
            | ((self.rx_deemph as u8) << 3)
            | ((self.rx_lpf as u8) << 4)
            | ((self.rx_hpf as u8) << 5)
            | ((self.af_inv as u8) << 6);
        b[10] = flags;
        b[11] = self.tx_lpf2;
        b[12] = self.tx_dc;
        b[13] = self.tx_eq300;
        b[14] = self.tx_eq3k;
        b[15] = self.rx_gain;
        b[16] = self.rx_dac;
        b[17] = self.rf_bw;
        b[18] = self.rx_dc;
        b[19] = self.rx_agc;
        b[20] = self.rx_eq300;
        b[21] = self.rx_eq3k;
        let mut chk: u8 = 0x5A;
        let mut i = 0;
        while i < 31 {
            chk = chk.wrapping_add(b[i]);
            i += 1;
        }
        b[31] = chk;
        b
    }

    fn from_bytes(b: &[u8; 32], bk4819: bool) -> Option<Self> {
        if b[0..4] != CFG_MAGIC {
            return None;
        }
        let mut chk: u8 = 0x5A;
        let mut i = 0;
        while i < 31 {
            chk = chk.wrapping_add(b[i]);
            i += 1;
        }
        if b[31] != chk {
            return None;
        }
        let f = b[10];
        let mic_max = if bk4819 { 31 } else { 127 };
        Some(Config {
            preset: b[4].min(3),
            power: b[5].min(2),
            rx_gate: b[6].min(9),
            mic_gain: b[7].min(mic_max),
            tx_dev: u16::from_le_bytes([b[8], b[9]]).clamp(200, 3000),
            tx_pre: f & 1 != 0,
            tx_lpf1: f & 2 != 0,
            tx_hpf: f & 4 != 0,
            rx_deemph: f & 8 != 0,
            rx_lpf: f & 16 != 0,
            rx_hpf: f & 32 != 0,
            af_inv: f & 64 != 0,
            tx_lpf2: b[11].min(7),
            tx_dc: b[12].min(7),
            tx_eq300: b[13].min(7),
            tx_eq3k: b[14].min(7),
            rx_gain: b[15].min(63),
            rx_dac: b[16].min(15),
            rf_bw: b[17].min(7),
            rx_dc: b[18].min(7),
            rx_agc: b[19].min(8),
            rx_eq300: b[20].min(7),
            rx_eq3k: b[21].min(7),
        })
    }
}

struct State {
    bk4819: bool,
    can_tx: bool,
    sel: usize,
    scroll: usize,
    cfg: Config,
    saved_regs: [u16; 14],
    saved_settings: [u8; SETTINGS_BYTES],
    has_saved_settings: bool,
    since_check: u32,
    since_rssi: u32,
    save_banner: u32,
    rssi: u16,
    was_tx: bool,
    was_open: bool,
    refused: bool,
    full_dirty: bool,
    header_dirty: bool,
    list_dirty: bool,
    footer_dirty: bool,
}

static mut STATE: State = State {
    bk4819: false,
    can_tx: false,
    sel: 0,
    scroll: 0,
    cfg: Config::preset_cfg(Preset::Flat9600, true),
    saved_regs: [0; 14],
    saved_settings: [0; SETTINGS_BYTES],
    has_saved_settings: false,
    since_check: 0,
    since_rssi: 0,
    save_banner: 0,
    rssi: 0,
    was_tx: false,
    was_open: false,
    refused: false,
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
            restore(api);
            AppResult::Continue
        }
    }
}

fn enter(api: &Api) -> AppResult {
    let s = st();
    s.bk4819 = (api.settings_get)(7) == 0x4819;

    // Suppress STE (300 ms tail), dual-standby, power-save, VOX, beeps, roger,
    // and ANI TX in RAM only; restored cleanly on Exit/Leave.
    s.has_saved_settings = (api.settings_read)(s.saved_settings.as_mut_ptr(), SETTINGS_BYTES as u16);
    if s.has_saved_settings {
        let mut clean = s.saved_settings;
        clean[1] = 0;  // tail_elimination = false (no 300ms 55.1Hz tail!)
        clean[5] = 0;  // dual_standby = false
        clean[6] = 0;  // vox_switch = false
        clean[9] = 0;  // beeps_switch = false
        clean[10] = 0; // roger_tone = Off
        clean[15] = 0; // save_level = 0 (no sleep clipping preambles)
        clean[18] = 0; // ani_tx = false
        (api.settings_preview)(clean.as_ptr(), SETTINGS_BYTES as u16);
    }

    // Load saved packet profile from flash if present, else FLAT 9600 default.
    let mut flash_buf = [0u8; 32];
    let loaded = if (api.nor_read)(CFG_FLASH_ADDR, flash_buf.as_mut_ptr(), 32) {
        Config::from_bytes(&flash_buf, s.bk4819)
    } else {
        None
    };
    s.cfg = loaded.unwrap_or_else(|| Config::preset_cfg(Preset::Flat9600, s.bk4819));

    let hz = (api.get_master_freq)();
    (api.set_modulation)(0); // FM
    (api.set_rx_freq)(hz);
    (api.set_tx_freq)(hz);
    (api.set_bandwidth)(true);
    (api.set_power)(s.cfg.power);
    (api.set_subaudio_rx)(0);
    (api.set_subaudio_tx)(0);
    (api.set_sql_level)(s.cfg.rx_gate);
    (api.enter_rx)();

    // Never key a receive-only channel (blank TX frequency in channel record).
    let shown = (api.settings_get)(8);
    let mut r = [0u8; 32];
    s.can_tx = !(shown > 0
        && (api.chan_read)((shown - 1) as u16, r.as_mut_ptr(), 32)
        && r[4..8] == [0xFF; 4]);
    (api.set_tx_enabled)(s.can_tx);
    (api.set_backlight_hold)(true);

    for (slot, &reg) in s.saved_regs.iter_mut().zip(SAVED_REGS.iter()) {
        *slot = bus::read(reg);
    }

    s.sel = 0;
    s.scroll = 0;
    s.since_check = 0;
    s.since_rssi = 0;
    s.save_banner = 0;
    s.rssi = 0;
    s.was_tx = false;
    s.was_open = false;
    s.refused = false;
    s.full_dirty = true;
    s.header_dirty = true;
    s.list_dirty = true;
    s.footer_dirty = true;

    apply_gate(api, false);
    apply_regs(false);
    AppResult::Continue
}

fn restore(api: &Api) {
    let s = st();
    (api.set_tx_enabled)(false);
    (api.set_af_out)(false);
    for (&val, &reg) in s.saved_regs.iter().zip(SAVED_REGS.iter()) {
        bus::write(reg, val);
    }
    if s.has_saved_settings {
        (api.settings_preview)(s.saved_settings.as_ptr(), SETTINGS_BYTES as u16);
    }
}

fn ensure(reg: u8, mask: u16, value: u16) {
    let cur = bus::read(reg);
    let new = (cur & !mask) | (value & mask);
    if new != cur {
        bus::write(reg, new);
    }
}

fn apply_gate(api: &Api, tx: bool) {
    let s = st();
    (api.set_sql_level)(s.cfg.rx_gate);
    if s.cfg.rx_gate == 0 {
        // Bypass main-loop poll_squelch so false 55.1 Hz tail-detect never
        // glitches open audio, and keep the speaker/K1 amp continuously open.
        (api.set_holds_rx)(false);
        if !tx {
            (api.set_af_out)(true);
        }
    } else {
        (api.set_holds_rx)(true);
    }
}

fn apply_regs(tx: bool) {
    let s = st();
    let c = s.cfg;

    // 1. REG_2B: audio filters + disable RX DC cancellation (bits 15:14 = 0)
    let mut r2b: u16 = 0;
    if !c.tx_pre { r2b |= OFF_TX_PRE; }
    if !c.tx_lpf1 { r2b |= OFF_TX_LPF1; }
    if !c.tx_hpf { r2b |= OFF_TX_HPF; }
    if !c.rx_deemph { r2b |= OFF_RX_DEEMPH; }
    if !c.rx_lpf { r2b |= OFF_RX_LPF; }
    if !c.rx_hpf { r2b |= OFF_RX_HPF; }
    let r2b_mask = OFF_TX_PRE | OFF_TX_LPF1 | OFF_TX_HPF
        | OFF_RX_DEEMPH | OFF_RX_LPF | OFF_RX_HPF | OFF_RX_DC_AF | OFF_RX_DC_CTC;
    ensure(R_FILTER, r2b_mask, r2b);

    // 2. REG_31: ensure compander (bit 3) and scramble (bit 1) are OFF
    ensure(R_COMP_SCR, 0x000A, 0x0000);

    // 3. REG_43: RF BW [14:12], weak RF BW [11:9], TX LPF2 [8:6], BW mode 25k [5:4]=10, [3:0]=8
    let bw = (c.rf_bw as u16) & 7;
    let lpf2 = LPF2_BITS[c.tx_lpf2 as usize & 7];
    let r43 = (bw << 12) | (bw << 9) | (lpf2 << 6) | 0x0028;
    ensure(R_BW, 0x7FFF, r43);

    // 4. REG_40: TX deviation [11:0] + enable bit 12
    ensure(R_DEV, 0x1FFF, 0x1000 | (c.tx_dev & 0x0FFF));

    // 5. REG_7D: TX MIC gain (5-bit on BK4819, 7-bit on BK4829)
    if s.bk4819 {
        ensure(R_MIC, 0x007F, 0x0040 | (c.mic_gain as u16 & 0x1F));
    } else {
        ensure(R_MIC, 0x007F, c.mic_gain as u16 & 0x7F);
    }

    // 6. REG_7E: AGC fix/auto [15:12] + TX MIC DC [5:3] + RX DC [2:0]
    let agc_bits: u16 = if c.rx_agc == 0 {
        0b011 << 12
    } else {
        let idx = AGC_INDEX_BY_RANK[(c.rx_agc - 1).min(7) as usize];
        0x8000 | (idx << 12)
    };
    let dc_bits = (((c.tx_dc as u16) & 7) << 3) | ((c.rx_dc as u16) & 7);
    ensure(R_DC_AGC, 0xF03F, agc_bits | dc_bits);

    // 7. AF 300 Hz & 3 kHz EQ trims (TX + RX)
    let (tx300_1, tx300_2) = EQ300[c.tx_eq300 as usize & 7];
    ensure(R_TX300_1, 0xFFFF, tx300_1);
    ensure(R_TX300_2, 0xFFFF, tx300_2);
    ensure(R_TX3K, 0xFFFF, EQ3K[c.tx_eq3k as usize & 7]);

    let (rx300_1, rx300_2) = EQ300[c.rx_eq300 as usize & 7];
    ensure(R_RX300_1, 0xFFFF, rx300_1);
    ensure(R_RX300_2, 0xFFFF, rx300_2);
    ensure(R_RX3K, 0xFFFF, EQ3K[c.rx_eq3k as usize & 7]);

    // 8. REG_47[13] AF output polarity + REG_48 RX AF/DAC gain (while receiving)
    // Stock AF_OUT_BASE (0x6040) sets bit 13 = 1; flip bit 13 when af_inv is true.
    if !tx {
        let pol_bit: u16 = if c.af_inv { 0x0000 } else { 0x2000 };
        ensure(R_AF_OUT, 0x2000, pol_bit);
        let vol = 0x8000 | (((c.rx_gain as u16) & 0x3F) << 4) | ((c.rx_dac as u16) & 0x0F);
        ensure(R_VOL, 0xFFFF, vol);
    }
}

fn save_to_flash(api: &Api) {
    let s = st();
    let buf = s.cfg.to_bytes();
    if (api.nor_erase_sector)(CFG_FLASH_ADDR) {
        let _ = (api.nor_write)(CFG_FLASH_ADDR, buf.as_ptr(), buf.len() as u32);
        s.save_banner = SAVE_MSG_100US;
        s.header_dirty = true;
    }
}

fn tick(api: &Api, dt_100us: u32) -> AppResult {
    let s = st();
    let state = (api.tx_state)();
    let tx = state & 1 != 0;
    let open = !tx && (s.cfg.rx_gate == 0 || (api.squelch_open)());

    s.since_check += dt_100us;
    if tx != s.was_tx || open != s.was_open || s.since_check >= CHECK_100US {
        s.since_check = 0;
        if !tx && s.cfg.rx_gate == 0 && s.was_tx {
            // Re-open AF out immediately after returning from TX
            (api.set_af_out)(true);
        }
        apply_regs(tx);
    }

    if tx != s.was_tx {
        s.was_tx = tx;
        s.header_dirty = true;
    }
    if open != s.was_open {
        s.was_open = open;
        s.header_dirty = true;
    }

    let refused = state & 2 != 0;
    if refused != s.refused {
        s.refused = refused;
        s.footer_dirty = true;
    }

    if s.save_banner > 0 {
        s.save_banner = s.save_banner.saturating_sub(dt_100us);
        if s.save_banner == 0 {
            s.header_dirty = true;
        }
    }

    s.since_rssi += dt_100us;
    if !tx && s.since_rssi >= RSSI_100US {
        s.since_rssi = 0;
        let r = (api.read_rssi)();
        if r.abs_diff(s.rssi) >= 2 {
            s.rssi = r;
            s.header_dirty = true;
        }
    }

    AppResult::Continue
}

fn step_u8(x: &mut u8, by: u8, lo: u8, hi: u8, up: bool) {
    if up {
        *x = x.saturating_add(by).min(hi);
    } else {
        *x = x.saturating_sub(by).max(lo);
    }
}

fn step_row(api: &Api, row: Row, up: bool) {
    let s = st();
    let bk4819 = s.bk4819;
    let c = &mut s.cfg;
    match row {
        Row::Preset => {
            let next = if up { (c.preset + 1) % 4 } else { (c.preset + 3) % 4 };
            *c = Config::preset_cfg(Preset::from_u8(next), bk4819);
            (api.set_power)(c.power);
            apply_gate(api, s.was_tx);
        }
        Row::Power => {
            // Cycle Low(2) -> Mid(1) -> High(0) on up
            c.power = match (c.power, up) {
                (2, true) => 1,
                (1, true) => 0,
                (0, true) => 2,
                (2, false) => 0,
                (0, false) => 1,
                _ => 2,
            };
            (api.set_power)(c.power);
        }
        Row::RxGate => {
            step_u8(&mut c.rx_gate, 1, 0, 9, up);
            apply_gate(api, s.was_tx);
            if c.rx_gate > 0 && !s.was_tx {
                (api.set_af_out)(false);
            }
        }
        Row::MicGain => {
            if bk4819 {
                step_u8(&mut c.mic_gain, 1, 0, 31, up);
            } else {
                step_u8(&mut c.mic_gain, 4, 0, 127, up);
            }
        }
        Row::TxDev => {
            if up {
                c.tx_dev = (c.tx_dev + 50).min(3000);
            } else {
                c.tx_dev = c.tx_dev.saturating_sub(50).max(200);
            }
        }
        Row::TxPre => c.tx_pre = !c.tx_pre,
        Row::TxLpf1 => c.tx_lpf1 = !c.tx_lpf1,
        Row::TxLpf2 => step_u8(&mut c.tx_lpf2, 1, 0, 7, up),
        Row::TxHpf => c.tx_hpf = !c.tx_hpf,
        Row::TxDc => step_u8(&mut c.tx_dc, 1, 0, 7, up),
        Row::TxEq300 => step_u8(&mut c.tx_eq300, 1, 0, 7, up),
        Row::TxEq3k => step_u8(&mut c.tx_eq3k, 1, 0, 7, up),
        Row::RxGain => step_u8(&mut c.rx_gain, 2, 0, 63, up),
        Row::RxDac => step_u8(&mut c.rx_dac, 1, 0, 15, up),
        Row::RxDeemph => c.rx_deemph = !c.rx_deemph,
        Row::RxLpf => c.rx_lpf = !c.rx_lpf,
        Row::RxHpf => c.rx_hpf = !c.rx_hpf,
        Row::RfBw => step_u8(&mut c.rf_bw, 1, 0, 7, up),
        Row::RxDc => step_u8(&mut c.rx_dc, 1, 0, 7, up),
        Row::RxAgc => step_u8(&mut c.rx_agc, 1, 0, 8, up),
        Row::RxEq300 => step_u8(&mut c.rx_eq300, 1, 0, 7, up),
        Row::RxEq3k => step_u8(&mut c.rx_eq3k, 1, 0, 7, up),
        Row::AfInv => c.af_inv = !c.af_inv,
    }
}

fn reset_row(api: &Api, row: Row) {
    let s = st();
    let def = Config::preset_cfg(Preset::from_u8(s.cfg.preset), s.bk4819);
    let c = &mut s.cfg;
    match row {
        Row::Preset => {
            *c = def;
            (api.set_power)(c.power);
            apply_gate(api, s.was_tx);
        }
        Row::Power => {
            c.power = def.power;
            (api.set_power)(c.power);
        }
        Row::RxGate => {
            c.rx_gate = def.rx_gate;
            apply_gate(api, s.was_tx);
        }
        Row::MicGain => c.mic_gain = def.mic_gain,
        Row::TxDev => c.tx_dev = def.tx_dev,
        Row::TxPre => c.tx_pre = def.tx_pre,
        Row::TxLpf1 => c.tx_lpf1 = def.tx_lpf1,
        Row::TxLpf2 => c.tx_lpf2 = def.tx_lpf2,
        Row::TxHpf => c.tx_hpf = def.tx_hpf,
        Row::TxDc => c.tx_dc = def.tx_dc,
        Row::TxEq300 => c.tx_eq300 = def.tx_eq300,
        Row::TxEq3k => c.tx_eq3k = def.tx_eq3k,
        Row::RxGain => c.rx_gain = def.rx_gain,
        Row::RxDac => c.rx_dac = def.rx_dac,
        Row::RxDeemph => c.rx_deemph = def.rx_deemph,
        Row::RxLpf => c.rx_lpf = def.rx_lpf,
        Row::RxHpf => c.rx_hpf = def.rx_hpf,
        Row::RfBw => c.rf_bw = def.rf_bw,
        Row::RxDc => c.rx_dc = def.rx_dc,
        Row::RxAgc => c.rx_agc = def.rx_agc,
        Row::RxEq300 => c.rx_eq300 = def.rx_eq300,
        Row::RxEq3k => c.rx_eq3k = def.rx_eq3k,
        Row::AfInv => c.af_inv = def.af_inv,
    }
}

fn ensure_visible(s: &mut State) {
    if s.sel < s.scroll {
        s.scroll = s.sel;
    } else if s.sel >= s.scroll + VISIBLE_ROWS {
        s.scroll = s.sel + 1 - VISIBLE_ROWS;
    }
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    if kind != KIND_SINGLE && kind != KIND_REPEAT {
        return AppResult::Continue;
    }
    let s = st();
    let row = ROWS[s.sel];
    match id {
        KEY_UP => {
            s.sel = (s.sel + ROWS.len() - 1) % ROWS.len();
            ensure_visible(s);
        }
        KEY_DOWN => {
            s.sel = (s.sel + 1) % ROWS.len();
            ensure_visible(s);
        }
        KEY_POUND => step_row(api, row, true),
        KEY_STAR => step_row(api, row, false),
        KEY_0 => reset_row(api, row),
        KEY_AB if kind == KIND_SINGLE => {
            // Quick toggle open squelch <-> SQL 3
            s.cfg.rx_gate = if s.cfg.rx_gate == 0 { 3 } else { 0 };
            apply_gate(api, s.was_tx);
            if s.cfg.rx_gate > 0 && !s.was_tx {
                (api.set_af_out)(false);
            }
        }
        KEY_MENU if kind == KIND_SINGLE => {
            save_to_flash(api);
        }
        KEY_EXIT if kind == KIND_SINGLE => {
            restore(api);
            return AppResult::Exit;
        }
        _ => return AppResult::Continue,
    }
    s.header_dirty = true;
    s.list_dirty = true;
    apply_regs(s.was_tx);
    AppResult::Continue
}

// --- UI helpers ---

struct Buf {
    b: [u8; 20],
    n: usize,
}

impl Buf {
    fn new() -> Self {
        Buf { b: [0; 20], n: 0 }
    }
    fn s(&mut self, t: &[u8]) {
        for &c in t {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
    }
    fn u(&mut self, mut v: u32) {
        let mut tmp = [0u8; 10];
        let mut i = tmp.len();
        loop {
            i -= 1;
            tmp[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.s(&tmp[i..]);
    }
    fn on_off(&mut self, on: bool) {
        self.s(if on { b"ON" } else { b"OFF" });
    }
    fn eq(&mut self, idx: u8) {
        let db = idx as i32 - EQ_FLAT as i32;
        if db > 0 {
            self.s(b"+");
        } else if db < 0 {
            self.s(b"-");
        }
        self.u(db.unsigned_abs());
        self.s(b"dB");
    }
}

fn text(api: &Api, x: i16, y: i16, s: &[u8], fg: u16, bg: u16, font: u8) {
    (api.draw_text)(x, y, s.as_ptr(), s.len() as u16, fg, bg, font);
}

fn row_label(row: Row) -> &'static [u8] {
    match row {
        Row::Preset => b"PRESET",
        Row::Power => b"TX POWER",
        Row::RxGate => b"RX SQUELCH",
        Row::MicGain => b"TX MIC GAIN",
        Row::TxDev => b"TX DEVIATION",
        Row::TxPre => b"TX PRE-EMPH",
        Row::TxLpf1 => b"TX LPF1",
        Row::TxLpf2 => b"TX LPF2 BW",
        Row::TxHpf => b"TX 300HZ HPF",
        Row::TxDc => b"TX DC FILTER",
        Row::TxEq300 => b"TX 300HZ EQ",
        Row::TxEq3k => b"TX 3KHZ EQ",
        Row::RxGain => b"RX AF GAIN",
        Row::RxDac => b"RX DAC GAIN",
        Row::RxDeemph => b"RX DE-EMPH",
        Row::RxLpf => b"RX 3KHZ LPF",
        Row::RxHpf => b"RX 300HZ HPF",
        Row::RfBw => b"RX/TX RF BW",
        Row::RxDc => b"RX DC FILTER",
        Row::RxAgc => b"RX AGC MODE",
        Row::RxEq300 => b"RX 300HZ EQ",
        Row::RxEq3k => b"RX 3KHZ EQ",
        Row::AfInv => b"AF POLARITY",
    }
}

fn format_val(row: Row, c: &Config, bk4819: bool, b: &mut Buf) {
    match row {
        Row::Preset => b.s(Preset::from_u8(c.preset).label()),
        Row::Power => b.s(match c.power {
            0 => b"HIGH",
            1 => b"MID",
            _ => b"LOW",
        }),
        Row::RxGate => {
            if c.rx_gate == 0 {
                b.s(b"OPEN");
            } else {
                b.s(b"SQL ");
                b.u(c.rx_gate as u32);
            }
        }
        Row::MicGain => {
            b.u(c.mic_gain as u32);
            if bk4819 {
                b.s(b"/31");
            }
        }
        Row::TxDev => b.u(c.tx_dev as u32),
        Row::TxPre => b.on_off(c.tx_pre),
        Row::TxLpf1 => b.on_off(c.tx_lpf1),
        Row::TxLpf2 => b.s(LPF2_NAMES[c.tx_lpf2 as usize & 7]),
        Row::TxHpf => b.on_off(c.tx_hpf),
        Row::TxDc => b.u(c.tx_dc as u32),
        Row::TxEq300 => b.eq(c.tx_eq300),
        Row::TxEq3k => b.eq(c.tx_eq3k),
        Row::RxGain => b.u(c.rx_gain as u32),
        Row::RxDac => b.u(c.rx_dac as u32),
        Row::RxDeemph => b.on_off(c.rx_deemph),
        Row::RxLpf => b.on_off(c.rx_lpf),
        Row::RxHpf => b.on_off(c.rx_hpf),
        Row::RfBw => b.s(RFBW_NAMES[c.rf_bw as usize & 7]),
        Row::RxDc => b.u(c.rx_dc as u32),
        Row::RxAgc => {
            if c.rx_agc == 0 {
                b.s(b"AUTO");
            } else {
                b.s(b"FIX ");
                b.u((c.rx_agc - 1) as u32);
            }
        }
        Row::RxEq300 => b.eq(c.rx_eq300),
        Row::RxEq3k => b.eq(c.rx_eq3k),
        Row::AfInv => b.s(if c.af_inv { b"INV" } else { b"NORM" }),
    }
}

fn is_modified(row: Row, c: &Config, def: &Config, bk4819: bool) -> bool {
    if row == Row::Preset {
        return false;
    }
    let (mut a, mut b) = (Buf::new(), Buf::new());
    format_val(row, c, bk4819, &mut a);
    format_val(row, def, bk4819, &mut b);
    a.b[..a.n] != b.b[..b.n]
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
        text(
            api,
            4,
            1,
            if s.bk4819 { b"PACKET 4819" } else { b"PACKET 4829" },
            YELLOW,
            TITLE_BG,
            F6,
        );
        (api.fill_rect)(0, 12, SCREEN_W, 1, YELLOW);
        let mut f = [0u8; 12];
        let n = (api.fmt_freq)((api.get_master_freq)(), f.as_mut_ptr()) as usize;
        text(api, 4, 14, &f[..n.min(f.len())], WHITE, BLACK, F6);
    }

    if s.header_dirty {
        s.header_dirty = false;
        // Fixed-width 5-char status badge (overwrites cleanly with zero flicker)
        let (badge, bfg): (&[u8], u16) = if s.save_banner > 0 {
            (b"SAVED", YELLOW)
        } else if s.was_tx {
            (b"   TX", RED)
        } else if s.was_open {
            (b"  RX*", GREEN)
        } else {
            (b"   RX", GRAY)
        };
        text(api, 124, 1, badge, bfg, TITLE_BG, F6);

        // Fixed-width 7-char RSSI readout
        let dbm = s.rssi as i32 - 170;
        let mut rb = Buf::new();
        if dbm < 0 {
            rb.s(b"-");
            rb.u(dbm.unsigned_abs());
        } else {
            rb.u(dbm as u32);
        }
        rb.s(b"dB");
        while rb.n < 7 {
            rb.s(b" ");
        }
        text(api, 82, 15, &rb.b[..7], CYAN, BLACK, F5);

        // Scroll indicator (fixed 5 chars: "01/23")
        let mut sb = Buf::new();
        let idx1 = (s.sel + 1) as u32;
        if idx1 < 10 { sb.s(b"0"); }
        sb.u(idx1);
        sb.s(b"/");
        sb.u(ROWS.len() as u32);
        text(api, 128, 15, &sb.b[..sb.n], GRAY, BLACK, F5);
    }

    if s.list_dirty {
        s.list_dirty = false;
        let def = Config::preset_cfg(Preset::from_u8(s.cfg.preset), s.bk4819);
        for vis in 0..VISIBLE_ROWS {
            let idx = s.scroll + vis;
            let y = ROW_Y + vis as i16 * ROW_H;
            if idx >= ROWS.len() {
                (api.fill_rect)(0, y, SCREEN_W, ROW_H as u16, BLACK);
                continue;
            }
            let row = ROWS[idx];
            let bg = if idx == s.sel { SELECT_BG } else { BLACK };
            // Pad label and value to fixed widths so background overwrites cleanly
            let mut lb = Buf::new();
            lb.s(row_label(row));
            while lb.n < 19 {
                lb.s(b" ");
            }
            let mut vb = Buf::new();
            format_val(row, &s.cfg, s.bk4819, &mut vb);
            while vb.n < 11 {
                vb.s(b" ");
            }
            let fg = if is_modified(row, &s.cfg, &def, s.bk4819) {
                YELLOW
            } else {
                GREEN
            };
            // Top/bottom 1-2px strip + full-width padded text avoids black flash
            (api.fill_rect)(0, y, SCREEN_W, 2, bg);
            (api.fill_rect)(0, y + 10, SCREEN_W, 1, bg);
            (api.fill_rect)(0, y + 2, 4, 8, bg);
            text(api, 4, y + 2, &lb.b[..19], WHITE, bg, F5);
            text(api, VALUE_X - 3, y + 2, &vb.b[..11], fg, bg, F5);
            (api.fill_rect)(VALUE_X + 52, y + 2, 6, 8, bg);
        }
    }

    if s.footer_dirty {
        s.footer_dirty = false;
        (api.fill_rect)(0, 118, SCREEN_W, 10, BLACK);
        let hint: &[u8] = if s.refused {
            b"TX REFUSED: CHECK TXINH/FLOCK"
        } else if !s.can_tx {
            b"RX ONLY CH  */# ADJ  MENU SAVE"
        } else {
            b"*/# ADJ  A/B SQL  MENU SAVE"
        };
        text(api, 4, 118, hint, if s.refused { RED } else { GRAY }, BLACK, F5);
    }

    AppResult::Continue
}
