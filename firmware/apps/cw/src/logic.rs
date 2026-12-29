//! CW: True A1A CW transceiver, iambic keyer, straight-key (PTT/K1), and
//! beacon app for HXZ Firmware (BK4819 & BK4829).
//!
//! - True A1A CW TX: pure unmodulated carrier (MICIN off, TX deviation 0) with
//!   soft-ramped PA bias (REG_36[15:8]) to suppress key clicks + local sidetone.
//! - True CW RX: zero-IF BFO beat reception (REG_3D=0, REG_47|=0x0400) with
//!   1.7 kHz narrow IF filter, adjustable BFO pitch (400-1000 Hz), and RIT.
//! - Optional MCW (FM) mode for Morse over VHF/UHF FM repeaters & simplex.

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
    const PTT: u32 = 1 << 10; // PA10 (active low)
    const SDA_FIELD: u32 = 3 << 6;

    fn set(port: usize, bit: u32, high: bool) {
        let reg = port + if high { SCR } else { CLR };
        unsafe { write_volatile(reg as *mut u32, bit) };
    }

    pub fn ptt_pressed() -> bool {
        unsafe { read_volatile((A + IDT) as *const u32) & PTT == 0 }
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

    pub fn delay_us(us: u32) {
        // ~120 cycles/us at 120 MHz; each loop iter is ~3 cycles
        let n = us.saturating_mul(36);
        for _ in 0..n {
            unsafe { core::arch::asm!("nop") };
        }
    }
}

#[cfg(not(target_os = "none"))]
mod bus {
    pub fn ptt_pressed() -> bool { false }
    pub fn write(_a: u8, _v: u16) {}
    pub fn read(_a: u8) -> u16 { 0 }
    pub fn delay_us(_us: u32) {}
}

// Keys
const KIND_PRESS: u8 = 0;
const KIND_RELEASE: u8 = 1;
const KIND_SINGLE: u8 = 2;
const KIND_REPEAT: u8 = 4;
const KEY_0: u8 = 0;
const KEY_1: u8 = 1;
const KEY_2: u8 = 2;
const KEY_3: u8 = 3;
const KEY_4: u8 = 4;
const KEY_STAR: u8 = 10;
const KEY_POUND: u8 = 11;
const KEY_MENU: u8 = 12;
const KEY_EXIT: u8 = 13;
const KEY_UP: u8 = 14;
const KEY_DOWN: u8 = 15;
const KEY_AB: u8 = 17;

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
const ROW_Y: i16 = 38;
const ROW_H: i16 = 11;
const VALUE_X: i16 = 96;

// BK4819 / BK4829 registers
const R_FILTER: u8 = 0x2B;
const R_STATE: u8 = 0x30;
const R_PA: u8 = 0x36;
const R_DEV: u8 = 0x40;
const R_BW: u8 = 0x43;
const R_AF_OUT: u8 = 0x47;
const R_VOL: u8 = 0x48;
const R_AF_AMP: u8 = 0x6F;
const R_TONE_GAIN: u8 = 0x70;
const R_TONE_FREQ: u8 = 0x71;

const STATE_TX_CARRIER: u16 = 0xC1FA; // TX on, PLL+PA+PABIAS on, MICIN OFF (bit 2 = 0)
const STATE_TX_MCW: u16 = 0xC3FA; // TX tone path
const AF_BEEP: u16 = 0x6340;
const VOL_SIDETONE: [u16; 4] = [0x0000, 0xB842, 0xB882, 0xB8C2];
const TONE_GAIN_VAL: [u16; 4] = [0x0000, 0x8000 | (25 << 8), 0x8000 | (45 << 8), 0x8000 | (65 << 8)];
const BEACON_SECS: [u16; 5] = [0, 15, 30, 60, 120];

const CFG_FLASH_ADDR: u32 = 0x1F_6000;
const CFG_MAGIC: [u8; 4] = *b"CW01";
const SETTINGS_BYTES: usize = 168;
const CALL_MAX: usize = 8;
const HANG_100US: u32 = 6_000; // 600 ms semi-break-in hang time
const METER_100US: u32 = 2_000; // 200 ms meter update
const SAVE_MSG_100US: u32 = 15_000;

const TAPS: [&[u8]; 10] = [
    b" 0", b"/1", b"ABC2", b"DEF3", b"GHI4", b"JKL5", b"MNO6", b"PQRS7", b"TUV8", b"WXYZ9",
];

// Morse table: high bit 1 marks start of pattern; bits below it: 0=dit, 1=dah
fn morse_code(ch: u8) -> u8 {
    match ch {
        b'A' => 0b0000_0101, // .-
        b'B' => 0b0001_1000, // -...
        b'C' => 0b0001_1010, // -.-.
        b'D' => 0b0000_1100, // -..
        b'E' => 0b0000_0010, // .
        b'F' => 0b0001_0010, // ..-.
        b'G' => 0b0000_1110, // --.
        b'H' => 0b0001_0000, // ....
        b'I' => 0b0000_0100, // ..
        b'J' => 0b0001_0111, // .---
        b'K' => 0b0000_1101, // -.-
        b'L' => 0b0001_0100, // .-..
        b'M' => 0b0000_0111, // --
        b'N' => 0b0000_0110, // -.
        b'O' => 0b0000_1111, // ---
        b'P' => 0b0001_0110, // .--.
        b'Q' => 0b0001_1101, // --.-
        b'R' => 0b0000_1010, // .-.
        b'S' => 0b0000_1000, // ...
        b'T' => 0b0000_0011, // -
        b'U' => 0b0000_1001, // ..-
        b'V' => 0b0001_0001, // ...-
        b'W' => 0b0000_1011, // .--
        b'X' => 0b0001_1001, // -..-
        b'Y' => 0b0001_1011, // -.--
        b'Z' => 0b0001_1100, // --..
        b'0' => 0b0011_1111, // -----
        b'1' => 0b0010_1111, // .----
        b'2' => 0b0010_0111, // ..---
        b'3' => 0b0010_0011, // ...--
        b'4' => 0b0010_0001, // ....-
        b'5' => 0b0010_0000, // .....
        b'6' => 0b0011_0000, // -....
        b'7' => 0b0011_1000, // --...
        b'8' => 0b0011_1100, // ---..
        b'9' => 0b0011_1110, // ----.
        b'/' => 0b0011_0010, // -..-.
        _ => 0,
    }
}

fn tone_word(hz: u32) -> u16 {
    (hz * 1_032_444 / 100_000) as u16
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Keyer,
    Mode,
    Wpm,
    Pitch,
    Rit,
    Power,
    Sidetone,
    Beacon,
    Call,
}

const ROWS: [Row; 9] = [
    Row::Keyer,
    Row::Mode,
    Row::Wpm,
    Row::Pitch,
    Row::Rit,
    Row::Power,
    Row::Sidetone,
    Row::Beacon,
    Row::Call,
];

#[derive(Clone, Copy)]
struct Config {
    mcw: bool,      // false = True A1A CW, true = FM MCW
    wpm: u8,        // 5..=35
    pitch_hz: u16,  // 400..=1000 step 50
    rit_hz: i16,    // -1500..=+1500 step 50
    power: u8,      // 0=High, 1=Mid, 2=Low
    sidetone: u8,   // 0=OFF, 1=LOW, 2=MED, 3=HI
    beacon: u8,     // index into BEACON_SECS
    call: [u8; CALL_MAX],
    call_len: u8,
}

impl Config {
    const DEFAULT: Self = Config {
        mcw: false,
        wpm: 16,
        pitch_hz: 700,
        rit_hz: 0,
        power: 2,
        sidetone: 2,
        beacon: 0,
        call: *b"N0CALL  ",
        call_len: 6,
    };

    fn to_bytes(&self) -> [u8; 32] {
        let mut b = [0u8; 32];
        b[0..4].copy_from_slice(&CFG_MAGIC);
        b[4] = self.mcw as u8;
        b[5] = self.wpm;
        b[6..8].copy_from_slice(&self.pitch_hz.to_le_bytes());
        b[8..10].copy_from_slice(&self.rit_hz.to_le_bytes());
        b[10] = self.power;
        b[11] = self.sidetone;
        b[12] = self.beacon;
        b[13] = self.call_len;
        b[14..14 + CALL_MAX].copy_from_slice(&self.call);
        let mut chk: u8 = 0x3C;
        for i in 0..31 {
            chk = chk.wrapping_add(b[i]);
        }
        b[31] = chk;
        b
    }

    fn from_bytes(b: &[u8; 32]) -> Option<Self> {
        if b[0..4] != CFG_MAGIC {
            return None;
        }
        let mut chk: u8 = 0x3C;
        for i in 0..31 {
            chk = chk.wrapping_add(b[i]);
        }
        if b[31] != chk {
            return None;
        }
        let mut call = [b' '; CALL_MAX];
        call.copy_from_slice(&b[14..14 + CALL_MAX]);
        Some(Config {
            mcw: b[4] != 0,
            wpm: b[5].clamp(5, 35),
            pitch_hz: u16::from_le_bytes([b[6], b[7]]).clamp(400, 1000),
            rit_hz: i16::from_le_bytes([b[8], b[9]]).clamp(-1500, 1500),
            power: b[10].min(2),
            sidetone: b[11].min(3),
            beacon: b[12].min(4),
            call,
            call_len: b[13].min(CALL_MAX as u8),
        })
    }

    fn dit_100us(&self) -> u32 {
        // 1200 ms / WPM = 12_000 (100us units) / WPM
        12_000 / (self.wpm as u32).max(5)
    }
}

struct State {
    bk4819: bool,
    can_tx: bool,
    base_hz: u32,
    cfg: Config,
    sel: usize,
    scroll: usize,
    saved_settings: [u8; SETTINGS_BYTES],
    has_saved_settings: bool,

    // TX / keying state
    tx_armed: bool,
    key_down: bool,
    pa_cal: u16,
    hang_100us: u32,
    dit_held: bool,
    dah_held: bool,
    last_was_dah: bool,
    elem_timer: u32,
    elem_active: bool,
    elem_gap: bool,

    // Macro sender
    macro_buf: [u8; 32],
    macro_len: usize,
    macro_pos: usize,
    macro_bits: u8,
    macro_bit_idx: u8,
    macro_phase: u8, // 0=idle, 1=key down, 2=intra-char gap, 3=char/word gap
    macro_timer: u32,

    // Beacon timer
    beacon_100us: u32,

    // Callsign editor
    editing_call: bool,
    tap_key: u8,
    tap_idx: u8,
    tap_timer: u32,

    // Telemetry & UI
    rssi: u16,
    af_amp: u16,
    meter_timer: u32,
    save_banner: u32,
    full_dirty: bool,
    header_dirty: bool,
    list_dirty: bool,
    footer_dirty: bool,
}

static mut STATE: State = State {
    bk4819: false,
    can_tx: false,
    base_hz: 144_200_000,
    cfg: Config::DEFAULT,
    sel: 0,
    scroll: 0,
    saved_settings: [0; SETTINGS_BYTES],
    has_saved_settings: false,
    tx_armed: false,
    key_down: false,
    pa_cal: 0,
    hang_100us: 0,
    dit_held: false,
    dah_held: false,
    last_was_dah: false,
    elem_timer: 0,
    elem_active: false,
    elem_gap: false,
    macro_buf: [0; 32],
    macro_len: 0,
    macro_pos: 0,
    macro_bits: 0,
    macro_bit_idx: 0,
    macro_phase: 0,
    macro_timer: 0,
    beacon_100us: 0,
    editing_call: false,
    tap_key: 0xFF,
    tap_idx: 0,
    tap_timer: 0,
    rssi: 0,
    af_amp: 0,
    meter_timer: 0,
    save_banner: 0,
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

fn enter_cw_rx(api: &Api) {
    let s = st();
    let rx_hz = if s.cfg.mcw {
        s.base_hz
    } else {
        // Zero-IF BFO offset below carrier so incoming CW beats at pitch_hz
        let off = s.cfg.rit_hz as i32 - s.cfg.pitch_hz as i32;
        s.base_hz.saturating_add_signed(off)
    };
    (api.set_modulation)(if s.cfg.mcw { 0 } else { 2 }); // 0=FM, 2=USB zero-IF
    (api.set_rx_freq)(rx_hz);
    (api.set_tx_freq)(s.base_hz);
    (api.set_bandwidth)(s.cfg.mcw);
    (api.set_power)(s.cfg.power);
    (api.set_subaudio_rx)(0);
    (api.set_subaudio_tx)(0);
    (api.set_sql_level)(0);
    (api.enter_rx)();
    (api.set_holds_rx)(false);
    (api.set_af_out)(true);

    if !s.cfg.mcw {
        // Narrow 1.7 kHz CW IF filter (REG_43: BW=000, weak=000, 12.5k mode)
        bus::write(R_BW, 0x0008);
        // Disable RX de-emph + 300 Hz HPF, keep 3 kHz LPF to cut high hiss
        bus::write(R_FILTER, 0x0500);
    }
}

fn enter(api: &Api) -> AppResult {
    let s = st();
    s.bk4819 = (api.settings_get)(7) == 0x4819;
    s.base_hz = (api.get_master_freq)();

    s.has_saved_settings = (api.settings_read)(s.saved_settings.as_mut_ptr(), SETTINGS_BYTES as u16);
    if s.has_saved_settings {
        let mut clean = s.saved_settings;
        clean[1] = 0;  // tail_elimination off
        clean[5] = 0;  // dual_standby off
        clean[6] = 0;  // vox off
        clean[9] = 0;  // beeps off
        clean[10] = 0; // roger off
        clean[15] = 0; // power save off
        clean[18] = 0; // ani off
        (api.settings_preview)(clean.as_ptr(), SETTINGS_BYTES as u16);
    }

    let mut buf = [0u8; 32];
    s.cfg = if (api.nor_read)(CFG_FLASH_ADDR, buf.as_mut_ptr(), 32) {
        Config::from_bytes(&buf).unwrap_or(Config::DEFAULT)
    } else {
        Config::DEFAULT
    };

    let shown = (api.settings_get)(8);
    let mut r = [0u8; 32];
    s.can_tx = !(shown > 0
        && (api.chan_read)((shown - 1) as u16, r.as_mut_ptr(), 32)
        && r[4..8] == [0xFF; 4]);
    // Keep firmware PTT disabled so we handle straight-key PTT ourselves
    (api.set_tx_enabled)(false);
    (api.set_backlight_hold)(true);

    s.sel = 0;
    s.scroll = 0;
    s.tx_armed = false;
    s.key_down = false;
    s.hang_100us = 0;
    s.dit_held = false;
    s.dah_held = false;
    s.elem_active = false;
    s.elem_gap = false;
    s.macro_phase = 0;
    s.beacon_100us = 0;
    s.editing_call = false;
    s.tap_key = 0xFF;
    s.save_banner = 0;
    s.full_dirty = true;
    s.header_dirty = true;
    s.list_dirty = true;
    s.footer_dirty = true;

    enter_cw_rx(api);
    AppResult::Continue
}

fn arm_tx(api: &Api) -> bool {
    let s = st();
    if !s.can_tx {
        return false;
    }
    if s.tx_armed {
        return true;
    }
    (api.set_modulation)(0); // Firmware enter_tx requires Fm
    (api.set_tx_freq)(s.base_hz);
    (api.set_power)(s.cfg.power);
    (api.set_tx_enabled)(true);
    (api.set_ptt)(true);
    if (api.tx_state)() & 1 == 0 {
        (api.set_tx_enabled)(false);
        return false;
    }
    // Capture calibrated PA target + driver word that firmware loaded
    s.pa_cal = bus::read(R_PA);
    let pa_off = if s.bk4819 { 0x007F } else { 0x0022 };
    if !s.cfg.mcw {
        // Pure A1A CW: mute mic ADC, zero FM deviation, hold PA off until key_down
        bus::write(R_PA, pa_off);
        bus::write(R_DEV, 0x0000);
        bus::write(R_STATE, STATE_TX_CARRIER);
    } else {
        // MCW (FM): carrier stays up, tone turns on/off on key_down.
        // BK4819 requires REG_30 = 0x0000 before STATE_TX_MCW to engage TONE1 mux.
        bus::write(R_TONE_FREQ, tone_word(s.cfg.pitch_hz as u32));
        bus::write(R_TONE_GAIN, 0x0000);
        bus::write(R_STATE, 0x0000);
        bus::write(R_STATE, STATE_TX_MCW);
    }
    s.tx_armed = true;
    s.key_down = false;
    s.header_dirty = true;
    true
}

fn set_key(api: &Api, down: bool) {
    let s = st();
    if down == s.key_down {
        return;
    }
    if down && !s.tx_armed && !arm_tx(api) {
        return;
    }
    s.key_down = down;
    s.header_dirty = true;
    if down {
        s.hang_100us = HANG_100US;
    }

    let st_idx = s.cfg.sidetone as usize & 3;
    if !s.cfg.mcw {
        let target_apc = (s.pa_cal >> 8) & 0xFF;
        let gain_lo = s.pa_cal & 0x00FF;
        let pa_off = if s.bk4819 { 0x007F } else { 0x0022 };
        if down {
            // Soft-ramp PA bias over ~3 ms (4 steps) to eliminate key clicks
            for step in 1..=4u16 {
                let apc = (target_apc * step) >> 2;
                bus::write(R_PA, (apc << 8) | gain_lo);
                bus::delay_us(700);
            }
            if st_idx > 0 {
                bus::write(R_TONE_FREQ, tone_word(s.cfg.pitch_hz as u32));
                bus::write(R_TONE_GAIN, TONE_GAIN_VAL[st_idx]);
                bus::write(R_AF_OUT, AF_BEEP);
                bus::write(R_VOL, VOL_SIDETONE[st_idx]);
                (api.set_speaker)(true);
            }
        } else {
            (api.set_speaker)(false);
            bus::write(R_TONE_GAIN, 0x0000);
            // Soft-ramp PA bias down over ~3 ms
            for step in (0..4u16).rev() {
                let apc = (target_apc * step) >> 2;
                bus::write(R_PA, (apc << 8) | gain_lo);
                bus::delay_us(700);
            }
            bus::write(R_PA, pa_off);
        }
    } else {
        // FM MCW: key the audio tone oscillator on/off over FM carrier
        if down {
            bus::write(R_TONE_FREQ, tone_word(s.cfg.pitch_hz as u32));
            bus::write(R_TONE_GAIN, 0x8000 | (55 << 8));
            if st_idx > 0 {
                bus::write(R_AF_OUT, AF_BEEP);
                bus::write(R_VOL, VOL_SIDETONE[st_idx]);
                (api.set_speaker)(true);
            }
        } else {
            (api.set_speaker)(false);
            bus::write(R_TONE_GAIN, 0x0000);
        }
    }
}

fn disarm_tx(api: &Api) {
    let s = st();
    if !s.tx_armed {
        return;
    }
    set_key(api, false);
    bus::write(R_TONE_GAIN, 0x0000);
    bus::write(R_TONE_FREQ, 0x0000);
    (api.set_ptt)(false);
    (api.set_tx_enabled)(false);
    s.tx_armed = false;
    s.hang_100us = 0;
    enter_cw_rx(api);
    s.header_dirty = true;
}

fn leave(api: &Api) {
    let s = st();
    s.macro_phase = 0;
    disarm_tx(api);
    (api.set_af_out)(false);
    if s.has_saved_settings {
        (api.settings_preview)(s.saved_settings.as_ptr(), SETTINGS_BYTES as u16);
    }
}

fn start_macro(idx: u8) {
    let s = st();
    if !s.can_tx {
        return;
    }
    let mut n = 0usize;
    let push = |buf: &mut [u8; 32], n: &mut usize, text: &[u8]| {
        for &c in text {
            if *n < buf.len() {
                buf[*n] = c;
                *n += 1;
            }
        }
    };
    let mut buf = [0u8; 32];
    let call = &s.cfg.call[..s.cfg.call_len as usize];
    match idx {
        1 => {
            push(&mut buf, &mut n, b"CQ CQ DE ");
            push(&mut buf, &mut n, call);
            push(&mut buf, &mut n, b" K");
        }
        2 => {
            push(&mut buf, &mut n, b"DE ");
            push(&mut buf, &mut n, call);
            push(&mut buf, &mut n, b" 599 K");
        }
        3 => {
            push(&mut buf, &mut n, b"TU 73 DE ");
            push(&mut buf, &mut n, call);
        }
        _ => {
            push(&mut buf, &mut n, b"VVV DE ");
            push(&mut buf, &mut n, call);
            push(&mut buf, &mut n, b" BCN");
        }
    }
    s.macro_buf = buf;
    s.macro_len = n;
    s.macro_pos = 0;
    s.macro_bits = 0;
    s.macro_bit_idx = 0;
    s.macro_phase = 2; // trigger immediate fetch of first char
    s.macro_timer = 0;
}

fn advance_macro(api: &Api, dt: u32) {
    let s = st();
    if s.macro_phase == 0 {
        return;
    }
    if s.macro_timer > dt {
        s.macro_timer -= dt;
        return;
    }
    s.macro_timer = 0;
    let dit = s.cfg.dit_100us();

    match s.macro_phase {
        1 => {
            // End of element -> intra-character 1-dit space
            set_key(api, false);
            s.macro_phase = 2;
            s.macro_timer = dit;
        }
        2 | 3 => {
            if s.macro_bit_idx > 0 {
                s.macro_bit_idx -= 1;
                let is_dah = (s.macro_bits >> s.macro_bit_idx) & 1 != 0;
                set_key(api, true);
                s.macro_phase = 1;
                s.macro_timer = if is_dah { dit * 3 } else { dit };
                return;
            }
            // Need next character
            while s.macro_pos < s.macro_len {
                let ch = s.macro_buf[s.macro_pos];
                s.macro_pos += 1;
                if ch == b' ' {
                    s.macro_phase = 3;
                    s.macro_timer = dit * 4; // +2 char gap + 1 intra = 7 dits
                    return;
                }
                let code = morse_code(ch);
                if code != 0 {
                    // Find highest set sentinel bit
                    let mut top = 7u8;
                    while top > 0 && (code >> top) & 1 == 0 {
                        top -= 1;
                    }
                    s.macro_bits = code;
                    s.macro_bit_idx = top;
                    if s.macro_phase == 2 && s.macro_pos > 1 {
                        // Inter-character gap (2 more dits after 1-dit intra)
                        s.macro_phase = 3;
                        s.macro_timer = dit * 2;
                        return;
                    }
                    // Start first element immediately
                    s.macro_bit_idx -= 1;
                    let is_dah = (s.macro_bits >> s.macro_bit_idx) & 1 != 0;
                    set_key(api, true);
                    s.macro_phase = 1;
                    s.macro_timer = if is_dah { dit * 3 } else { dit };
                    return;
                }
            }
            // Macro complete
            s.macro_phase = 0;
            set_key(api, false);
        }
        _ => {
            s.macro_phase = 0;
        }
    }
}

fn tick(api: &Api, dt_100us: u32) -> AppResult {
    let s = st();

    // Tap commit timeout while editing callsign
    if s.editing_call && s.tap_key != 0xFF {
        if s.tap_timer > dt_100us {
            s.tap_timer -= dt_100us;
        } else {
            s.tap_key = 0xFF;
            s.list_dirty = true;
        }
    }

    // 1. Straight key on PTT / external K1 key has top priority
    let ptt = bus::ptt_pressed();
    if ptt {
        s.macro_phase = 0;
        s.elem_active = false;
        set_key(api, true);
    } else if s.macro_phase != 0 {
        advance_macro(api, dt_100us);
    } else {
        // 2. Built-in iambic keyer (* = dit, # = dah when on KEYER row)
        let dit = s.cfg.dit_100us();
        if s.elem_active {
            if s.elem_timer > dt_100us {
                s.elem_timer -= dt_100us;
            } else if !s.elem_gap {
                set_key(api, false);
                s.elem_gap = true;
                s.elem_timer = dit;
            } else {
                s.elem_active = false;
                s.elem_gap = false;
            }
        }
        if !s.elem_active {
            if s.dit_held && s.dah_held {
                let dah = !s.last_was_dah;
                s.last_was_dah = dah;
                set_key(api, true);
                s.elem_active = true;
                s.elem_gap = false;
                s.elem_timer = if dah { dit * 3 } else { dit };
            } else if s.dit_held {
                s.last_was_dah = false;
                set_key(api, true);
                s.elem_active = true;
                s.elem_gap = false;
                s.elem_timer = dit;
            } else if s.dah_held {
                s.last_was_dah = true;
                set_key(api, true);
                s.elem_active = true;
                s.elem_gap = false;
                s.elem_timer = dit * 3;
            } else if s.key_down {
                set_key(api, false);
            }
        }
    }

    // 3. Semi-break-in hang timer -> return to zero-IF CW RX
    if s.tx_armed && !s.key_down && s.macro_phase == 0 && !s.elem_active {
        if s.hang_100us > dt_100us {
            s.hang_100us -= dt_100us;
        } else {
            disarm_tx(api);
        }
    }

    // 4. Periodic beacon timer
    let bsec = BEACON_SECS[s.cfg.beacon as usize & 7];
    if bsec > 0 && !s.tx_armed && s.macro_phase == 0 && !s.editing_call {
        s.beacon_100us += dt_100us;
        if s.beacon_100us >= bsec as u32 * 10_000 {
            s.beacon_100us = 0;
            start_macro(4);
        }
    }

    // 5. Save banner timeout
    if s.save_banner > 0 {
        s.save_banner = s.save_banner.saturating_sub(dt_100us);
        if s.save_banner == 0 {
            s.header_dirty = true;
        }
    }

    // 6. Live RSSI + AF zero-beat amplitude bar while receiving
    s.meter_timer += dt_100us;
    if !s.tx_armed && s.meter_timer >= METER_100US {
        s.meter_timer = 0;
        let r = (api.read_rssi)();
        let af = bus::read(R_AF_AMP) & 0x007F;
        if r.abs_diff(s.rssi) >= 2 || af.abs_diff(s.af_amp) >= 3 {
            s.rssi = r;
            s.af_amp = af;
            s.header_dirty = true;
        }
    }

    AppResult::Continue
}

fn save_cfg(api: &Api) {
    let s = st();
    let b = s.cfg.to_bytes();
    if (api.nor_erase_sector)(CFG_FLASH_ADDR) {
        let _ = (api.nor_write)(CFG_FLASH_ADDR, b.as_ptr(), b.len() as u32);
        s.save_banner = SAVE_MSG_100US;
        s.header_dirty = true;
    }
}

fn ensure_visible(s: &mut State) {
    if s.sel < s.scroll {
        s.scroll = s.sel;
    } else if s.sel >= s.scroll + VISIBLE_ROWS {
        s.scroll = s.sel + 1 - VISIBLE_ROWS;
    }
}

fn step_row(api: &Api, row: Row, up: bool) {
    let s = st();
    let c = &mut s.cfg;
    let mut retune = false;
    match row {
        Row::Keyer => {}
        Row::Mode => {
            c.mcw = !c.mcw;
            retune = true;
        }
        Row::Wpm => {
            c.wpm = if up { (c.wpm + 1).min(35) } else { c.wpm.saturating_sub(1).max(5) };
        }
        Row::Pitch => {
            c.pitch_hz = if up { (c.pitch_hz + 50).min(1000) } else { c.pitch_hz.saturating_sub(50).max(400) };
            retune = true;
        }
        Row::Rit => {
            c.rit_hz = if up { (c.rit_hz + 50).min(1500) } else { (c.rit_hz - 50).max(-1500) };
            retune = true;
        }
        Row::Power => {
            c.power = match (c.power, up) {
                (2, true) => 1, (1, true) => 0, (0, true) => 2,
                (2, false) => 0, (0, false) => 1, _ => 2,
            };
        }
        Row::Sidetone => {
            c.sidetone = if up { (c.sidetone + 1).min(3) } else { c.sidetone.saturating_sub(1) };
        }
        Row::Beacon => {
            c.beacon = if up { (c.beacon + 1) % 5 } else { (c.beacon + 4) % 5 };
            s.beacon_100us = 0;
        }
        Row::Call => {}
    }
    if retune && !s.tx_armed {
        enter_cw_rx(api);
    }
}

fn handle_call_key(api: &Api, id: u8, kind: u8) -> AppResult {
    if kind != KIND_SINGLE {
        return AppResult::Continue;
    }
    let s = st();
    match id {
        0..=9 => {
            let group = TAPS[id as usize];
            if s.tap_key == id && s.cfg.call_len > 0 {
                s.tap_idx = (s.tap_idx + 1) % group.len() as u8;
                let pos = s.cfg.call_len as usize - 1;
                s.cfg.call[pos] = group[s.tap_idx as usize];
            } else if (s.cfg.call_len as usize) < CALL_MAX {
                s.tap_key = id;
                s.tap_idx = 0;
                let pos = s.cfg.call_len as usize;
                s.cfg.call[pos] = group[0];
                s.cfg.call_len += 1;
            }
            s.tap_timer = 10_000;
            s.list_dirty = true;
        }
        KEY_EXIT => {
            if s.cfg.call_len > 0 {
                s.cfg.call_len -= 1;
                s.cfg.call[s.cfg.call_len as usize] = b' ';
                s.tap_key = 0xFF;
                s.list_dirty = true;
            } else {
                s.editing_call = false;
                s.footer_dirty = true;
                s.list_dirty = true;
            }
        }
        KEY_MENU => {
            s.editing_call = false;
            s.tap_key = 0xFF;
            save_cfg(api);
            s.footer_dirty = true;
            s.list_dirty = true;
        }
        _ => {}
    }
    AppResult::Continue
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let s = st();
    if s.editing_call {
        return handle_call_key(api, id, kind);
    }

    // Real-time iambic paddle on * / # when row 0 (KEYER) is selected
    if ROWS[s.sel] == Row::Keyer {
        if id == KEY_STAR {
            if kind == KIND_PRESS { s.dit_held = true; s.macro_phase = 0; }
            else if kind == KIND_RELEASE { s.dit_held = false; }
            return AppResult::Continue;
        }
        if id == KEY_POUND {
            if kind == KIND_PRESS { s.dah_held = true; s.macro_phase = 0; }
            else if kind == KIND_RELEASE { s.dah_held = false; }
            return AppResult::Continue;
        }
    }

    if kind != KIND_SINGLE && kind != KIND_REPEAT {
        return AppResult::Continue;
    }

    let row = ROWS[s.sel];
    match id {
        KEY_UP => {
            s.dit_held = false;
            s.dah_held = false;
            s.sel = (s.sel + ROWS.len() - 1) % ROWS.len();
            ensure_visible(s);
        }
        KEY_DOWN => {
            s.dit_held = false;
            s.dah_held = false;
            s.sel = (s.sel + 1) % ROWS.len();
            ensure_visible(s);
        }
        KEY_POUND => step_row(api, row, true),
        KEY_STAR => step_row(api, row, false),
        KEY_1 | KEY_2 | KEY_3 | KEY_4 if kind == KIND_SINGLE => {
            start_macro(id);
        }
        KEY_0 if kind == KIND_SINGLE => {
            s.cfg.rit_hz = 0;
            if !s.tx_armed {
                enter_cw_rx(api);
            }
        }
        KEY_AB if kind == KIND_SINGLE => {
            s.cfg.mcw = !s.cfg.mcw;
            if !s.tx_armed {
                enter_cw_rx(api);
            }
        }
        KEY_MENU if kind == KIND_SINGLE => {
            if row == Row::Call {
                s.editing_call = true;
                s.tap_key = 0xFF;
                s.footer_dirty = true;
            } else {
                save_cfg(api);
            }
        }
        KEY_EXIT if kind == KIND_SINGLE => {
            if s.macro_phase != 0 {
                s.macro_phase = 0;
                disarm_tx(api);
            } else {
                leave(api);
                return AppResult::Exit;
            }
        }
        _ => return AppResult::Continue,
    }
    s.header_dirty = true;
    s.list_dirty = true;
    AppResult::Continue
}

// --- UI ---

struct Buf {
    b: [u8; 22],
    n: usize,
}

impl Buf {
    fn new() -> Self { Buf { b: [0; 22], n: 0 } }
    fn s(&mut self, t: &[u8]) {
        for &c in t {
            if self.n < self.b.len() { self.b[self.n] = c; self.n += 1; }
        }
    }
    fn u(&mut self, mut v: u32) {
        let mut tmp = [0u8; 10];
        let mut i = tmp.len();
        loop {
            i -= 1;
            tmp[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 { break; }
        }
        self.s(&tmp[i..]);
    }
}

fn text(api: &Api, x: i16, y: i16, s: &[u8], fg: u16, bg: u16, font: u8) {
    (api.draw_text)(x, y, s.as_ptr(), s.len() as u16, fg, bg, font);
}

fn row_label(row: Row) -> &'static [u8] {
    match row {
        Row::Keyer => b"PADDLE */#",
        Row::Mode => b"CW MODE",
        Row::Wpm => b"SPEED",
        Row::Pitch => b"BFO PITCH",
        Row::Rit => b"RX RIT",
        Row::Power => b"TX POWER",
        Row::Sidetone => b"SIDETONE",
        Row::Beacon => b"BEACON (M4)",
        Row::Call => b"CALLSIGN",
    }
}

fn format_val(row: Row, s: &State, b: &mut Buf) {
    let c = &s.cfg;
    match row {
        Row::Keyer => b.s(if s.macro_phase != 0 { b"SENDING" } else { b"READY" }),
        Row::Mode => b.s(if c.mcw { b"FM MCW" } else { b"A1A CW" }),
        Row::Wpm => { b.u(c.wpm as u32); b.s(b" WPM"); }
        Row::Pitch => { b.u(c.pitch_hz as u32); b.s(b" HZ"); }
        Row::Rit => {
            if c.rit_hz > 0 { b.s(b"+"); } else if c.rit_hz < 0 { b.s(b"-"); }
            b.u(c.rit_hz.unsigned_abs() as u32);
            b.s(b" HZ");
        }
        Row::Power => b.s(match c.power { 0 => b"HIGH", 1 => b"MID", _ => b"LOW" }),
        Row::Sidetone => b.s(match c.sidetone { 0 => b"OFF", 1 => b"LOW", 2 => b"MED", _ => b"HIGH" }),
        Row::Beacon => {
            let sec = BEACON_SECS[c.beacon as usize & 7];
            if sec == 0 { b.s(b"OFF"); } else { b.u(sec as u32); b.s(b"S"); }
        }
        Row::Call => {
            b.s(&c.call[..c.call_len as usize]);
            if s.editing_call { b.s(b"_"); }
        }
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
        text(api, 4, 1, b"HXZ CW", AMBER, TITLE_BG, F6);

        let mut f = [0u8; 12];
        let n = (api.fmt_freq)(s.base_hz, f.as_mut_ptr()) as usize;
        text(api, 4, 15, &f[..n.min(f.len())], WHITE, BLACK, F6);
        text(api, 4, 27, b"SIG", GRAY, BLACK, F5);
        text(api, 84, 27, b"AF", GRAY, BLACK, F5);
    }

    if s.header_dirty {
        s.header_dirty = false;
        let (badge, bfg): (&[u8], u16) = if s.save_banner > 0 {
            (b"SAVED", AMBER)
        } else if s.key_down {
            (b"  KEY", RED)
        } else if s.tx_armed {
            (b"   TX", AMBER)
        } else {
            (b"   RX", GREEN)
        };
        text(api, 124, 1, badge, bfg, TITLE_BG, F6);

        let mode_lbl: &[u8] = if s.cfg.mcw { b"MCW" } else { b"A1A" };
        text(api, 92, 15, mode_lbl, AMBER, BLACK, F6);

        let mut sb = Buf::new();
        sb.u(s.cfg.wpm as u32);
        sb.s(b"W ");
        text(api, 124, 15, &sb.b[..sb.n.min(5)], GRAY, BLACK, F6);

        // Live RSSI bar (x=22..78, w=56) and AF zero-beat bar (x=98..154, w=56)
        let rw = ((s.rssi.saturating_sub(40) as u32 * 56) / 100).min(56) as u16;
        (api.fill_rect)(22, 28, rw, 5, AMBER);
        (api.fill_rect)(22 + rw as i16, 28, 56 - rw, 5, TITLE_BG);

        let aw = ((s.af_amp as u32 * 56) / 127).min(56) as u16;
        (api.fill_rect)(98, 28, aw, 5, GREEN);
        (api.fill_rect)(98 + aw as i16, 28, 56 - aw, 5, TITLE_BG);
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
            while lb.n < 18 { lb.s(b" "); }
            let mut vb = Buf::new();
            format_val(row, s, &mut vb);
            while vb.n < 12 { vb.s(b" "); }

            (api.fill_rect)(0, y, SCREEN_W, 2, bg);
            (api.fill_rect)(0, y + 10, SCREEN_W, 1, bg);
            (api.fill_rect)(0, y + 2, 4, 8, bg);
            text(api, 4, y + 2, &lb.b[..18], WHITE, bg, F5);
            let vfg = if row == Row::Call && s.editing_call { AMBER } else { GREEN };
            text(api, VALUE_X - 2, y + 2, &vb.b[..12], vfg, bg, F5);
            (api.fill_rect)(VALUE_X + 58, y + 2, 6, 8, bg);
        }
    }

    if s.footer_dirty {
        s.footer_dirty = false;
        (api.fill_rect)(0, 118, SCREEN_W, 10, BLACK);
        let hint: &[u8] = if s.editing_call {
            b"0-9 TYPE  EXIT DEL  MENU SAVE"
        } else {
            b"PTT KEY 1-4 MACRO  MENU SAVE"
        };
        text(api, 4, 118, hint, GRAY, BLACK, F5);
    }
    AppResult::Continue
}
