#!/usr/bin/env python3
"""HXZ Firmware Interactive Installer & Utility Launcher for Baofeng UV-5RM / UV-5RH.

Provides a single, guided cross-platform workflow (Linux / Windows / macOS):
  1. Inspect radio hardware & calibration (read-only)
  2. Back up factory memory (recommended before first flash)
  3. Probe bootloader flash mode (read-only)
  4. Flash HXZ_Firmware.BF (with SHA-256 verification)
  5. Install / update Tactical Amber HXZ boot logo & all 14 overlay apps
  6. Launch HXZ APRS Gateway GUI (PyQt6)
  7. Open WebSerial Channel & Band Programmer (Chrome / Edge)
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import sys
import time
import webbrowser

try:
    import serial.tools.list_ports
except ImportError:
    print("Missing dependency: pyserial.")
    print("Install it with:  python3 -m pip install -r tools/requirements.txt")
    raise SystemExit(1)

TOOLS_DIR = os.path.dirname(os.path.abspath(__file__))
REPO_ROOT = os.path.abspath(os.path.join(TOOLS_DIR, ".."))
RELEASE_DIR = os.path.join(REPO_ROOT, "release")
FW_PATH = os.path.join(RELEASE_DIR, "HXZ_Firmware.BF")
SUMS_PATH = os.path.join(RELEASE_DIR, "SHA256SUMS.txt")
BACKUP_DIR = os.path.join(REPO_ROOT, "my-backup")


def expected_fw_sha256() -> str:
    with open(SUMS_PATH, "r", encoding="utf-8") as f:
        for line in f:
            parts = line.strip().split()
            if len(parts) == 2 and parts[1] == "HXZ_Firmware.BF":
                return parts[0]
    raise RuntimeError(f"HXZ_Firmware.BF not found in {SUMS_PATH}")


def verify_fw_checksum() -> str:
    want = expected_fw_sha256()
    got = hashlib.sha256(open(FW_PATH, "rb").read()).hexdigest()
    if got != want:
        raise RuntimeError(f"Checksum mismatch for {FW_PATH}:\n  expected {want}\n  got      {got}")
    return got


def choose_port(current: str | None = None) -> str:
    ports = list(serial.tools.list_ports.comports())
    print("\nDetected serial ports:")
    if not ports:
        print("  (none detected — plug in your K1 programming cable)")
    for idx, p in enumerate(ports, 1):
        desc = f" — {p.description}" if p.description and p.description != "n/a" else ""
        print(f"  [{idx}] {p.device}{desc}")
    prompt = f"Select port number or type device path [{current or (ports[0].device if ports else '/dev/ttyUSB0')}]: "
    raw = input(prompt).strip()
    if not raw:
        return current or (ports[0].device if ports else "/dev/ttyUSB0")
    if raw.isdigit() and 1 <= int(raw) <= len(ports):
        return ports[int(raw) - 1].device
    return raw


def run_tool(script: str, *args: str) -> int:
    cmd = [sys.executable, os.path.join(TOOLS_DIR, script), *args]
    print(f"\n> {' '.join(cmd)}\n")
    return subprocess.call(cmd)


def main() -> None:
    print("=" * 68)
    print("  HXZ FIRMWARE INSTALLER  —  Baofeng UV-5RM / UV-5RH (BK4819 & BK4829)")
    print("=" * 68)
    print("  WARNING: Only select the serial port for your UV-5RM K1 cable.")
    print("  Check hardware ID first: hold [8] while powering on ->")
    print("    Supported: 5RHNRFB-YP07 (BK4829)  |  5RHBK V0.14 (BK4819)")

    port = sys.argv[1] if len(sys.argv) > 1 else choose_port()

    while True:
        print(f"\n--- Active Serial Port: {port} ---")
        print("  [1] Inspect radio hardware & calibration (read-only, normal screen)")
        print("  [2] Back up factory memory to my-backup/ (recommended first!)")
        print("  [3] Probe flash/bootloader mode (hold BOTH side keys + power on)")
        print("  [4] Flash main firmware (release/HXZ_Firmware.BF) [FLASH MODE]")
        print("  [5] Install / update HXZ boot logo + all 14 apps [NORMAL SCREEN]")
        print("  [6] Launch HXZ APRS Gateway & Tactical Map GUI (PyQt6)")
        print("  [7] Open WebSerial Channel & Band Programmer (Chrome / Edge)")
        print("  [p] Change serial port")
        print("  [q] Quit")

        choice = input("\nChoose an option: ").strip().lower()
        if choice == "q":
            break
        elif choice == "p":
            port = choose_port(port)
        elif choice == "1":
            run_tool("dump_hw_info.py", port)
        elif choice == "2":
            os.makedirs(BACKUP_DIR, exist_ok=True)
            out = os.path.join(BACKUP_DIR, f"factory_memory_{time.strftime('%Y%m%d_%H%M%S')}.img")
            print("Make sure the radio is powered ON at its normal standby screen.")
            input("Press Enter to start read-only backup...")
            run_tool("radio_read.py", port, out)
        elif choice == "3":
            print("Turn radio OFF, hold BOTH side buttons, turn ON (screen stays black).")
            input("Press Enter to probe bootloader...")
            run_tool("bootloader_probe.py", port)
        elif choice == "4":
            try:
                sha = verify_fw_checksum()
            except Exception as exc:
                print(f"[ERROR] {exc}")
                continue
            print(f"\nVerified release/HXZ_Firmware.BF")
            print(f"  SHA-256: {sha}")
            print(f"  Target : {port}")
            print("Ensure radio is in FLASH MODE (hold both side buttons + power on; screen black).")
            print("Do NOT unplug the cable or turn off the radio while flashing.")
            confirm = input("Type YES to flash firmware: ").strip()
            if confirm == "YES":
                rc = run_tool("flash_bf.py", FW_PATH, port, sha[:16])
                if rc == 0:
                    print("\nFirmware flashed! Wait for radio to reboot to standby, then run [5].")
            else:
                print("Cancelled.")
        elif choice == "5":
            print("Make sure radio is at its NORMAL standby screen (not inside APRS DIGI).")
            input("Press Enter to install/update HXZ logo + all 14 apps...")
            run_tool("setup_hxz.py", port)
        elif choice == "6":
            print("Tip: Open APRS DIGI on your UV-5RM with KISS 115200 = ON before clicking Connect.")
            run_tool("hxz_gateway_gui.py", port)
        elif choice == "7":
            html = os.path.join(TOOLS_DIR, "UV-5RM_Channels.html")
            print(f"Opening {html} (requires Chrome or Edge for WebSerial)...")
            webbrowser.open(f"file://{html}")
        else:
            print("Unknown option.")


if __name__ == "__main__":
    main()
