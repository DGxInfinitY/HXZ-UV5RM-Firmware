# APRS Digipeater, KISS TNC & Desktop Gateway Guide

HXZ Firmware turns your UV-5RM into a self-contained **APRS Digipeater** (standalone on USB-C power + external antenna) **and** a **115,200-baud bidirectional KISS TNC** paired with our PyQt6 desktop gateway (`tools/hxz_gateway_gui.py`) and headless CLI (`tools/kiss_igate.py`).

---

## 1. Standalone Digipeater Mode (No PC Required)

1. First, set your callsign, SSID, and coordinates in the **`APRS`** app (Slot 3) and press `MENU` to save (`0x1F7000`).
2. Open **`APRS DIGI`** (Slot 4) — it automatically loads your callsign, SSID, and coordinates.
3. Configure:
   - `DIGI MODE`:
     - **`WIDE1 FILL`** *(recommended for home/valley stations)* — digipeats `WIDE1-1` only.
     - **`WIDE1+2`** — full New n-N digipeater (`WIDE1-n` and `WIDE2-n`, decrementing `n` and inserting `YOURCALL-SSID*`).
     - **`OFF`** — monitor / pure KISS TNC mode (no digipeating).
   - `APRS FREQ`: `144.390 US` (or `145.825 ISS`, `144.800 EU`, `MASTER VFO`).
   - `TX POWER`: **`LOW`** or **`MID`** recommended for unattended USB-C operation to keep the PA cool.
   - `ID BEACON`: `15 MIN` or `30 MIN` (transmits your `#` digipeater symbol beacon; press `BAND` to send immediately).
4. Press `MENU` to save settings to flash (`0x1F9000`).

While running:
- Speaker audio is muted and squelch is kept wide open (`sql = 0`) so the BK4819 demodulator runs silently in hardware (~0% MCU overhead).
- Duplicate packets are suppressed for 30 seconds, your own callsign is never digipeated, and RSSI CSMA waits for a clear channel before keying.
- Top-right badge shows live state: green **`MON`** → amber **`SYNC`** (preamble locked) → red **`TX`**.

---

## 2. PyQt6 Desktop Gateway GUI (`tools/hxz_gateway_gui.py`)

Connect your K1 USB-serial cable, open **`APRS DIGI`** on the radio (`KISS 115200 = ON (K1)`), and launch:

```bash
python3 tools/hxz_gateway_gui.py
# Or simply (no arguments auto-launches the GUI):
python3 tools/kiss_igate.py
```

All GUI settings auto-save to `~/.config/hxz_gateway.json`.

### Tabs Overview
1. **Live Traffic & Raw AX.25**
   - Color-coded packet console (`RF RX` green, `RF->IS` amber, `IS->RF` cyan, `DRYRUN` violet, `MANUAL`/`RAW TX` orange, `TCP TX` purple) with filter dropdown, **Show Raw AX.25 Hex** toggle, and log export.
   - **TNC2 Composer**: Build and transmit standard APRS frames (`Src`, `Dest` = `APZ001`, `Path` = `WIDE1-1`, `Info`).
   - **Raw AX.25 Hex Composer**: Send arbitrary raw AX.25 frames (`16–144` bytes without FCS — `digi.app` computes and appends CRC-16 automatically), with live TNC2 decode preview and one-click **Encode from TNC2**.
2. **Passed Traffic Map**
   - Displays **only stations that actually passed through your gateway** (your amber QTH diamond + RF-heard / RF→IS / IS→RF pins) — never cluttered by unrelated internet feeds.
   - Dark-inverted OpenStreetMap tile underlay (cached in `~/.cache/hxz_map_tiles/`, toggleable for 100% offline tactical range-ring mode), drag-to-pan, scroll-to-zoom, mobile trail polylines, and click-to-inspect station panel (distance in km/mi, bearing, hops, path, last packet).
   - Decodes **Uncompressed**, **Compressed Base91**, **Mic-E**, and **Third-Party (`}`)** APRS positions.
3. **Serial & Timing (Live KISS Control)**
   - Push standard KISS timing (`TXDelay`, `CSMA SlotTime`, `TXTail`) and live HXZ radio settings (`Digi Mode`, `TX Power`, `AFSK Tone Gain`, `APRS Frequency`, `RX Modem`) directly to the UV-5RM over serial, with optional save to radio flash.
   - Configure gateway path & channel/PA safety guardrails (min TX cooldown, 5-minute burst cap, heard-station TTL, max RF hops).
   - Configure the built-in **TCP KISS Server** (`127.0.0.1:8001` default).
4. **APRS-IS iGate & Heard**
   - Configure Callsign-SSID, Passcode (with built-in **Calc Passcode** button), server (`noam.aprs2.net:14580` recommended in North America), QTH Lat/Lon, range filter radius, `TX-Allow` whitelist, **Enable APRS-IS (RF → IS)**, **Enable Bidirectional TX iGate (IS → RF)**, and **TX Dry-Run** test mode.
   - Live table of all stations heard/gated through your station.

---

## 3. Connecting Pat Winlink, YAAC, Xastir, or APRSdroid (TCP KISS Server)

Both the GUI and CLI include a multi-client **TCP KISS Server** (default **`127.0.0.1:8001`**, the same standard port as Direwolf).

- **Why use TCP KISS instead of opening `/dev/ttyUSB2` directly?** The HXZ gateway handles the 4-pulse `0xC0` serial wake handshake transparently so third-party apps never drop TX frames against the radio's 10 ms main tick loop, and allows multiple apps to share the radio simultaneously.
- **Pat Winlink / YAAC / Xastir**: Point your TCP KISS TNC port to `127.0.0.1`, port `8001`.
- **APRSdroid on Android (LAN)**: Change Bind from `127.0.0.1` to `0.0.0.0` (only on trusted local Wi-Fi), reconnect, and point APRSdroid's KISS-over-TCP connection to your PC's LAN IP on port `8001`.

---

## 4. Headless CLI Gateway (`tools/kiss_igate.py`)

Ideal for Raspberry Pi or server deployments:

```bash
# Compute your APRS-IS passcode (licensed amateurs)
python3 tools/kiss_igate.py --calc-passcode N0CALL

# Monitor RF + TCP KISS server only (no internet)
python3 tools/kiss_igate.py /dev/ttyUSB2

# Full live bidirectional RX + TX APRS-IS iGate + TCP KISS server on port 8001
python3 tools/kiss_igate.py /dev/ttyUSB2 \
  --igate N0CALL-10 12345 \
  --tx-igate \
  --pos 39.73920 -104.99030 \
  --tx-allow N0CALL-7 \
  --server noam.aprs2.net

# Dry-run IS->RF rules safely (gates RF->IS live, logs IS->RF without keying)
python3 tools/kiss_igate.py /dev/ttyUSB2 \
  --igate N0CALL-10 12345 --tx-igate --tx-dry-run --pos 39.73920 -104.99030

# Send one manual packet via KISS TX and exit
python3 tools/kiss_igate.py /dev/ttyUSB2 \
  --send "N0CALL-7>APZ001,WIDE1-1:>HXZ KISS TX test"
```

Interactive CLI commands while running: `/status`, `/heard`, `/tx SRC>APZ001,WIDE1-1:>msg`, `/quit`.

---

## 5. Wire Protocol & Hardware Notes

### KISS Command Support in `digi.app` (115,200 baud, 8N1)
| Command Byte | Meaning | Payload |
|---|---|---|
| `0x00` | KISS Data Frame (TX/RX) | Raw AX.25 frame (`16–144` bytes, no FCS; radio computes/checks CRC-16) |
| `0x01` | `TXDELAY` | 1 byte (`5–100`, in 10 ms units = 50–1000 ms preamble) |
| `0x03` | `SLOTTIME` | 1 byte (`1–50`, in 10 ms units = CSMA RSSI poll step) |
| `0x04` | `TXTAIL` | 1 byte (`1–50`, in 10 ms units = post-frame flags) |
| `0x06` | `SETHARDWARE` (HXZ Live Control) | `[0x01, mode]` Digi Mode (0–2); `[0x02, pwr]` Power (0–2); `[0x03, gain]` AFSK Gain (20–90); `[0x04, idx]` Freq Preset (0–3); `[0x05, direct]` RX Modem (0=FFSK, 1=FSK1200); `[0x10]` Send ID Beacon; `[0x11]` Save to Flash |

### RF Performance Notes
- **TX**: Crystal-timed 1200.00 bps Bell 202 AFSK (`1200/2200 Hz`) with flat TX filter (`REG_2B = 0x0005`) — verified decoding reliably over 7.5+ miles into commercial APRS digipeaters.
- **RX**: Uses the BK4819's hardware FFSK demodulator (`REG_58 = 0x1321`, `REG_72 = 0x3065`) syncing on alternating 4-byte NRZI `0x7E` preambles (`0x01010101` / `0xFEFEFEFE`) with instant incremental CRC-16 validation (~13 ms decode latency). Because the BK4819 silicon FFSK demodulator is natively tuned to `1200/2400 Hz` rather than exact Bell 202 `1200/2200 Hz`, strong/local signals decode cleanly standalone, whereas weak fringe-signal DX RX will still perform best using our **`PACKET`** flat-audio app paired with Direwolf over an audio interface.
- **CPS Reminder**: Exit **`APRS DIGI`** back to standby whenever you want to run CPS tools (`setup_hxz.py`, `UV-5RM_Channels.html`, `dump_hw_info.py`), because KISS owns `USART1` while `APRS DIGI` is open.
