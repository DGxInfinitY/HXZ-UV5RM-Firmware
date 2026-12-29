# Hardware Architecture, Flash Map & Building from Source

## 1. MCU & RF Hardware Platform

- **MCU**: Artery **AT32F421C8T7** (ARM Cortex-M4 @ **120 MHz**, 64 KB internal flash — 60 KB application region after 4 KB bootloader — 16 KB SRAM)
- **Display**: 160×128 RGB565 ST7735 TFT LCD
- **External Storage**: 2 MB SPI NOR Flash (`0x000000–0x1FFFFF`, 4 KB erase sectors)
- **FM Broadcast Tuner**: RDA5807
- **RF Transceiver**: Auto-detected at boot via `REG_00` (`chip_id()`):

| Feature | BK4819 (`0x4819`, `5RHBK V0.14`) | BK4829 (`0x4829`, `5RHNRFB-YP07`) |
|---|---|---|
| `REG_37` Wake / RX | `0x1D0F` / `0x1F0F` | `0x9D1F` / `0x9F1F` |
| `REG_36` PA Driver Word | High/Mid `0xFF`, Low `0xD7`, Off `0x7F` | VHF `0x88`, UHF `0xA2`, Off `0x22` |
| AM Demodulation | `REG_47 |= 0x0600`, `REG_48 = 0xB3AF` | `REG_31[0]`, `REG_42 = 0x6F5C`, `REG_2A = 0x7434` |
| `REG_7D` Mic Sensitivity | 5-bit (`0xE940 \| gain`, `0..31`, 0.5 dB/step) | 7-bit (`0xE900 \| gain`, `0..127`) |

---

## 2. External 2 MB SPI NOR Flash Map

> [!CAUTION]
> **NEVER erase or overwrite `0x00F000–0x00F2FF`** — that sector contains your radio's unique factory PA, squelch, crystal, and audio calibration.

| Address Range | Size | Purpose |
|---|---:|---|
| `0x000000 – 0x007FFF` | 32 KB | User Memory Channels (`0..999`) & Bands (`1000..1015`) |
| `0x00E000 – 0x00EFFF` | 4 KB | Radio Settings (`Settings` struct) |
| `0x00F000 – 0x00FFFF` | 4 KB | **Factory Calibration** (PA tables, squelch tables, `0xF210` audio/xtal cal — **READ-ONLY!**) |
| `0x0C0000 – 0x0C9FFF` | 40 KB | 160×128 RGB565 Boot Logo (`hxz_logo.rgb565`, 40,960 B) |
| `0x14C000 – 0x193FFF` | 288 KB | **Overlay App Slots `0..=8`** (9 × 32 KB) |
| `0x194000 – 0x197FFF` | 16 KB | `OVERLAY_DATA_ADDR` — `TEXT` Quick Messages (10 × 64 B) / Sat table |
| `0x198000 – 0x1CFFFF` | 224 KB | **Overlay App Slots `9..=15`** (7 × 32 KB — HXZ 16-slot expansion) |
| `0x1D0000 – 0x1EFFFF` | 128 KB | Free SPI NOR flash (reserved for future features) |
| `0x1F0000 – 0x1F3FFF` | 16 KB | `TEXT` saved message log |
| `0x1F4000 – 0x1F4FFF` | 4 KB | `TEXT` Device ID (`-NAME`) |
| `0x1F5000 – 0x1F5FFF` | 4 KB | `PACKET` saved config (`PKT1`) |
| `0x1F6000 – 0x1F6FFF` | 4 KB | `CW` saved config (`CW01`) |
| `0x1F7000 – 0x1F7FFF` | 4 KB | `APRS` saved config (`APR1` — callsign/SSID/lat/lon, shared with `APRS DIGI`) |
| `0x1F8000 – 0x1F8FFF` | 4 KB | `SSB LAB` saved config (`SSB1`) |
| `0x1F9000 – 0x1F9FFF` | 4 KB | `APRS DIGI` saved config (`DIG1`) |

---

## 3. Overlay Binary Format (`OVL1`) & ABI Compatibility

- All `.app` overlays execute from the fixed 8 KB SRAM arena at **`0x200001D0`** (`ARENA_SIZE = 8192` bytes, `image + bss <= 8192`).
- Every `.app` carries a 108-byte `OVL1` header containing the CRC-32 **`BUILD_HASH`** of `firmware/abi/src/lib.rs` (currently **`0xdec616e9`**), up to 4 segments (for multi-segment apps like `SETTINGS` and `SEARCH/QT SCAN`), entry offset, and per-segment CRC-32.
- **Important for developers**: If you modify the main firmware's static `.data`/`.bss` size, verify that `.uninit` (`ARENA`) remains at `0x200001D0` (or update `app.x` + `tools/pack_apps.py` `ORIGIN` and rebuild all apps).

---

## 4. Building from Source

### Toolchain Setup
Install Rust (`rustup`) and the ARM Cortex-M4 target:
```bash
rustup target add thumbv7em-none-eabi
```

### Build Main Firmware (`HXZ_Firmware.BF`)
```bash
cd firmware
cargo build --release --target-dir /tmp/uv5rm-fw
python3 ../tools/elf2bin.py /tmp/uv5rm-fw/thumbv7em-none-eabi/release/bf5rh-fw /tmp/hxz_fw.bin
python3 ../tools/wrap_bf.py /tmp/hxz_fw.bin ../release/HXZ_Firmware.BF
```
Verify binary size (`<= 61,440` bytes) and `.uninit` address (`0x200001D0`).

### Build an Overlay App (Example: `digi`)
```bash
cd firmware/apps/digi
RUSTFLAGS="-C link-arg=-Tapp.x -C link-arg=--nmagic" \
  cargo build --release --target-dir /tmp/uv5rm-digi
```
Use `tools/pack_apps.py` to package compiled ELFs into `OVL1` `.app` files (and verify `total <= 8192` bytes).

### Regenerate the HXZ Boot Logo
```bash
python3 tools/make_hxz_logo.py release/hxz_logo.rgb565 docs/assets/hxz_logo_preview.png
```
