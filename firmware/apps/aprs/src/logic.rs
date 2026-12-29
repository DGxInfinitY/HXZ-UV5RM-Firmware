//! APRS: Standalone 1200-baud Bell 202 AFSK AX.25 UI APRS beacon transmitter
//! for HXZ Firmware (BK4819 & BK4829).
//!
//! Encodes standard AX.25 UI frames with CRC-16-CCITT FCS, HDLC bit-stuffing,
//! NRZI encoding, and crystal-timed 1200/2200 Hz tones via BK4819 REG_71.
//! Imports observer coordinates from radio settings or lets you edit & persist
//! callsign, SSID, path, symbol, lat/lon, power, and auto-beacon interval.

use bf5rh_abi::{Api, AppEvent, AppResult, SETTING_COORD_NOT_SET};

#[cfg(target_os = "none")]
mod bus {
    use core::ptr::{read_volatile, write_volatile};

    const A: usize = 0x4800_0000;
    const C: usize = 0x4800_0800;
    const IDT: usize = 0x10;
    const SCR: usize = 0x18;
    const CLR: usize = 0x28;
    const LE: u32 = 1 << 13;
    const SCK: u32 = 1 << 2;
    const SDA: u32 = 1 << 3;
    const PTT: u32 = 1 << 10;

    const SYST_CSR: *mut u32 = 0xE000_E010 as *mut u32;
    const SYST_RVR: *mut u32 = 0xE000_E014 as *mut u32;
    const SYST_CVR: *mut u32 = 0xE000_E018 as *mut u32;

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

    pub fn syst_start() -> u32 {
        unsafe {
            write_volatile(SYST_CSR, 0);
            write_volatile(SYST_RVR, 0x00FF_FFFF);
            write_volatile(SYST_CVR, 0);
            write_volatile(SYST_CSR, 0x05);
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
mod bus {
    pub fn ptt_pressed() -> bool { false }
    pub fn write(_a: u8, _v: u16) {}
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
const VISIBLE_ROWS: usize = 8;
const ROW_Y: i16 = 27;
const ROW_H: i16 = 11;
const VALUE_X: i16 = 94;

// BK4819 registers for Bell 202 AFSK
const R_FILTER: u8 = 0x2B;
const R_STATE: u8 = 0x30;
const R_TONE_GAIN: u8 = 0x70;
const R_TONE_FREQ: u8 = 0x71;
const STATE_TX_TONE: u16 = 0xC3FA;

// 1200 Hz = 1200 * 1_032_444 / 100_000 = 12389; 2200 Hz = 22714
const TONE_MARK_1200: u16 = 12_389;
const TONE_SPACE_2200: u16 = 22_714;
const CYCLES_PER_BIT: u32 = 100_000; // 120 MHz / 1200 bps = 100,000 exact

const CFG_FLASH_ADDR: u32 = 0x1F_7000;
const CFG_MAGIC: [u8; 4] = *b"APR1";
const SETTINGS_BYTES: usize = 168;
const CALL_MAX: usize = 6;
const SAVE_MSG_100US: u32 = 15_000;

const FREQ_PRESETS: [u32; 4] = [
    144_390_000, // US/NA APRS
    145_825_000, // ISS / Satellite APRS
    144_800_000, // EU APRS
    0,           // Current VFO/Channel
];
const FREQ_NAMES: [&[u8]; 4] = [b"144.390 US", b"145.825 ISS", b"144.800 EU", b"MASTER VFO"];
const PATH_NAMES: [&[u8]; 4] = [b"WIDE1-1", b"WIDE1,W2-1", b"ARISS", b"DIRECT"];
const SYMBOLS: [(u8, &[u8]); 6] = [
    (b'[', b"HT/WALK"),
    (b'>', b"CAR"),
    (b'-', b"HOME"),
    (b'b', b"BIKE"),
    (b'O', b"BALLOON"),
    (b'k', b"TRUCK"),
];
const AUTO_MINS: [u8; 5] = [0, 1, 2, 5, 10];
const TAPS: [&[u8]; 10] = [
    b"0", b"1", b"ABC2", b"DEF3", b"GHI4", b"JKL5", b"MNO6", b"PQRS7", b"TUV8", b"WXYZ9",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Send,
    Freq,
    Call,
    Ssid,
    Path,
    Symbol,
    Lat,
    Lon,
    Power,
    ToneGain,
    AutoBcn,
}

const ROWS: [Row; 11] = [
    Row::Send,
    Row::Freq,
    Row::Call,
    Row::Ssid,
    Row::Path,
    Row::Symbol,
    Row::Lat,
    Row::Lon,
    Row::Power,
    Row::ToneGain,
    Row::AutoBcn,
];

#[derive(Clone, Copy)]
struct Config {
    freq_idx: u8,
    call: [u8; CALL_MAX],
    call_len: u8,
    ssid: u8,       // 0..=15
    path_idx: u8,   // 0..=3
    sym_idx: u8,    // 0..=5
    lat_1e4: i32,   // degrees * 10_000 (e.g. 361699 = 36.1699 N)
    lon_1e4: i32,   // degrees * 10_000 (e.g. -1151398 = 115.1398 W)
    power: u8,      // 0=High, 1=Mid, 2=Low
    tone_gain: u8,  // 20..=90 (REG_70[14:8])
    auto_idx: u8,   // 0..=4 index into AUTO_MINS
}

impl Config {
    const DEFAULT: Self = Config {
        freq_idx: 0,
        call: *b"N0CALL",
        call_len: 6,
        ssid: 7,
        path_idx: 0,
        sym_idx: 0,
        lat_1e4: 397392,
        lon_1e4: -1049903,
        power: 2,
        tone_gain: 56,
        auto_idx: 0,
    };

    fn to_bytes(&self) -> [u8; 32] {
        let mut b = [0u8; 32];
        b[0..4].copy_from_slice(&CFG_MAGIC);
        b[4] = self.freq_idx;
        b[5..11].copy_from_slice(&self.call);
        b[11] = self.call_len;
        b[12] = self.ssid;
        b[13] = self.path_idx;
        b[14] = self.sym_idx;
        b[15..19].copy_from_slice(&self.lat_1e4.to_le_bytes());
        b[19..23].copy_from_slice(&self.lon_1e4.to_le_bytes());
        b[23] = self.power;
        b[24] = self.tone_gain;
        b[25] = self.auto_idx;
        let mut chk: u8 = 0xA5;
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
        let mut chk: u8 = 0xA5;
        for i in 0..31 {
            chk = chk.wrapping_add(b[i]);
        }
        if b[31] != chk {
            return None;
        }
        let mut call = [b' '; CALL_MAX];
        call.copy_from_slice(&b[5..11]);
        Some(Config {
            freq_idx: b[4].min(3),
            call,
            call_len: b[11].min(CALL_MAX as u8),
            ssid: b[12].min(15),
            path_idx: b[13].min(3),
            sym_idx: b[14].min(5),
            lat_1e4: i32::from_le_bytes([b[15], b[16], b[17], b[18]]).clamp(-900_000, 900_000),
            lon_1e4: i32::from_le_bytes([b[19], b[20], b[21], b[22]]).clamp(-1_800_000, 1_800_000),
            power: b[23].min(2),
            tone_gain: b[24].clamp(20, 90),
            auto_idx: b[25].min(4),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditMode {
    None,
    Call,
    Lat,
    Lon,
}

struct State {
    master_hz: u32,
    cfg: Config,
    sel: usize,
    scroll: usize,
    saved_settings: [u8; SETTINGS_BYTES],
    has_saved_settings: bool,
    tx_count: u16,
    tx_active: bool,
    tx_refused: bool,
    auto_100us: u32,
    save_banner: u32,
    edit: EditMode,
    tap_key: u8,
    tap_idx: u8,
    tap_timer: u32,
    coord_buf: [u8; 9],
    coord_len: u8,
    coord_neg: bool,
    ptt_was_down: bool,
    full_dirty: bool,
    header_dirty: bool,
    list_dirty: bool,
    footer_dirty: bool,
}

static mut STATE: State = State {
    master_hz: 144_390_000,
    cfg: Config::DEFAULT,
    sel: 0,
    scroll: 0,
    saved_settings: [0; SETTINGS_BYTES],
    has_saved_settings: false,
    tx_count: 0,
    tx_active: false,
    tx_refused: false,
    auto_100us: 0,
    save_banner: 0,
    edit: EditMode::None,
    tap_key: 0xFF,
    tap_idx: 0,
    tap_timer: 0,
    coord_buf: [0; 9],
    coord_len: 0,
    coord_neg: false,
    ptt_was_down: false,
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

fn enter_aprs_rx(api: &Api) {
    let s = st();
    let hz = active_freq(s);
    (api.set_modulation)(0);
    (api.set_rx_freq)(hz);
    (api.set_tx_freq)(hz);
    (api.set_bandwidth)(true);
    (api.set_power)(s.cfg.power);
    (api.set_subaudio_rx)(0);
    (api.set_subaudio_tx)(0);
    (api.set_sql_level)(2);
    (api.enter_rx)();
}

fn enter(api: &Api) -> AppResult {
    let s = st();
    s.master_hz = (api.get_master_freq)();

    s.has_saved_settings = (api.settings_read)(s.saved_settings.as_mut_ptr(), SETTINGS_BYTES as u16);
    if s.has_saved_settings {
        let mut clean = s.saved_settings;
        clean[1] = 0;  // STE off
        clean[5] = 0;  // dual standby off
        clean[6] = 0;  // vox off
        clean[9] = 0;  // beeps off
        clean[10] = 0; // roger off
        clean[15] = 0; // power save off
        clean[18] = 0; // ani off
        (api.settings_preview)(clean.as_ptr(), SETTINGS_BYTES as u16);
    }

    let mut buf = [0u8; 32];
    if (api.nor_read)(CFG_FLASH_ADDR, buf.as_mut_ptr(), 32) {
        if let Some(c) = Config::from_bytes(&buf) {
            s.cfg = c;
        } else {
            s.cfg = Config::DEFAULT;
            import_obs_coords(api, &mut s.cfg);
        }
    } else {
        s.cfg = Config::DEFAULT;
        import_obs_coords(api, &mut s.cfg);
    }

    (api.set_tx_enabled)(false);
    (api.set_backlight_hold)(true);
    s.sel = 0;
    s.scroll = 0;
    s.tx_count = 0;
    s.tx_active = false;
    s.tx_refused = false;
    s.auto_100us = 0;
    s.save_banner = 0;
    s.edit = EditMode::None;
    s.tap_key = 0xFF;
    s.coord_len = 0;
    s.ptt_was_down = bus::ptt_pressed();
    s.full_dirty = true;
    s.header_dirty = true;
    s.list_dirty = true;
    s.footer_dirty = true;

    enter_aprs_rx(api);
    AppResult::Continue
}

fn import_obs_coords(api: &Api, cfg: &mut Config) {
    let lat = (api.settings_get)(5) as i32;
    let lon = (api.settings_get)(6) as i32;
    if lat != SETTING_COORD_NOT_SET && lon != SETTING_COORD_NOT_SET {
        // settings coords are 1e-5 degrees -> convert to 1e-4 degrees
        cfg.lat_1e4 = (lat / 10).clamp(-900_000, 900_000);
        cfg.lon_1e4 = (lon / 10).clamp(-1_800_000, 1_800_000);
    }
}

fn leave(api: &Api) {
    let s = st();
    (api.set_tx_enabled)(false);
    if s.has_saved_settings {
        (api.settings_preview)(s.saved_settings.as_ptr(), SETTINGS_BYTES as u16);
    }
}

// --- AX.25 UI Frame + Bell 202 AFSK Modulator ---

fn push_ax25_addr(out: &mut [u8], pos: &mut usize, call: &[u8], ssid: u8, last: bool) {
    for i in 0..6 {
        let ch = if i < call.len() && call[i] != 0 { call[i] } else { b' ' };
        out[*pos] = ch << 1;
        *pos += 1;
    }
    out[*pos] = 0x60 | ((ssid & 0x0F) << 1) | if last { 1 } else { 0 };
    *pos += 1;
}

fn push_two_digits(out: &mut [u8], pos: &mut usize, v: u32) {
    out[*pos] = b'0' + ((v / 10) % 10) as u8;
    out[*pos + 1] = b'0' + (v % 10) as u8;
    *pos += 2;
}

fn build_aprs_frame(cfg: &Config, out: &mut [u8; 96]) -> usize {
    let mut n = 0usize;
    // Destination: APZ001-0
    push_ax25_addr(out, &mut n, b"APZ001", 0, false);
    // Source: CALL-SSID
    let direct = cfg.path_idx == 3;
    let call = &cfg.call[..cfg.call_len as usize];
    push_ax25_addr(out, &mut n, call, cfg.ssid, direct);
    // Path
    match cfg.path_idx {
        0 => push_ax25_addr(out, &mut n, b"WIDE1", 1, true),
        1 => {
            push_ax25_addr(out, &mut n, b"WIDE1", 1, false);
            push_ax25_addr(out, &mut n, b"WIDE2", 1, true);
        }
        2 => push_ax25_addr(out, &mut n, b"ARISS", 0, true),
        _ => {}
    }
    // Control (UI=0x03) + PID (No L3=0xF0)
    out[n] = 0x03; n += 1;
    out[n] = 0xF0; n += 1;

    // APRS uncompressed position: !DDMM.MMN/DDDMM.MMW<sym>HXZ UV-5RM
    out[n] = b'!'; n += 1;

    let lat_abs = cfg.lat_1e4.unsigned_abs();
    let lat_deg = lat_abs / 10_000;
    let lat_min_100 = (lat_abs % 10_000) * 60 / 100; // hundredths of arc-minute
    push_two_digits(out, &mut n, lat_deg);
    push_two_digits(out, &mut n, lat_min_100 / 100);
    out[n] = b'.'; n += 1;
    push_two_digits(out, &mut n, lat_min_100 % 100);
    out[n] = if cfg.lat_1e4 >= 0 { b'N' } else { b'S' }; n += 1;
    out[n] = b'/'; n += 1;

    let lon_abs = cfg.lon_1e4.unsigned_abs();
    let lon_deg = lon_abs / 10_000;
    let lon_min_100 = (lon_abs % 10_000) * 60 / 100;
    out[n] = b'0' + ((lon_deg / 100) % 10) as u8; n += 1;
    push_two_digits(out, &mut n, lon_deg % 100);
    push_two_digits(out, &mut n, lon_min_100 / 100);
    out[n] = b'.'; n += 1;
    push_two_digits(out, &mut n, lon_min_100 % 100);
    out[n] = if cfg.lon_1e4 >= 0 { b'E' } else { b'W' }; n += 1;

    let sym = SYMBOLS[cfg.sym_idx as usize % SYMBOLS.len()].0;
    out[n] = sym; n += 1;

    let comment = b"HXZ UV-5RM";
    for &c in comment {
        out[n] = c;
        n += 1;
    }

    // CRC-16-CCITT (AX.25 FCS, reflected 0x8408)
    let mut crc: u16 = 0xFFFF;
    for i in 0..n {
        crc ^= out[i] as u16;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0x8408;
            } else {
                crc >>= 1;
            }
        }
    }
    crc ^= 0xFFFF;
    out[n] = (crc & 0xFF) as u8; n += 1;
    out[n] = (crc >> 8) as u8; n += 1;
    n
}

fn transmit_aprs(api: &Api) {
    let s = st();
    let hz = active_freq(s);
    let mut frame = [0u8; 96];
    let frame_len = build_aprs_frame(&s.cfg, &mut frame);

    (api.set_modulation)(0);
    (api.set_tx_freq)(hz);
    (api.set_bandwidth)(true);
    (api.set_power)(s.cfg.power);
    (api.set_subaudio_tx)(0);
    (api.set_tx_enabled)(true);
    (api.set_ptt)(true);
    if (api.tx_state)() & 1 == 0 {
        (api.set_tx_enabled)(false);
        s.tx_refused = true;
        s.footer_dirty = true;
        return;
    }
    s.tx_refused = false;
    s.tx_active = true;

    // Configure BK4819 tone generator for flat Bell 202 AFSK
    bus::write(R_FILTER, 0x0005); // Disable TX pre-emphasis & 300 Hz HPF
    bus::write(R_TONE_GAIN, 0x8000 | ((s.cfg.tone_gain as u16) << 8));
    bus::write(R_STATE, 0x0000); // Required before STATE_TX_TONE on BK4819!
    bus::write(R_STATE, STATE_TX_TONE);
    bus::write(R_TONE_FREQ, TONE_MARK_1200);
    (api.delay_ms)(20);

    let mut tick_ref = bus::syst_start();
    let mut mark = true;
    let mut ones = 0u8;

    let send_bit = |bit: u8, mark: &mut bool, tick_ref: &mut u32| {
        if bit == 0 {
            *mark = !*mark;
            bus::write(R_TONE_FREQ, if *mark { TONE_MARK_1200 } else { TONE_SPACE_2200 });
        }
        *tick_ref = bus::syst_wait(*tick_ref, CYCLES_PER_BIT);
    };

    // 40 preamble 0x7E flags (~267 ms TXDELAY), unstuffed
    for _ in 0..40 {
        let mut b = 0x7Eu8;
        for _ in 0..8 {
            send_bit(b & 1, &mut mark, &mut tick_ref);
            b >>= 1;
        }
    }

    // Payload + FCS, LSB-first with HDLC bit-stuffing
    for i in 0..frame_len {
        let mut b = frame[i];
        for _ in 0..8 {
            let bit = b & 1;
            b >>= 1;
            send_bit(bit, &mut mark, &mut tick_ref);
            if bit == 1 {
                ones += 1;
                if ones == 5 {
                    send_bit(0, &mut mark, &mut tick_ref);
                    ones = 0;
                }
            } else {
                ones = 0;
            }
        }
    }

    // 4 trailing 0x7E flags, unstuffed
    for _ in 0..4 {
        let mut b = 0x7Eu8;
        for _ in 0..8 {
            send_bit(b & 1, &mut mark, &mut tick_ref);
            b >>= 1;
        }
    }
    bus::syst_stop();

    bus::write(R_TONE_GAIN, 0x0000);
    bus::write(R_TONE_FREQ, 0x0000);
    bus::write(R_FILTER, 0x0000);
    (api.set_ptt)(false);
    (api.set_tx_enabled)(false);
    s.tx_active = false;
    s.tx_count = s.tx_count.wrapping_add(1);
    enter_aprs_rx(api);
    s.header_dirty = true;
    s.list_dirty = true;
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

fn tick(api: &Api, dt_100us: u32) -> AppResult {
    let s = st();
    if s.edit == EditMode::Call && s.tap_key != 0xFF {
        if s.tap_timer > dt_100us {
            s.tap_timer -= dt_100us;
        } else {
            s.tap_key = 0xFF;
            s.list_dirty = true;
        }
    }

    // PTT rising edge triggers an immediate APRS beacon
    let ptt = bus::ptt_pressed();
    if ptt && !s.ptt_was_down && s.edit == EditMode::None {
        transmit_aprs(api);
    }
    s.ptt_was_down = ptt;

    let mins = AUTO_MINS[s.cfg.auto_idx as usize % AUTO_MINS.len()];
    if mins > 0 && s.edit == EditMode::None {
        s.auto_100us += dt_100us;
        if s.auto_100us >= mins as u32 * 600_000 {
            s.auto_100us = 0;
            transmit_aprs(api);
        }
    }

    if s.save_banner > 0 {
        s.save_banner = s.save_banner.saturating_sub(dt_100us);
        if s.save_banner == 0 {
            s.header_dirty = true;
        }
    }
    AppResult::Continue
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
    match row {
        Row::Send => {
            if up { transmit_aprs(api); }
        }
        Row::Freq => {
            c.freq_idx = if up { (c.freq_idx + 1) % 4 } else { (c.freq_idx + 3) % 4 };
            enter_aprs_rx(api);
        }
        Row::Call => {}
        Row::Ssid => {
            c.ssid = if up { (c.ssid + 1) % 16 } else { (c.ssid + 15) % 16 };
        }
        Row::Path => {
            c.path_idx = if up { (c.path_idx + 1) % 4 } else { (c.path_idx + 3) % 4 };
        }
        Row::Symbol => {
            let n = SYMBOLS.len() as u8;
            c.sym_idx = if up { (c.sym_idx + 1) % n } else { (c.sym_idx + n - 1) % n };
        }
        Row::Lat => {
            c.lat_1e4 = (c.lat_1e4 + if up { 100 } else { -100 }).clamp(-900_000, 900_000);
        }
        Row::Lon => {
            c.lon_1e4 = (c.lon_1e4 + if up { 100 } else { -100 }).clamp(-1_800_000, 1_800_000);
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
        Row::AutoBcn => {
            let n = AUTO_MINS.len() as u8;
            c.auto_idx = if up { (c.auto_idx + 1) % n } else { (c.auto_idx + n - 1) % n };
            s.auto_100us = 0;
        }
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
                s.edit = EditMode::None;
                s.footer_dirty = true;
                s.list_dirty = true;
            }
        }
        KEY_MENU => {
            s.edit = EditMode::None;
            s.tap_key = 0xFF;
            save_cfg(api);
            s.footer_dirty = true;
            s.list_dirty = true;
        }
        _ => {}
    }
    AppResult::Continue
}

fn parse_coord_1e4(buf: &[u8], neg: bool, max_abs: i32) -> Option<i32> {
    if buf.is_empty() {
        return None;
    }
    let mut whole: i32 = 0;
    let mut frac: i32 = 0;
    let mut frac_scale: i32 = 1000;
    let mut in_frac = false;
    let mut any_digit = false;
    for &c in buf {
        if c == b'.' {
            if in_frac { return None; }
            in_frac = true;
        } else if (b'0'..=b'9').contains(&c) {
            any_digit = true;
            let d = (c - b'0') as i32;
            if !in_frac {
                whole = whole.saturating_mul(10).saturating_add(d);
            } else if frac_scale > 0 {
                frac += d * frac_scale;
                frac_scale /= 10;
            }
        }
    }
    if !any_digit {
        return None;
    }
    let val = whole.saturating_mul(10_000).saturating_add(frac);
    if val > max_abs {
        return None;
    }
    Some(if neg { -val } else { val })
}

fn handle_coord_key(api: &Api, id: u8, kind: u8) -> AppResult {
    if kind != KIND_SINGLE {
        return AppResult::Continue;
    }
    let s = st();
    match id {
        0..=9 => {
            if (s.coord_len as usize) < s.coord_buf.len() {
                s.coord_buf[s.coord_len as usize] = b'0' + id;
                s.coord_len += 1;
                s.list_dirty = true;
            }
        }
        KEY_POUND => {
            // '#' inserts decimal point '.'
            let has_dot = s.coord_buf[..s.coord_len as usize].contains(&b'.');
            if !has_dot && (s.coord_len as usize) < s.coord_buf.len() {
                s.coord_buf[s.coord_len as usize] = b'.';
                s.coord_len += 1;
                s.list_dirty = true;
            }
        }
        KEY_STAR => {
            // '*' toggles N/S or E/W sign
            s.coord_neg = !s.coord_neg;
            s.list_dirty = true;
        }
        KEY_EXIT => {
            if s.coord_len > 0 {
                s.coord_len -= 1;
                s.list_dirty = true;
            } else {
                s.edit = EditMode::None;
                s.footer_dirty = true;
                s.list_dirty = true;
            }
        }
        KEY_MENU => {
            let max_abs = if s.edit == EditMode::Lat { 900_000 } else { 1_800_000 };
            if let Some(v) = parse_coord_1e4(&s.coord_buf[..s.coord_len as usize], s.coord_neg, max_abs) {
                if s.edit == EditMode::Lat {
                    s.cfg.lat_1e4 = v;
                } else {
                    s.cfg.lon_1e4 = v;
                }
                s.edit = EditMode::None;
                save_cfg(api);
            } else if s.coord_len == 0 {
                // Keep existing value, just apply sign toggle if changed
                if s.edit == EditMode::Lat {
                    let a = s.cfg.lat_1e4.abs();
                    s.cfg.lat_1e4 = if s.coord_neg { -a } else { a };
                } else {
                    let a = s.cfg.lon_1e4.abs();
                    s.cfg.lon_1e4 = if s.coord_neg { -a } else { a };
                }
                s.edit = EditMode::None;
                save_cfg(api);
            } else {
                s.edit = EditMode::None;
            }
            s.footer_dirty = true;
            s.list_dirty = true;
        }
        _ => {}
    }
    AppResult::Continue
}

fn key(api: &Api, id: u8, kind: u8) -> AppResult {
    let s = st();
    match s.edit {
        EditMode::Call => return handle_call_key(api, id, kind),
        EditMode::Lat | EditMode::Lon => return handle_coord_key(api, id, kind),
        EditMode::None => {}
    }
    if kind != KIND_SINGLE && kind != KIND_REPEAT {
        return AppResult::Continue;
    }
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
        1 | 3 if kind == KIND_SINGLE && matches!(row, Row::Lat | Row::Lon) => {
            // Quick +/- 1.00 degree coarse step with keys 1 (-) and 3 (+)
            let delta = if id == 3 { 10_000 } else { -10_000 };
            if row == Row::Lat {
                s.cfg.lat_1e4 = (s.cfg.lat_1e4 + delta).clamp(-900_000, 900_000);
            } else {
                s.cfg.lon_1e4 = (s.cfg.lon_1e4 + delta).clamp(-1_800_000, 1_800_000);
            }
        }
        KEY_BAND if kind == KIND_SINGLE => transmit_aprs(api),
        KEY_MENU if kind == KIND_SINGLE => {
            if row == Row::Send {
                transmit_aprs(api);
            } else if row == Row::Call {
                s.edit = EditMode::Call;
                s.tap_key = 0xFF;
                s.footer_dirty = true;
            } else if row == Row::Lat || row == Row::Lon {
                s.edit = if row == Row::Lat { EditMode::Lat } else { EditMode::Lon };
                s.coord_len = 0;
                s.coord_neg = if row == Row::Lat { s.cfg.lat_1e4 < 0 } else { s.cfg.lon_1e4 < 0 };
                s.footer_dirty = true;
            } else {
                save_cfg(api);
            }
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
    fn coord(&mut self, v_1e4: i32, pos: u8, neg: u8) {
        let a = v_1e4.unsigned_abs();
        self.u(a / 10_000);
        self.s(b".");
        let frac = a % 10_000;
        if frac < 1000 { self.s(b"0"); }
        if frac < 100 { self.s(b"0"); }
        if frac < 10 { self.s(b"0"); }
        self.u(frac);
        self.s(&[if v_1e4 >= 0 { pos } else { neg }]);
    }
}

fn text(api: &Api, x: i16, y: i16, s: &[u8], fg: u16, bg: u16, font: u8) {
    (api.draw_text)(x, y, s.as_ptr(), s.len() as u16, fg, bg, font);
}

fn row_label(row: Row) -> &'static [u8] {
    match row {
        Row::Send => b"SEND BEACON",
        Row::Freq => b"APRS FREQ",
        Row::Call => b"CALLSIGN",
        Row::Ssid => b"SSID",
        Row::Path => b"DIGI PATH",
        Row::Symbol => b"SYMBOL",
        Row::Lat => b"LATITUDE",
        Row::Lon => b"LONGITUDE",
        Row::Power => b"TX POWER",
        Row::ToneGain => b"AFSK GAIN",
        Row::AutoBcn => b"AUTO BEACON",
    }
}

fn format_val(row: Row, s: &State, b: &mut Buf) {
    let c = &s.cfg;
    match row {
        Row::Send => { b.s(b"TX #"); b.u(s.tx_count as u32); }
        Row::Freq => b.s(FREQ_NAMES[c.freq_idx as usize & 3]),
        Row::Call => {
            b.s(&c.call[..c.call_len as usize]);
            if s.edit == EditMode::Call { b.s(b"_"); }
        }
        Row::Ssid => { b.s(b"-"); b.u(c.ssid as u32); }
        Row::Path => b.s(PATH_NAMES[c.path_idx as usize & 3]),
        Row::Symbol => b.s(SYMBOLS[c.sym_idx as usize % SYMBOLS.len()].1),
        Row::Lat => {
            if s.edit == EditMode::Lat {
                b.s(&s.coord_buf[..s.coord_len as usize]);
                b.s(&[if s.coord_neg { b'S' } else { b'N' }, b'_']);
            } else {
                b.coord(c.lat_1e4, b'N', b'S');
            }
        }
        Row::Lon => {
            if s.edit == EditMode::Lon {
                b.s(&s.coord_buf[..s.coord_len as usize]);
                b.s(&[if s.coord_neg { b'W' } else { b'E' }, b'_']);
            } else {
                b.coord(c.lon_1e4, b'E', b'W');
            }
        }
        Row::Power => b.s(match c.power { 0 => b"HIGH", 1 => b"MID", _ => b"LOW" }),
        Row::ToneGain => b.u(c.tone_gain as u32),
        Row::AutoBcn => {
            let m = AUTO_MINS[c.auto_idx as usize % AUTO_MINS.len()];
            if m == 0 { b.s(b"OFF"); } else { b.u(m as u32); b.s(b" MIN"); }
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
        text(api, 4, 1, b"HXZ APRS 1200", AMBER, TITLE_BG, F6);
    }

    if s.header_dirty {
        s.header_dirty = false;
        let (badge, bfg): (&[u8], u16) = if s.save_banner > 0 {
            (b"SAVED", AMBER)
        } else if s.tx_active {
            (b"   TX", RED)
        } else {
            (b"  RDY", GREEN)
        };
        text(api, 124, 1, badge, bfg, TITLE_BG, F6);

        let mut f = [0u8; 12];
        let n = (api.fmt_freq)(active_freq(s), f.as_mut_ptr()) as usize;
        text(api, 4, 15, &f[..n.min(f.len())], WHITE, BLACK, F6);

        let mut sb = Buf::new();
        sb.s(&s.cfg.call[..s.cfg.call_len as usize]);
        sb.s(b"-");
        sb.u(s.cfg.ssid as u32);
        while sb.n < 9 { sb.s(b" "); }
        text(api, 96, 15, &sb.b[..9], AMBER, BLACK, F6);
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
            while lb.n < 17 { lb.s(b" "); }
            let mut vb = Buf::new();
            format_val(row, s, &mut vb);
            while vb.n < 13 { vb.s(b" "); }

            (api.fill_rect)(0, y, SCREEN_W, 2, bg);
            (api.fill_rect)(0, y + 10, SCREEN_W, 1, bg);
            (api.fill_rect)(0, y + 2, 4, 8, bg);
            text(api, 4, y + 2, &lb.b[..17], WHITE, bg, F5);
            let editing_this = (row == Row::Call && s.edit == EditMode::Call)
                || (row == Row::Lat && s.edit == EditMode::Lat)
                || (row == Row::Lon && s.edit == EditMode::Lon);
            let vfg = if row == Row::Send || editing_this { AMBER } else { GREEN };
            text(api, VALUE_X - 4, y + 2, &vb.b[..13], vfg, bg, F5);
            (api.fill_rect)(VALUE_X + 61, y + 2, 5, 8, bg);
        }
    }

    if s.footer_dirty {
        s.footer_dirty = false;
        (api.fill_rect)(0, 118, SCREEN_W, 10, BLACK);
        let hint: &[u8] = if s.tx_refused {
            b"TX REFUSED: CHECK TXINH/FLOCK"
        } else if s.edit == EditMode::Call {
            b"0-9 TYPE  EXIT DEL  MENU SAVE"
        } else if s.edit == EditMode::Lat {
            b"0-9 #=. *=N/S EXIT< MENU SAVE"
        } else if s.edit == EditMode::Lon {
            b"0-9 #=. *=E/W EXIT< MENU SAVE"
        } else {
            b"PTT TX  MENU EDIT/SV  1/3 1DG"
        };
        text(api, 4, 118, hint, if s.tx_refused { RED } else { GRAY }, BLACK, F5);
    }
    AppResult::Continue
}
