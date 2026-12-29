# Installation, Flashing & Channel Programming Guide

This guide covers checking your radio's hardware revision, making a factory backup, flashing **HXZ Firmware**, installing the HXZ boot logo and all 14 apps, and programming channels/bands.

---

## 1. Check Your Hardware Revision First

Radios sold under the same "UV-5RM" / "UV-5RH" label can contain different RF chips inside. Always check the hardware ID before flashing:

1. Turn the radio **OFF**.
2. Hold **`8`** while turning it **ON**.
3. Read the ID screen, then turn the radio **OFF** without pressing anything else.

| Screen Text | RF Chip | Supported? |
|---|---|---|
| `5RHNRFB-YP07` | BK4829 (`0x4829`) | **Yes** |
| `5RHBK` + `VER V0.14` | BK4819 (`0x4819`) | **Yes** (hardware-verified) |
| Any other ID | Unknown | **Stop — do not flash** |

---

## 2. Prerequisites

- **Computer**: Linux, Windows, or macOS
- **Cable**: Standard Baofeng K1 USB-to-serial programming cable
- **Python 3.10+** with `pyserial` (and optionally `PyQt6` for the APRS Gateway GUI):
  ```bash
  python3 -m pip install -r tools/requirements.txt
  ```
- **Linux serial permissions**: If you see `Permission denied` on `/dev/ttyUSB0`, add your user to `dialout`:
  ```bash
  sudo usermod -aG dialout $USER
  # Log out and back in for group changes to take effect
  ```
- **Identify the exact serial port** (especially if you have other radios/FTDI adapters plugged in!):
  ```bash
  python3 -m serial.tools.list_ports
  ```
  - Linux: usually `/dev/ttyUSB0` (or `/dev/ttyUSB2`, etc.)
  - macOS: `/dev/cu.usbserial-...`
  - Windows: `COM3`, `COM4`, etc.

---

## 3. Recommended Way: Guided Installer Wizard

Run the interactive installer from the repository root:

```bash
python3 tools/install_hxz.py
```

Follow steps **`[2] → [3] → [4] → [5]`** in order:
- **`[2]` Back up factory memory** (radio ON at normal screen → saves `my-backup/factory_memory_*.img`)
- **`[3]` Probe flash mode** (radio OFF → hold **both side buttons** → power ON; screen stays black)
- **`[4]` Flash `release/HXZ_Firmware.BF`** (verifies SHA-256 automatically before flashing)
- **`[5]` Install HXZ boot logo + all 14 apps** (wait for radio to reboot to normal screen; writes and read-back verifies every byte)

---

## 4. Manual Command-Line Installation

Replace `/dev/ttyUSB0` with your radio's port (`COM3` on Windows):

### Step 1 — Back up factory memory (radio ON, normal standby screen)
```bash
mkdir -p my-backup
python3 tools/radio_read.py /dev/ttyUSB0 my-backup/factory_memory.img
```

### Step 2 — Enter bootloader flash mode & probe (read-only)
Turn the radio **OFF**, hold **both side buttons** (`PTT` + side keys — specifically the two side keys below PTT), and turn it **ON**. The LCD stays black. Verify communication:
```bash
python3 tools/bootloader_probe.py /dev/ttyUSB0
```

### Step 3 — Flash main firmware (`release/HXZ_Firmware.BF`)
Verify the checksum in `release/SHA256SUMS.txt` (`d9bca2684ee165d1`), then flash:
```bash
python3 tools/flash_bf.py release/HXZ_Firmware.BF /dev/ttyUSB0 d9bca2684ee165d1
```
Do not unplug the cable or power off the radio while flashing (~8–15 seconds).

### Step 4 — Install the HXZ logo & all 14 overlay apps
Wait for the radio to reboot to its main screen (normal standby), then run:
```bash
python3 tools/setup_hxz.py /dev/ttyUSB0
```
`setup_hxz.py` only writes slots whose contents differ, preserves your channels, settings, quick messages (`0x194000`), and factory calibration (`0xF000`), and read-back verifies the logo and every single slot before restarting the radio.

### Updating Apps Later (Without Reflashing Main Firmware)
Whenever an overlay app (`.app`) is updated while the main firmware ABI hash (`0xdec616e9`) hasn't changed, simply run Step 4 (`setup_hxz.py`) from the normal standby screen — **no bootloader mode needed**.

---

## 5. Post-Install Setup

1. **Check TX Band Lock**: Fresh installs default to `FLOCK = UNLOCK`. To restrict TX to amateur bands, open `MENU → SETTINGS → SYSTEM → FLOCK` and select `FCC HAM` (or your regional plan).
2. **Verify `CALL` Button Shortcut**: Under `SETTINGS → KEYS → S1-SH`, confirm it is set to `TEXT` (Slot 7).
3. **Optional Hardware Inspection**: Read your RF chip ID, PA calibration tables, and slot occupancy without modifying anything:
   ```bash
   python3 tools/dump_hw_info.py /dev/ttyUSB0
   ```

---

## 6. Programming Channels, Bands & Quick Messages

**CHIRP is not compatible with HXZ Firmware.** Use the bundled WebSerial programmer instead:

1. Open `tools/UV-5RM_Channels.html` in **Google Chrome** or **Microsoft Edge** (WebSerial API required).
2. Turn the radio ON at its normal standby screen and connect the K1 cable.
3. Click **Read my radio** to edit your current channels and bands, or **Open a file** to import a CHIRP `.csv`.
4. Organize channels into up to **16 Bands** (accessible via the radio's `Band` key; hold `#` to scan the active band).
5. Click **Quick messages** at the top to customize the 10 built-in `TEXT` quick messages (stored at `0x194000`, independent of channels).
6. Click **Write to radio** — it automatically saves a local backup before writing and restarts the radio when done.

---

## 7. Troubleshooting

| Symptom | Cause & Fix |
|---|---|
| `NO RESPONSE` during `setup_hxz.py` | Ensure the radio is at the **normal standby screen** (not inside `APRS DIGI` with KISS enabled, and not in bootloader mode). Re-seat the K1 plug firmly — Baofeng jacks require a solid click. |
| `device reports readiness to read but returned no data` | Another program (e.g., `hxz_gateway_gui.py` or a browser tab with `UV-5RM_Channels.html`) still holds the serial port open. Close/disconnect it and retry. |
| `Permission denied` on Linux | Add user to `dialout` (`sudo usermod -aG dialout $USER`) and re-login. |
| Bootloader probe times out | Power off completely, hold both side buttons below PTT firmly *before* turning the volume knob ON; the screen must stay completely dark. |
