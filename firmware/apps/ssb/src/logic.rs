//! SSB LAB: Zero-IF SSB/AM/FM receiver, full BK4819/BK4829 RF front-end gain
//! lab (10 Hz fine tune, LNA/LNAs/PGA/AGC/IF BW, live RSSI/Noise/Glitch/AF),
//! plus an experimental dummy-load-only PA-bias envelope TX mode (REG_36[15:8]).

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
    const LE: u32 = 1 << 13;
    const SCK: u32 = 1 << 2;
    const SDA: u32 = 1 << 3;
    const PTT: u32 = 1 << 10;
    const SDA_FIELD: u32 = 3 << 6;

    const ADC: usize = 0x4001_2400;
    const ADC_STS: usize = 0x00;
    const ADC_CTRL2: usize = 0x08;
    const ADC_SPT2: usize = 0x10;
    const ADC_OSQ3: usize = 0x34;
    const ADC_ODT: usize = 0x4C;

    fn set(port: usize, bit: u32, high: bool) {
        let reg = port + if high { SCR } else { CLR };
        unsafe { write_volatile(reg as *mut u32, bit) };
    }

    pub fn ptt_pressed() -> bool {
        unsafe { read_volatile((A + IDT) as *const u32) & PTT == 0 }
    }

    pub fn read_mic_adc12() -> u16 {
        unsafe {
            // 55.5-cycle sample time (0b101) for high-impedance electret mic on PA0
            let spt = read_volatile((ADC + ADC_SPT2) as *const u32);
            write_volatile((ADC + ADC_SPT2) as *mut u32, (spt & !0x7) | 0b101);
            let osq = read_volatile((ADC + ADC_OSQ3) as *const u32);
            write_volatile((ADC + ADC_OSQ3) as *mut u32, osq & !0x1F);
            let c2 = read_volatile((ADC + ADC_CTRL2) as *const u32);
            write_volatile((ADC + ADC_CTRL2) as *mut u32, c2 | (1 << 22));
            while read_volatile((ADC + ADC_STS) as *const u32) & 0x02 == 0 {}
            (read_volatile((ADC + ADC_ODT) as *const u32) & 0x0FFF) as u16
        }
    }

    fn pause() {
        for _ in 0..16 {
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
        let n = us.saturating_mul(36);
        for _ in 0..n {
            unsafe { core::arch::asm!("nop") };
        }
    }
}

#[cfg(not(target_os = "none"))]
mod bus {
    pub fn ptt_pressed() -> bool { false }
    pub fn read_mic_adc12() -> u16 { 2048 }
    pub fn write(_a: u8, _v: u16) {}
    pub fn read(_a: u8) -> u16 { 0 }
    pub fn delay_us(_us: u32) {}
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

// BK4819 / BK4829 registers
const R_RXAGC1: u8 = 0x13;
const R_FILTER: u8 = 0x2B;
const R_PA: u8 = 0x36;
const R_DEV: u8 = 0x40;
const R_BW: u8 = 0x43;
const R_VOL: u8 = 0x48;
const R_GLITCH: u8 = 0x63;
const R_NOISE: u8 = 0x65;
const R_AF_AMP: u8 = 0x6F;
const R_AGC_MODE: u8 = 0x7E;

const AGC_INDEX_BY_RANK: [u16; 8] = [3, 2, 1, 0, 7, 6, 5, 4];

const STEPS_HZ: [u32; 7] = [10, 100, 500, 1_000, 5_000, 12_500, 25_000];
const STEP_NAMES: [&[u8]; 7] = [b"10 HZ", b"100 HZ", b"500 HZ", b"1 KHZ", b"5 KHZ", b"12.5K", b"25 KHZ"];

// RF filter presets (REG_43)
const BW_WORDS: [u16; 7] = [
    0x0008, // 1.7K (12.5k mode, step 0)
    0x1208, // 2.0K
    0x2408, // 2.5K (ideal SSB)
    0x3608, // 3.0K
    0x5A08, // 4.0K
    0x3028, // 6.0K (wide x2)
    0x7E28, // 9.0K (max x2)
];
const BW_NAMES: [&[u8]; 7] = [b"1.7K", b"2.0K", b"2.5K", b"3.0K", b"4.0K", b"6.0K", b"9.0K"];
const MODE_NAMES: [&[u8]; 4] = [b"USB", b"LSB", b"AM", b"FM"];
const EXPTX_NAMES: [&[u8]; 4] = [b"OFF", b"AM 1KHZ", b"AM MIC", b"DSB EXP"];

// 16-sample quarter-offset sine table (-127..+127) for clean 1 kHz AM test tone
const SINE16: [i16; 16] = [0, 49, 90, 117, 127, 117, 90, 49, 0, -49, -90, -117, -127, -117, -90, -49];

/// Monotonic 15-step BK4819 REG_36[5:0] gain ladder: (padrv_gain[5:3], pa_gain_vreg[2:0])
/// steps strictly +1 on one stage at a time so there are ZERO wrap-around notches!
const PA_LADDER: [u16; 15] = [
    0x00, 0x01, 0x09, 0x0A, 0x12, 0x13, 0x1B, 0x1C,
    0x24, 0x25, 0x2D, 0x2E, 0x36, 0x37, 0x3F,
];

const CFG_FLASH_ADDR: u32 = 0x1F_8000;
const CFG_MAGIC: [u8; 4] = *b"SSB1";
const SETTINGS_BYTES: usize = 168;
const METER_100US: u32 = 2_500;
const SAVE_MSG_100US: u32 = 15_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Tune,
    Step,
    Mode,
    RfBw,
    Agc,
    Lnas,
    Lna,
    Pga,
    RxGain,
    RxDac,
    ExpTx,
    Carrier,
    ModDepth,
}

const ROWS: [Row; 13] = [
    Row::Tune,
    Row::Step,
    Row::Mode,
    Row::RfBw,
    Row::Agc,
    Row::Lnas,
    Row::Lna,
    Row::Pga,
    Row::RxGain,
    Row::RxDac,
    Row::ExpTx,
    Row::Carrier,
    Row::ModDepth,
];

#[derive(Clone, Copy)]
struct Config {
    mode: u8,      // 0=USB, 1=LSB, 2=AM, 3=FM
    step_idx: u8,  // 0..=6
    bw_idx: u8,    // 0..=6 (default 2 = 2.5K)
    agc: u8,       // 0=AUTO, 1..=8=FIX 0..7
    lnas: u8,      // 0..=3 (REG_13[9:8])
    lna: u8,       // 0..=7 (REG_13[7:5])
    pga: u8,       // 0..=7 (REG_13[2:0])
    rx_gain: u8,   // 0..=63
    rx_dac: u8,    // 0..=15
    carrier: u8,   // 20..=180 (base PA bias for EXP TX)
    depth: u8,     // 10..=100%
}

impl Config {
    const DEFAULT: Self = Config {
        mode: 0, // USB
        step_idx: 1, // 100 Hz
        bw_idx: 2, // 2.5K
        agc: 0, // AUTO
        lnas: 3,
        lna: 6,
        pga: 7,
        rx_gain: 42,
        rx_dac: 14,
        carrier: 90,
        depth: 70,
    };

    fn to_bytes(&self) -> [u8; 20] {
        let mut b = [0u8; 20];
        b[0..4].copy_from_slice(&CFG_MAGIC);
        b[4] = self.mode;
        b[5] = self.step_idx;
        b[6] = self.bw_idx;
        b[7] = self.agc;
        b[8] = self.lnas;
        b[9] = self.lna;
        b[10] = self.pga;
        b[11] = self.rx_gain;
        b[12] = self.rx_dac;
        b[13] = self.carrier;
        b[14] = self.depth;
        let mut chk: u8 = 0x77;
        for i in 0..19 { chk = chk.wrapping_add(b[i]); }
        b[19] = chk;
        b
    }

    fn from_bytes(b: &[u8; 20]) -> Option<Self> {
        if b[0..4] != CFG_MAGIC { return None; }
        let mut chk: u8 = 0x77;
        for i in 0..19 { chk = chk.wrapping_add(b[i]); }
        if b[19] != chk { return None; }
        Some(Config {
            mode: b[4].min(3),
            step_idx: b[5].min(6),
            bw_idx: b[6].min(6),
            agc: b[7].min(8),
            lnas: b[8].min(3),
            lna: b[9].min(7),
            pga: b[10].min(7),
            rx_gain: b[11].min(63),
            rx_dac: b[12].min(15),
            carrier: b[13].clamp(20, 180),
            depth: b[14].clamp(10, 100),
        })
    }
}

struct State {
    bk4819: bool,
    can_tx: bool,
    freq_hz: u32,
    cfg: Config,
    exp_tx: u8, // Always starts 0 (OFF) for safety — never persisted
    sel: usize,
    scroll: usize,
    saved_settings: [u8; SETTINGS_BYTES],
    has_saved_settings: bool,
    saved_r13: u16,
    saved_r2b: u16,
    saved_r43: u16,
    saved_r48: u16,
    saved_r7e: u16,
    rssi: u16,
    noise: u16,
    glitch: u16,
    af_amp: u16,
    mic_raw: u16,
    mic_p2p: u16,
    meter_timer: u32,
    save_banner: u32,
    tx_active: bool,
    full_dirty: bool,
    header_dirty: bool,
    list_dirty: bool,
    footer_dirty: bool,
}

static mut STATE: State = State {
    bk4819: false,
    can_tx: false,
    freq_hz: 144_200_000,
    cfg: Config::DEFAULT,
    exp_tx: 0,
    sel: 0,
    scroll: 0,
    saved_settings: [0; SETTINGS_BYTES],
    has_saved_settings: false,
    saved_r13: 0,
    saved_r2b: 0,
    saved_r43: 0,
    saved_r48: 0,
    saved_r7e: 0,
    rssi: 0,
    noise: 0,
    glitch: 0,
    af_amp: 0,
    mic_raw: 0,
    mic_p2p: 0,
    meter_timer: 0,
    save_banner: 0,
    tx_active: false,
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

fn apply_rx_mode(api: &Api) {
    let s = st();
    let api_mod = match s.cfg.mode {
        0 | 1 => 2, // USB / LSB zero-IF
        2 => 1,     // AM
        _ => 0,     // FM
    };
    (api.set_modulation)(api_mod);
    (api.set_rx_freq)(s.freq_hz);
    (api.set_tx_freq)(s.freq_hz);
    (api.set_bandwidth)(s.cfg.mode == 3);
    (api.set_subaudio_rx)(0);
    (api.set_subaudio_tx)(0);
    (api.set_sql_level)(0);
    (api.enter_rx)();
    (api.set_holds_rx)(false);
    (api.set_af_out)(true);
    apply_rf_regs();
}

fn apply_rf_regs() {
    let s = st();
    let c = s.cfg;

    // RF IF Bandwidth (REG_43)
    bus::write(R_BW, BW_WORDS[c.bw_idx as usize % BW_WORDS.len()]);

    // Audio filter: disable de-emph + 300 Hz HPF for crisp SSB/AM
    if c.mode != 3 {
        bus::write(R_FILTER, 0x0500);
    } else {
        bus::write(R_FILTER, 0x0300);
    }

    // AGC mode (REG_7E)
    let cur7e = bus::read(R_AGC_MODE) & 0x0FFF;
    let agc_bits: u16 = if c.agc == 0 {
        0b011 << 12
    } else {
        0x8000 | (AGC_INDEX_BY_RANK[(c.agc - 1).min(7) as usize] << 12)
    };
    bus::write(R_AGC_MODE, agc_bits | cur7e);

    // Manual front-end gain stages in REG_13
    let cur13 = bus::read(R_RXAGC1) & !0x03E7;
    let new13 = cur13
        | (((c.lnas as u16) & 3) << 8)
        | (((c.lna as u16) & 7) << 5)
        | ((c.pga as u16) & 7);
    bus::write(R_RXAGC1, new13);

    // RX AF Gain + DAC (REG_48)
    let vol = 0x8000 | (((c.rx_gain as u16) & 0x3F) << 4) | ((c.rx_dac as u16) & 0x0F);
    bus::write(R_VOL, vol);
}

fn enter(api: &Api) -> AppResult {
    let s = st();
    s.bk4819 = (api.settings_get)(7) == 0x4819;
    s.freq_hz = (api.get_master_freq)();

    s.has_saved_settings = (api.settings_read)(s.saved_settings.as_mut_ptr(), SETTINGS_BYTES as u16);
    if s.has_saved_settings {
        let mut clean = s.saved_settings;
        clean[1] = 0;  // STE off
        clean[5] = 0;  // dual standby off
        clean[6] = 0;  // vox off
        clean[9] = 0;  // beeps off
        clean[10] = 0; // roger off
        clean[15] = 0; // power save off
        (api.settings_preview)(clean.as_ptr(), SETTINGS_BYTES as u16);
    }

    let mut buf = [0u8; 20];
    s.cfg = if (api.nor_read)(CFG_FLASH_ADDR, buf.as_mut_ptr(), 20) {
        Config::from_bytes(&buf).unwrap_or(Config::DEFAULT)
    } else {
        Config::DEFAULT
    };

    let shown = (api.settings_get)(8);
    let mut r = [0u8; 32];
    s.can_tx = !(shown > 0
        && (api.chan_read)((shown - 1) as u16, r.as_mut_ptr(), 32)
        && r[4..8] == [0xFF; 4]);
    (api.set_tx_enabled)(false);
    (api.set_backlight_hold)(true);

    s.saved_r13 = bus::read(R_RXAGC1);
    s.saved_r2b = bus::read(R_FILTER);
    s.saved_r43 = bus::read(R_BW);
    s.saved_r48 = bus::read(R_VOL);
    s.saved_r7e = bus::read(R_AGC_MODE);

    s.exp_tx = 0; // Always OFF at launch
    s.sel = 0;
    s.scroll = 0;
    s.meter_timer = 0;
    s.save_banner = 0;
    s.tx_active = false;
    s.full_dirty = true;
    s.header_dirty = true;
    s.list_dirty = true;
    s.footer_dirty = true;

    apply_rx_mode(api);
    AppResult::Continue
}

fn leave(api: &Api) {
    let s = st();
    (api.set_tx_enabled)(false);
    (api.set_af_out)(false);
    bus::write(R_RXAGC1, s.saved_r13);
    bus::write(R_FILTER, s.saved_r2b);
    bus::write(R_BW, s.saved_r43);
    bus::write(R_VOL, s.saved_r48);
    bus::write(R_AGC_MODE, s.saved_r7e);
    if s.has_saved_settings {
        (api.settings_preview)(s.saved_settings.as_ptr(), SETTINGS_BYTES as u16);
    }
}

/// Experimental dummy-load-only PA-bias envelope modulation loop.
/// Runs while PTT is held when `exp_tx != 0`, then returns cleanly to RX.
fn run_experimental_tx(api: &Api) {
    let s = st();
    if !s.can_tx || s.exp_tx == 0 {
        return;
    }
    (api.set_modulation)(0);
    (api.set_tx_freq)(s.freq_hz);
    (api.set_power)(2); // Low base calibration
    (api.set_tx_enabled)(true);
    (api.set_ptt)(true);
    if (api.tx_state)() & 1 == 0 {
        (api.set_tx_enabled)(false);
        return;
    }
    s.tx_active = true;
    // Constant linear PA bias in REG_36[15:8]; modulate monotonic 15-step internal
    // BK4819 RF drive ladder PA_LADDER[0..14] with 1st-order Sigma-Delta dithering!
    let apc_hi = ((s.cfg.carrier as u16).clamp(30, 180)) << 8;
    // Zero FM deviation (pure AM/DSB envelope) while keeping MICIN active
    bus::write(R_DEV, 0x0000);

    // Fixed-point 8.8 target across PA_LADDER index 0..=14 (center = 7.0 = 1792)
    let center_fp: i32 = 7 * 256;
    let swing_fp: i32 = (7 * 256 * s.cfg.depth as i32) / 100;
    let mut dc_avg: i32 = (bus::read_mic_adc12() as i32) << 8;
    let mut peak_ac: i32 = 64;
    let mut sd_err: i32 = 0;
    let mut phase: usize = 0;
    let mut tx_min: u16 = 4095;
    let mut tx_max: u16 = 0;
    let mut samples: u32 = 0;

    // Tight ~22 kHz Sigma-Delta envelope loop while PTT is held
    while bus::ptt_pressed() {
        let target_fp: i32 = match s.exp_tx {
            1 => {
                // AM 1 kHz synthesized sine envelope (16 samples/ms = 1 kHz)
                let v = SINE16[phase & 15] as i32;
                phase = phase.wrapping_add(1);
                center_fp + (v * swing_fp) / 127
            }
            2 => {
                // AM MIC: AC-coupled PA0 ADC -> monotonic ladder + Sigma-Delta dither
                let raw = bus::read_mic_adc12();
                if samples > 200 {
                    if raw < tx_min { tx_min = raw; }
                    if raw > tx_max { tx_max = raw; }
                }
                let raw_i = raw as i32;
                dc_avg += ((raw_i << 8) - dc_avg) >> 8;
                let ac = raw_i - (dc_avg >> 8);
                let mag = ac.abs();
                if mag > peak_ac { peak_ac = mag.min(512); }
                else if (phase & 0x1FF) == 0 && peak_ac > 40 { peak_ac -= 1; }
                phase = phase.wrapping_add(1);
                center_fp + (ac.clamp(-peak_ac, peak_ac) * swing_fp) / peak_ac
            }
            _ => {
                // DSB EXP: low resting carrier + auto-gained rectified mic envelope
                let raw = bus::read_mic_adc12();
                if samples > 200 {
                    if raw < tx_min { tx_min = raw; }
                    if raw > tx_max { tx_max = raw; }
                }
                let raw_i = raw as i32;
                dc_avg += ((raw_i << 8) - dc_avg) >> 8;
                let env = (raw_i - (dc_avg >> 8)).abs();
                if env > peak_ac { peak_ac = env.min(512); }
                else if (phase & 0x1FF) == 0 && peak_ac > 40 { peak_ac -= 1; }
                phase = phase.wrapping_add(1);
                256 + (env.min(peak_ac) * (13 * 256)) / peak_ac
            }
        };
        samples = samples.wrapping_add(1);
        // 1st-order Sigma-Delta noise shaping pushes quantization noise above voice band
        let acc = target_fp.clamp(0, 14 * 256) + sd_err;
        let idx = ((acc + 128) >> 8).clamp(0, 14);
        sd_err = acc - (idx << 8);
        bus::write(R_PA, apc_hi | 0x0080 | PA_LADDER[idx as usize]);
        if s.exp_tx == 1 {
            // ~62.5 us/sample -> 16 samples = 1.0 ms (1 kHz)
            bus::delay_us(34);
        }
    }

    if tx_max >= tx_min {
        s.mic_raw = tx_max;
        s.mic_p2p = tx_max.saturating_sub(tx_min);
    }
    (api.set_ptt)(false);
    (api.set_tx_enabled)(false);
    s.tx_active = false;
    apply_rx_mode(api);
    s.header_dirty = true;
}

fn tick(api: &Api, dt_100us: u32) -> AppResult {
    let s = st();

    if s.exp_tx != 0 && bus::ptt_pressed() {
        run_experimental_tx(api);
    }

    if s.save_banner > 0 {
        s.save_banner = s.save_banner.saturating_sub(dt_100us);
        if s.save_banner == 0 {
            s.header_dirty = true;
        }
    }

    s.meter_timer += dt_100us;
    if s.meter_timer >= METER_100US {
        s.meter_timer = 0;
        let r = (api.read_rssi)();
        let n = bus::read(R_NOISE) & 0x007F;
        let g = bus::read(R_GLITCH) & 0x00FF;
        let af = bus::read(R_AF_AMP) & 0x007F;
        if r.abs_diff(s.rssi) >= 2 || n.abs_diff(s.noise) >= 2 || g.abs_diff(s.glitch) >= 2 || af.abs_diff(s.af_amp) >= 3 {
            s.rssi = r;
            s.noise = n;
            s.glitch = g;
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

fn step_u8(x: &mut u8, by: u8, lo: u8, hi: u8, up: bool) {
    *x = if up { x.saturating_add(by).min(hi) } else { x.saturating_sub(by).max(lo) };
}

fn tune_freq(api: &Api, up: bool) {
    let s = st();
    let step = STEPS_HZ[s.cfg.step_idx as usize % STEPS_HZ.len()];
    let next = if up {
        s.freq_hz.saturating_add(step).min(1_120_000_000)
    } else {
        s.freq_hz.saturating_sub(step).max(16_000_000)
    };
    if next != s.freq_hz {
        s.freq_hz = next;
        (api.retune_rx)(s.freq_hz, s.cfg.mode == 3);
        apply_rf_regs();
    }
}

fn step_row(api: &Api, row: Row, up: bool) {
    let s = st();
    match row {
        Row::Tune => tune_freq(api, up),
        Row::Step => {
            let n = STEPS_HZ.len() as u8;
            s.cfg.step_idx = if up { (s.cfg.step_idx + 1) % n } else { (s.cfg.step_idx + n - 1) % n };
        }
        Row::Mode => {
            s.cfg.mode = if up { (s.cfg.mode + 1) % 4 } else { (s.cfg.mode + 3) % 4 };
            apply_rx_mode(api);
        }
        Row::RfBw => {
            let n = BW_WORDS.len() as u8;
            s.cfg.bw_idx = if up { (s.cfg.bw_idx + 1) % n } else { (s.cfg.bw_idx + n - 1) % n };
            apply_rf_regs();
        }
        Row::Agc => {
            step_u8(&mut s.cfg.agc, 1, 0, 8, up);
            apply_rf_regs();
        }
        Row::Lnas => { step_u8(&mut s.cfg.lnas, 1, 0, 3, up); apply_rf_regs(); }
        Row::Lna => { step_u8(&mut s.cfg.lna, 1, 0, 7, up); apply_rf_regs(); }
        Row::Pga => { step_u8(&mut s.cfg.pga, 1, 0, 7, up); apply_rf_regs(); }
        Row::RxGain => { step_u8(&mut s.cfg.rx_gain, 2, 0, 63, up); apply_rf_regs(); }
        Row::RxDac => { step_u8(&mut s.cfg.rx_dac, 1, 0, 15, up); apply_rf_regs(); }
        Row::ExpTx => {
            s.exp_tx = if up { (s.exp_tx + 1) % 4 } else { (s.exp_tx + 3) % 4 };
            s.footer_dirty = true;
        }
        Row::Carrier => step_u8(&mut s.cfg.carrier, 5, 20, 180, up),
        Row::ModDepth => step_u8(&mut s.cfg.depth, 5, 10, 100, up),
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
        KEY_AB if kind == KIND_SINGLE => {
            s.cfg.mode = (s.cfg.mode + 1) % 4;
            apply_rx_mode(api);
        }
        KEY_0 if kind == KIND_SINGLE => {
            s.freq_hz = (api.get_master_freq)();
            apply_rx_mode(api);
        }
        KEY_MENU if kind == KIND_SINGLE => save_cfg(api),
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
    b: [u8; 24],
    n: usize,
}

impl Buf {
    fn new() -> Self { Buf { b: [0; 24], n: 0 } }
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
        Row::Tune => b"TUNE FREQ",
        Row::Step => b"TUNE STEP",
        Row::Mode => b"DEMOD MODE",
        Row::RfBw => b"RF IF BW",
        Row::Agc => b"AGC MODE",
        Row::Lnas => b"LNA SHORT",
        Row::Lna => b"LNA GAIN",
        Row::Pga => b"PGA GAIN",
        Row::RxGain => b"RX AF GAIN",
        Row::RxDac => b"RX DAC GAIN",
        Row::ExpTx => b"EXP TX (DL)",
        Row::Carrier => b"TX CARRIER",
        Row::ModDepth => b"TX MOD DEPTH",
    }
}

fn format_val(row: Row, s: &State, b: &mut Buf) {
    let c = &s.cfg;
    match row {
        Row::Tune => b.s(b"*/# STEP"),
        Row::Step => b.s(STEP_NAMES[c.step_idx as usize % STEP_NAMES.len()]),
        Row::Mode => b.s(MODE_NAMES[c.mode as usize & 3]),
        Row::RfBw => b.s(BW_NAMES[c.bw_idx as usize % BW_NAMES.len()]),
        Row::Agc => {
            if c.agc == 0 { b.s(b"AUTO"); } else { b.s(b"FIX "); b.u((c.agc - 1) as u32); }
        }
        Row::Lnas => { b.u(c.lnas as u32); b.s(b"/3"); }
        Row::Lna => { b.u(c.lna as u32); b.s(b"/7"); }
        Row::Pga => { b.u(c.pga as u32); b.s(b"/7"); }
        Row::RxGain => b.u(c.rx_gain as u32),
        Row::RxDac => b.u(c.rx_dac as u32),
        Row::ExpTx => b.s(EXPTX_NAMES[s.exp_tx as usize & 3]),
        Row::Carrier => b.u(c.carrier as u32),
        Row::ModDepth => { b.u(c.depth as u32); b.s(b"%"); }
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
        text(
            api,
            4,
            1,
            if s.bk4819 { b"HXZ SSB 4819" } else { b"HXZ SSB 4829" },
            AMBER,
            TITLE_BG,
            F6,
        );
    }

    if s.header_dirty {
        s.header_dirty = false;
        let (badge, bfg): (&[u8], u16) = if s.save_banner > 0 {
            (b"SAVED", AMBER)
        } else if s.tx_active {
            (b"  ETX", RED)
        } else {
            (MODE_NAMES[s.cfg.mode as usize & 3], GREEN)
        };
        let mut bb = Buf::new();
        while bb.n + badge.len() < 5 { bb.s(b" "); }
        bb.s(badge);
        text(api, 124, 1, &bb.b[..5], bfg, TITLE_BG, F6);

        // Live frequency with 10 Hz resolution
        let mut f = [0u8; 14];
        let n = (api.fmt_freq)(s.freq_hz, f.as_mut_ptr()) as usize;
        let mut fb = Buf::new();
        fb.s(&f[..n.min(12)]);
        while fb.n < 11 { fb.s(b" "); }
        text(api, 4, 15, &fb.b[..11], WHITE, BLACK, F6);

        // Live dBm
        let dbm = s.rssi as i32 - 170;
        let mut rb = Buf::new();
        if dbm < 0 { rb.s(b"-"); rb.u(dbm.unsigned_abs()); } else { rb.u(dbm as u32); }
        rb.s(b"dB");
        while rb.n < 7 { rb.s(b" "); }
        text(api, 108, 16, &rb.b[..7], AMBER, BLACK, F5);

        // Live Noise / Glitch / AF (or last-TX MIC PA0 max & p2p when EXP TX is armed)
        let mut tb = Buf::new();
        if s.exp_tx != 0 {
            tb.s(b"TXM:"); tb.u(s.mic_raw as u32);
            tb.s(b" P2P:"); tb.u(s.mic_p2p as u32);
        } else {
            tb.s(b"N:"); tb.u(s.noise as u32);
            tb.s(b" G:"); tb.u(s.glitch as u32);
            tb.s(b" AF:"); tb.u(s.af_amp as u32);
        }
        while tb.n < 24 { tb.s(b" "); }
        text(api, 4, 28, &tb.b[..24], GRAY, BLACK, F5);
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
            let vfg = if row == Row::ExpTx && s.exp_tx != 0 { RED } else { GREEN };
            text(api, VALUE_X - 2, y + 2, &vb.b[..12], vfg, bg, F5);
            (api.fill_rect)(VALUE_X + 58, y + 2, 6, 8, bg);
        }
    }

    if s.footer_dirty {
        s.footer_dirty = false;
        (api.fill_rect)(0, 118, SCREEN_W, 10, BLACK);
        let hint: &[u8] = if s.exp_tx != 0 {
            b"WARN: DUMMY LOAD ONLY! PTT TX"
        } else {
            b"*/# ADJ  A/B MODE  MENU SAVE"
        };
        text(api, 4, 118, hint, if s.exp_tx != 0 { RED } else { GRAY }, BLACK, F5);
    }
    AppResult::Continue
}
