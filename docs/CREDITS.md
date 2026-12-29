# Credits, Upstream Lineage & License

**HXZ Firmware** is open-source software licensed under the **GNU General Public License v3.0 (GPL-3.0)** — see [LICENSE](../LICENSE).

This project stands on the shoulders of an awesome amateur-radio open-source firmware lineage. Full credit and gratitude belong to every upstream author and contributor:

## Direct Upstream Lineage

1. **[bf-5rh-firmware-open](https://github.com/sophiel-meow/bf-5rh-firmware-open)** by **sophiel-meow**
   - From-scratch Rust firmware core, AT32F421 PAC/HAL, ST7735 display driver, BK4829/FD6818 RF driver, CPS protocol, and the dynamic 8 KB SPI-flash overlay application loader (`OVL1`).
   - Scaffolded from **[bf-k61-firmware-aura](https://github.com/sophiel-meow/bf-k61-firmware-aura)** (also by **sophiel-meow**).

2. **[UV-5RM-Radio-Mod](https://github.com/jakegarrett13-afk/UV-5RM-Radio-Mod)** by **jakegarrett13-afk**
   - `TEXT` peer-to-peer FSK messenger + Quick Messages + Device ID, Band grouping (`Band` key), `BAND SWEEP`, `FOX HUNT`, `RPT FINDER`, `SEARCH/QT SCAN`, WebSerial `UV-5RM_Channels.html` programmer, PC simulator, and `CURRENT CHANNEL` / `ALL CHANNELS` settings split.

3. **[UV-5RM-Kestrel](https://github.com/polystirenman/UV-5RM-Kestrel)** by **polystirenman**
   - BK4829 native AM airband demodulator, filter tuning, and AGC presets.

4. **[uv-k5-firmware-custom](https://github.com/kamilsss655/uv-k5-firmware-custom)** & UV-K5 open-source community
   - BK4819 register documentation, FSK/FFSK modem research, AM demodulation register mapping (`REG_47[11:8] = 0x7`), and 5-bit `REG_7D` mic sensitivity research.

5. **edward-b-1**
   - Earpiece audio drilling fix (`UV-5RM-Radio-Mod#6`) and `KEYS` menu fix (`UV-5RM-Radio-Mod#8`).

6. **[Baofeng-UV-5RM-5RH-RE](https://github.com/amoxu/Baofeng-UV-5RM-5RH-RE)** by **amoxu**
   - Bootloader protocol reverse-engineering and `.BF` firmware wrapping/encryption format.

## HXZ Firmware Additions (Donovan Goodwin / KM7HXZ)

- Runtime **BK4819 (`0x4819`, `5RHBK V0.14`) + BK4829 (`0x4829`, `5RHNRFB-YP07`) auto-detection** (PA gain words, `REG_37` init words, BK4819 AM demod path, 5-bit `REG_7D` mic sensitivity).
- Expanded **16-slot overlay app architecture** (up from 9 slots, preserving `0x194000` Quick Messages and `0xF000` factory calibration).
- **Tactical Amber & Black** UI overhaul, custom HXZ RGB565 boot logo, and comprehensive flicker elimination across standby, battery/S-meter, scanner, and all overlay apps.
- Five new custom overlay apps:
  - **`PACKET`** — 23-parameter flat-audio BK4819/BK4829 modem lab (for 9600-baud packet, Data2G FM, VARA FM, Direwolf).
  - **`APRS`** — Standalone 1200-baud Bell 202 AFSK AX.25 UI beacon with direct keypad callsign & 4-decimal Lat/Lon editor.
  - **`APRS DIGI`** — Standalone New n-N (`WIDE1-1` / `WIDE1+2`) smart APRS digipeater + 115,200-baud bidirectional KISS TNC with live KISS timing/radio control (`0x01`/`0x03`/`0x04`/`0x06`) and instant CRC-16 frame decode.
  - **`CW`** — True A1A bare-carrier soft-ramped CW + FM MCW + iambic paddle + macros & beacon.
  - **`SSB LAB`** — Zero-IF USB/LSB/AM/FM receiver + manual RF gain lab + experimental dummy-load-only PA-bias envelope TX.
- **PC Suite**: PyQt6 **HXZ APRS Gateway & Tactical Map GUI** (`hxz_gateway_gui.py`), headless CLI RX/TX APRS-IS Gateway & multi-client TCP KISS Server (`kiss_igate.py`), unified installer (`install_hxz.py`), and read-only hardware/calibration inspector (`dump_hw_info.py`).

## License

All firmware, overlay apps, and host tools in this repository are distributed under the **GNU General Public License v3.0 (GPL-3.0)**, provided **as is**, with no warranty.
