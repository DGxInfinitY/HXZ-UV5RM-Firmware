# HXZ Firmware for Baofeng UV-5RM / UV-5RH

<p align="center">
  <img src="docs/assets/hxz_logo_preview.png" alt="HXZ Firmware Tactical Amber Boot Logo" width="320" />
</p>

**HXZ Firmware** is an open-source, Rust-based custom firmware and 14-app tactical radio suite for the **Baofeng UV-5RM** and **UV-5RH** (AT32F421 Cortex-M4 @ 120 MHz), supporting **both BK4819 (`5RHBK V0.14`) and BK4829 (`5RHNRFB-YP07`)** RF transceivers automatically at boot.

Built on the open-source lineage of [bf-5rh-firmware-open](https://github.com/sophiel-meow/bf-5rh-firmware-open) and [UV-5RM-Radio-Mod](https://github.com/jakegarrett13-afk/UV-5RM-Radio-Mod) — see [docs/CREDITS.md](docs/CREDITS.md) for full attribution under **GPL-3.0**.

> [!WARNING]
> **Flashing custom firmware is permanent** unless you have a matching factory `.BF` image for your exact hardware revision, and **CHIRP will no longer work** (use the included `tools/UV-5RM_Channels.html` WebSerial programmer instead). Always check your hardware ID and back up your radio first — see [docs/INSTALL.md](docs/INSTALL.md).

---

## Highlights

- **Dual-Chip Hardware Auto-Detection**: Detects **BK4819 (`0x4819`)** vs **BK4829 (`0x4829`)** at boot — automatically applying the right `REG_37` init words, `REG_36` PA driver gain words, native AM demodulation path, and 5-bit/7-bit `REG_7D` mic sensitivity.
- **16-Slot Dynamic App Architecture**: Expanded from 9 to **16 overlay app slots** (14 installed, 2 free slots at 14–15 for future apps) while preserving `0x194000` Quick Messages and `0xF000` factory calibration.
- **Tactical Amber & Black UI**: Solid black menus, flicker-free live displays (battery voltage hysteresis, opaque S-meter/dBm/scanner redraws), and custom HXZ RGB565 boot logo.
- **Standalone APRS Digipeater + 115,200-baud KISS TNC (`APRS DIGI`)**: Smart New n-N (`WIDE1-1` / `WIDE1+2`) digipeater + bidirectional KISS TNC with crystal-timed 1200-baud Bell 202 AFSK TX, on-chip BK4819 APRS RX (verified live on 144.390 MHz!), and live KISS timing/radio control over USB-serial.
- **PyQt6 Desktop Gateway & Tactical Map (`tools/hxz_gateway_gui.py`)**: Live RX/TX APRS-IS iGate, Raw AX.25 Hex composer, Passed-Traffic Tactical Map (dark OSM tiles + offline range rings + Mic-E/compressed/uncompressed decoder), and a multi-client **TCP KISS Server (`127.0.0.1:8001`)** for **Pat Winlink**, **YAAC**, **Xastir**, and **APRSdroid**.
- **Flat-Audio High-Speed Packet Lab (`PACKET`)**: 23 live BK4819/BK4829 filter/bandwidth/gain/polarity controls for 9600-baud packet, Data2G FM, VARA FM, and Direwolf.
- **True CW (`CW`) & Experimental SSB (`SSB LAB`)**: Soft-ramped bare-carrier A1A CW + FM MCW + iambic paddle + macros, plus Zero-IF USB/LSB/AM/FM receiver with manual LNA/LNAs/PGA/IF gain controls.

---

## Supported Hardware

Before flashing, turn the radio **OFF**, hold **`8`**, and turn it **ON** to read your hardware ID:

| Hardware ID Screen | RF Chip | Status |
|---|---|---|
| `5RHNRFB-YP07` | BK4829 (`0x4829`) | **Supported** (UV-5RM / UV-5RH) |
| `5RHBK` (`VER V0.14`) | BK4819 (`0x4819`) | **Supported & Hardware-Verified** (UV-5RM) |
| Other `...NRF` / `...BK` | Unknown | **Do not flash** without verifying pinout & RF chip |

---

## Installed App Suite (16-Slot Layout)

| Slot | App | Category | Summary |
|---:|---|---|---|
| **0** | `SETTINGS` | Core Radio | Split `CURRENT CHANNEL` / `ALL CHANNELS` / `SYSTEM` / `DEVICE ID` |
| **1** | `CHAN MGR` | Core Radio | Edit, copy, name, and delete channels directly on the radio |
| **2** | `PACKET` | Digital / Packet | 23-control flat-audio BK4819/BK4829 modem lab (9600 / Data2G / VARA / Direwolf) |
| **3** | `APRS` | Digital / APRS | Standalone 1200-baud Bell 202 APRS beacon with direct keypad callsign & Lat/Lon |
| **4** | `APRS DIGI` | Digital / APRS | Standalone New n-N (`WIDE1-1` / `WIDE1+2`) digipeater + 115,200-baud KISS TNC |
| **5** | `CW` | Weak-Signal | True A1A soft-ramped CW + FM MCW + iambic paddle + 4 macros + beacon |
| **6** | `SSB LAB` | Weak-Signal | Zero-IF USB/LSB/AM/FM RX + manual RF gain lab + dummy-load PA-bias TX |
| **7** | `TEXT` | Messaging | Peer-to-peer FSK text messaging + Quick Messages *(hardware `CALL` shortcut)* |
| **8** | `SPECTRUM` | RF Analysis | Live RF spectrum analyzer around current frequency |
| **9** | `BAND SWEEP` | RF Analysis | Wideband activity sweeper across selected band |
| **10** | `SEARCH/QT SCAN` | RF Analysis | Frequency counter + CTCSS/DCS tone detector (press `1` to toggle) |
| **11** | `FOX HUNT` | RF Analysis | Live RSSI meter, trend, audio mute & calibrated distance estimator |
| **12** | `RPT FINDER` | RF Analysis | Automatic repeater input frequency & CTCSS/DCS tone finder |
| **13** | `FM` | Broadcast | Broadcast FM radio tuner (RDA5807) |
| **14–15** | *(Free)* | Expandable | Open slots ready for future apps (e.g., SGP4 Satellite Tracker, CAT Bridge) |

---

## Quick Start

### 1. Install Python dependencies
```bash
python3 -m pip install -r tools/requirements.txt
```
*(Linux users: add yourself to the `dialout` group with `sudo usermod -aG dialout $USER` and log out/in if you get permission errors on `/dev/ttyUSB*`.)*

### 2. Run the unified installer wizard
```bash
python3 tools/install_hxz.py
```
The interactive menu guides you safely through:
1. Read-only hardware & calibration inspection (`tools/dump_hw_info.py`)
2. Factory memory backup (`my-backup/`)
3. Bootloader probe (hold both side keys + power on)
4. Checksum-verified flashing of `release/HXZ_Firmware.BF` (`SHA-256: d9bca2684ee165d1...`)
5. Installing the HXZ boot logo + all 14 apps with full byte-for-byte read-back verification (`tools/setup_hxz.py`)

### 3. Launch the APRS Gateway GUI (Optional)
Open **`APRS DIGI`** on your UV-5RM (`KISS 115200 = ON (K1)`), then run:
```bash
python3 tools/hxz_gateway_gui.py
```
*(Or run headlessly via `python3 tools/kiss_igate.py /dev/ttyUSB2 --help`.)*

---

## Repository Layout

```text
├── release/            # Ready-to-flash HXZ_Firmware.BF, hxz_logo.rgb565, 14 .app files, SHA256SUMS.txt
├── tools/              # Installer wizard, PyQt6 APRS Gateway GUI, CLI iGate, WebSerial programmer, build tools
├── firmware/           # Complete Rust firmware & overlay app source code
├── docs/               # In-depth guides for installation, every app, APRS gateway, hardware & credits
└── LICENSE             # GNU General Public License v3.0
```

---

## Documentation

- **[Installation & Flashing Guide](docs/INSTALL.md)** — Hardware checks, factory backup, Linux/Windows/macOS steps, channel programming, and troubleshooting.
- **[Complete App Reference (All 14 Apps)](docs/APPS.md)** — Every menu item, keybinding, flash address, and RF tip for all 14 apps.
- **[APRS Digipeater, KISS TNC & Desktop Gateway](docs/APRS_GATEWAY.md)** — Standalone digipeater setup, PyQt6 GUI, Passed-Traffic Map, Raw AX.25, TCP KISS Server (`127.0.0.1:8001` for Pat Winlink/YAAC/APRSdroid), and serial KISS wire protocol.
- **[Hardware Architecture, Flash Map & Building from Source](docs/HARDWARE_AND_FLASH_MAP.md)** — BK4819 vs BK4829 register details, full 2 MB SPI NOR flash layout, `OVL1` overlay ABI, and Rust cross-compilation.
- **[Credits, Upstream Lineage & License](docs/CREDITS.md)** — Full attribution and GPL-3.0 licensing.

---

## Legal & Amateur Radio Responsibility

You are solely responsible for complying with your local radio regulations (FCC Part 97 / ISED / CEPT / etc.):
- Transmit only on frequencies where you hold a valid license and identify with your callsign as required.
- Newly flashed radios start with `FLOCK = UNLOCK` — set `SETTINGS -> SYSTEM -> FLOCK -> FCC HAM` (or your region's band plan) if you want transmit restrictions enforced.
- `SSB LAB` experimental PA-bias TX is for **dummy-load bench testing only** until externally filtered and verified on a spectrum analyzer.
- Provided **as is**, with no warranty, under [GPL-3.0](LICENSE).
