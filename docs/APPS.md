# Complete App Reference (All 14 Installed Apps)

Press **`MENU`** from the standby screen to open **`HXZ APPS`**. Apps are grouped logically across slots `0..13` (slots `14–15` are free for future apps).

---

## Slot 0 — `SETTINGS`
Radio, channel, keybinding, and system configuration split cleanly by scope:
- **`CURRENT CHANNEL`**: `W/N` (Wide/Narrow), `PWR` (High/Mid/Low), `RX TONE`, `TX TONE`, `SHIFT`, `OFFSET`, `RX SCRAMBLE` (receive-only voice inversion groups 1–8), `BUSY LOCK`, `SCAN` (include/skip). Saved to the active channel when you press `MENU`.
- **`ALL CHANNELS`**: `SQL` (0–9), `MIC GAIN`, `STEP`, `TOT`, `TDR` (dual watch), `SAVE` (battery save), `TXINH`, `SCANMD`, `RIT`, `CH DISP` (Freq / Name / Name+Freq).
- **`KEYS`**: Assign short/long press functions for side buttons (`S1-SH` defaults to `TEXT`).
- **`SYSTEM`**: `DEVICE ID` (appended to `TEXT` messages as ` -NAME`), `FLOCK` (TX band plan lock), `ROGER` (`OFF`, `ROGER`, `MDC1200`, `COIN`, `MORSE K`, `CHIRP`), `BEEP`, `STE` (squelch tail elimination), `VOX`, `BACKLIGHT`, `INFO` (shows `UV-5RM / HXZ-FW` and chip ID).
- **Controls**: `UP`/`DOWN` browse, `MENU` enter/save, `EXIT` revert & go back.

---

## Slot 1 — `CHAN MGR`
On-radio channel manager for editing, naming, copying, or deleting memory channels (`0..999`) directly without a PC.
- **Controls**: `UP`/`DOWN` select channel/field, `MENU` edit/confirm, `EXIT` cancel/exit.

---

## Slot 2 — `PACKET`
**Flat-Audio High-Speed Modem Lab** (config saved at NOR flash `0x1F5000`, magic `PKT1`).
Designed for external hardware/software modems (**9600-baud FSK**, **Data2G FM**, **VARA FM Wide**, **Direwolf 1200/9600**) connected to the K1 audio jack. Gives direct real-time control over **23 BK4819/BK4829 baseband & audio registers**:

| Option | Register / Effect |
|---|---|
| `PROFILE` | Quick presets: `9600 FLAT` (all voice filters bypassed, wide 25 kHz, flat audio), `DATA2G FM`, `AFSK 1200`, `VOICE` |
| `TX DE-EMPH` / `TX HPF` / `TX LPF1` | `REG_2B[2:0]` — bypass TX pre-emphasis, 300 Hz HPF, and 3 kHz LPF1 for flat baseband response |
| `RX DE-EMPH` / `RX HPF` / `RX LPF` | `REG_2B[10:8]` — bypass RX de-emphasis, 300 Hz HPF, and 3 kHz LPF (true discriminator-style flat RX out) |
| `RF BW` / `WEAK BW` | `REG_43[14:12]` & `[11:9]` — IF RF filter width (wider for 9600/Data2G) |
| `TX LPF2` | `REG_43[8:6]` — secondary TX low-pass cutoff (up to 4.5 kHz) |
| `BW MODE` | `REG_43[5:4]` — `25 kHz` Wide vs `12.5 kHz` Narrow |
| `DEMOD +6dB` | `REG_43[2]` — post-demodulator +6 dB boost |
| `AF INVERT` | `REG_47[13]` — invert RX audio polarity (crucial for polarity-sensitive FSK/9600 modems) |
| `AF GAIN` / `DAC GAIN` | `REG_48` — fine digital/analog RX output level into your soundcard/TNC |
| `MIC SENS` | `REG_7D` — 5-bit (0–31 on BK4819) or 7-bit (0–127 on BK4829) mic input level |
| `DEV SCALE` | `REG_40` — FM deviation scaling |
| `COMPANDER` / `AGC` | Toggle internal compander & AGC freeze for clean eye diagrams |
| `SQL` / `POWER` / `PTT` | Open squelch (`0`), set TX power, test PTT |

- **Controls**: `UP`/`DOWN` select parameter, `*`/`#` adjust value, `A/B` cycle profile presets, `MENU` save to flash, `EXIT` restore normal voice filters & exit.
- **Automatic Hygiene**: Disables `STE`, `ROGER`, `BEEP`, `VOX`, `TDR`, `POWER SAVE`, and `ANI` while open, restoring all settings on exit.

---

## Slot 3 — `APRS`
**Standalone 1200-Baud Bell 202 AFSK AX.25 UI Beacon** (config saved at NOR flash `0x1F7000`, magic `APR1` — also automatically read by `APRS DIGI`).

- **Protocol**: Standard AX.25 UI frame (`0x03`/`0xF0`), HDLC bit-stuffing, NRZI encoding, reflected CRC-16-CCITT FCS, crystal-timed via AT32F421 120 MHz `SYST` (`100,000` cycles/bit = exact 1200.00 bps) driving BK4819 `REG_71` (`1200 Hz` Mark / `2200 Hz` Space) with flat TX filter (`REG_2B = 0x0005`).
- **Menu Options**:
  - `CALLSIGN`: Press `MENU` to enter direct multi-tap keypad editor (`2–9` letters, `0–9` digits, `EXIT` backspace, `MENU` confirm).
  - `SSID`: `0–15` (standard APRS SSIDs: `-7` HT, `-9` mobile, `-10` iGate).
  - `LATITUDE` / `LONGITUDE`: Press `MENU` for fast **direct numeric keypad entry** (`0–9` digits, `#` = decimal `.`, `*` = toggle `N/S` or `E/W`, `EXIT` = backspace, `MENU` = confirm). Outside edit mode: `*`/`#` step `±0.01°`, `1`/`3` step `±1.00°`.
  - `APRS FREQ`: `144.390 US`, `145.825 ISS`, `144.800 EU`, or `MASTER VFO`.
  - `PATH`: `WIDE1-1`, `WIDE1,W2-1`, `ARISS`, or `DIRECT`.
  - `SYMBOL`: `HT/WALK ([)`, `CAR (>)`, `HOME (-)`, `BIKE (b)`, `BALLOON (O)`, `TRUCK (k)`.
  - `TX POWER`: `HIGH` / `MID` / `LOW`.
  - `TONE GAIN`: `20–90` (default `56–60`; adjusts AFSK deviation).
  - `AUTO BCN`: `OFF`, `1`, `2`, `5`, or `10` min.
  - `SEND BEACON`: Press `MENU` (or press `BAND` / `PTT` from any row) to transmit immediately.
- **Controls**: `UP`/`DOWN` navigate, `*`/`#` adjust, `MENU` edit callsign/coords or save config, `BAND`/`PTT` transmit now, `EXIT` exit.

---

## Slot 4 — `APRS DIGI`
**Standalone New n-N APRS Digipeater + 115,200-Baud Bidirectional KISS TNC** (config saved at NOR flash `0x1F9000`, magic `DIG1`; reads your callsign/SSID/coordinates automatically from `APRS` at `0x1F7000`).

See **[docs/APRS_GATEWAY.md](APRS_GATEWAY.md)** for full details on standalone digipeating, the PyQt6 Gateway GUI, Passed-Traffic Map, Raw AX.25, and TCP KISS Server.

- **Menu Options**: `DIGI MODE` (`OFF` / `WIDE1 FILL` / `WIDE1+2`), `KISS 115200` (`ON (K1)` / `OFF`), `APRS FREQ` (`144.390 US` / `145.825 ISS` / `144.800 EU` / `MASTER VFO`), `RX MODEM` (`FFSK EXP` / `FSK 1200`), `TX POWER`, `AFSK GAIN`, `ID BEACON` (`OFF` / `10` / `15` / `30 MIN`), `SEND ID/TEST`.
- **Live Header**: Frequency + `R:` (RF RX count) / `D:` (Digipeated count) / `K:` (KISS TX count), your callsign + last heard station, and status badge (`MON` / amber `SYNC` / red `TX` / `SAVED`).
- **Controls**: `UP`/`DOWN` navigate, `*`/`#` adjust, `BAND` send ID beacon now, `MENU` save config to flash, `EXIT` restore normal FM RX & CPS serial interrupt.

---

## Slot 5 — `CW`
**True A1A Bare-Carrier CW + FM MCW Keyer & Beacon** (config saved at NOR flash `0x1F6000`, magic `CW01`).

- **Modes**:
  - **True A1A CW**: Zero-IF USB receiver (`-pitch_hz` BFO offset + narrow 1.7 kHz IF filter) and true unmodulated bare carrier TX (`REG_40 = 0x0000`, mic muted) with **4-step (~3 ms) soft-ramped PA bias** to suppress key clicks!
  - **FM MCW**: Modulated CW tone over FM carrier (useful for FM repeater IDs or practice with FM HTs).
- **Keying Inputs**:
  - **Straight Key**: `PTT` button (or K1 external key).
  - **Built-in Iambic Paddle**: `*` = DIT, `#` = DAH (supports squeeze alternation + configurable WPM `8–35`).
  - **4 Programmable Macros (`1`–`4`)**: `1` = `CQ CQ DE <CALL> K`, `2` = `DE <CALL> 599`, `3` = `R R TU 73`, `4` = `<CALL> BEACON`.
- **Options**: `MODE` (`A1A CW` / `FM MCW`), `WPM`, `PITCH` (`500–900 Hz`), `SIDETONE` (`OFF`/`LOW`/`MID`/`HIGH`), `RIT` (`±1000 Hz`), `POWER`, `BEACON` interval.
- **Controls**: `UP`/`DOWN` navigate, `*`/`#` paddle (or adjust when not keying), `1–4` fire macros, `MENU` save settings, `EXIT` disarm TX & exit.

---

## Slot 6 — `SSB LAB`
**Zero-IF USB/LSB/AM/FM Receiver, RF Gain Lab & Experimental PA-Bias TX** (config saved at NOR flash `0x1F8000`, magic `SSB1`).

- **RX Modes**: `USB` / `LSB` (Zero-IF `REG_3D = 0x0000` with tunable BFO offset), `AM` (native BK4819/BK4829 AM demod), `FM`.
- **Fine Tuning**: Step sizes from **`10 Hz`** up to `25 kHz` for zero-beating SSB/CW signals cleanly.
- **Manual RF Gain Lab**: Direct control over BK4819 `LNA`, `LNAs`, `PGA`, `IF` bandwidth, and `AGC` auto/manual hold so strong adjacent signals don't overload Zero-IF reception.
- **Experimental PA-Bias Envelope TX** *(Dummy-Load Bench Testing Only)*: Modulates BK4819 PA bias (`REG_36`) from the microphone envelope — **disabled by default** (`TX LOCK = SAFE`); only unlock into a 50 Ω dummy load.

---

## Slot 7 — `TEXT` *(Hardware `CALL` Button Shortcut)*
Peer-to-peer off-grid FSK text messaging between two UV-5RM radios with automatic retries and delivery confirmation (message log at `0x1F0000`, Quick Messages at `0x194000`, Device ID at `0x1F4000`).

- **Usage**: Open `TEXT` on both radios on the same simplex frequency (press `CALL` to open/close from standby).
- **Controls**: `0–9` multi-tap typing, `MENU` send, `EXIT` backspace / stop retries / exit, `UP`/`DOWN` scroll history, `VFO/MR` open 10 Quick Messages, `BAND` send numbered ping, `A/B` toggle Low/High power, hold `*` key lock, hold `#` twice erase history.
- **Status Marks**: `>` sending, `+` confirmed, `!` unconfirmed, `<` received.

---

## Slot 8 — `SPECTRUM`
Real-time RF spectrum scope centered on your current frequency with peak-hold line, adjustable span, and marker readout. Restores receiver AGC/gain cleanly on `EXIT`.

---

## Slot 9 — `BAND SWEEP`
Sweeps across your selected Band or custom frequency range, logging active carriers and RSSI peaks. Restores receiver gain cleanly on `EXIT`.

---

## Slot 10 — `SEARCH/QT SCAN`
Two-in-one nearby signal frequency counter (`SEARCH`) and CTCSS/DCS tone finder (`QT SCAN`):
- Press **`1`** to switch between `QT SCAN` and `SEARCH`.
- In `SEARCH`: `A/B` cycles bands (`UHF`, `VHF`, `200M`, `350M`); `MENU` saves found frequency + tone to Master VFO.
- In `QT SCAN`: waits for squelch open on current frequency, decodes CTCSS or DCS (including inverted DCS twins); `MENU` saves tone to channel.

---

## Slot 11 — `FOX HUNT`
Transmitter-hunting RSSI meter with live dBm readout, peak hold, trend indicator, audio mute toggle (`1`), direct frequency entry (`5`), calibration reset (`0`), and 20–40 dB/decade rough distance estimator (`MENU` to calibrate at a known distance).

---

## Slot 12 — `RPT FINDER`
Tunes to a repeater's output frequency and automatically probes standard regional input offsets during traffic to discover the repeater's **input frequency** and **CTCSS/DCS access tone**, then lets you save the working repeater straight to a memory channel (`MENU`).

---

## Slot 13 — `FM`
Broadcast FM radio receiver (87.5–108 MHz) driving the internal RDA5807 FM tuner chip with station presets and scan.
