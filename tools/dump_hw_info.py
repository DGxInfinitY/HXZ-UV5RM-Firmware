"""Read-only hardware & calibration dump for UV-5RM custom firmware.

  dump_hw_info.py PORT [OUT_DIR] [--full-flash]

Reads the factory calibration region (0xF000-0xFFFF, 4 KB), installed overlay
app headers, settings, and VFO via the custom firmware's read-only CPS commands.
Never writes to the radio.
"""
import os
import struct
import sys

here = os.path.dirname(os.path.abspath(__file__))
source = open(os.path.join(here, "cps_tool.py"), encoding="utf-8").read()
exec(source[:source.index("def do_logo")])

READ = 0x52
RAW_CHUNK = 64
SLOT_BASE = 0x14C000
CAL_START = 0xF000
CAL_SIZE = 0x1000  # 4 KB sector (0xF000..0xFFFF)
FLASH_SIZE = 0x200000  # 2 MB


def read_raw(cps, addr, length):
    assert addr % RAW_CHUNK == 0
    out = bytearray()
    blocks = -(-length // RAW_CHUNK)
    for i in range(blocks):
        if length >= 0x10000 and i % 512 == 0:
            print(f"  reading {addr + i * RAW_CHUNK:#08x} / {addr + length:#08x}...", flush=True)
        out += cps.send(READ_RAW, addr // RAW_CHUNK + i)[2]
    return bytes(out[:length])


def hexdump_line(data):
    return " ".join(f"{b:02X}" for b in data)


def ascii_clean(data):
    return "".join(chr(b) if 32 <= b < 127 else "." for b in data)


def decode_cal(cal):
    print("\n=== FACTORY CALIBRATION BLOCK (0xF000 - 0xF2FF) ===")
    for label, base in [("HIGH", 0x000), ("MID ", 0x040), ("LOW ", 0x080)]:
        uhf = cal[base:base + 16]
        vhf = cal[base + 0x10:base + 0x20]
        m200 = cal[base + 0x20:base + 0x30]
        r30 = cal[base + 0x30:base + 0x40]
        print(f"PA {label} UHF  (0xF{base:03X}): {hexdump_line(uhf)}")
        print(f"PA {label} VHF  (0xF{base+0x10:03X}): {hexdump_line(vhf)}")
        print(f"PA {label} 200M (0xF{base+0x20:03X}): {hexdump_line(m200)}")
        if any(b != 0xFF for b in r30):
            print(f"PA {label} +30  (0xF{base+0x30:03X}): {hexdump_line(r30)}")

    print(f"\nSQL TH_IN    (0xF0C0): {list(cal[0x0C0:0x0CA])}")
    print(f"SQL TH_OUT   (0xF0D0): {list(cal[0x0D0:0x0DA])}")
    print(f"SQL OFF U400 (0xF0E0): {list(cal[0x0E0:0x0F0])}")
    print(f"SQL OFF V136 (0xF0F0): {list(cal[0x0F0:0x100])}")
    print(f"SQL OFF V200 (0xF100): {list(cal[0x100:0x110])}")
    print(f"SQL OFF U350 (0xF110): {list(cal[0x110:0x120])}")

    batt = cal[0x200:0x206]
    print(f"\nBATT CAL     (0xF200): {list(batt)} ({hexdump_line(batt)})")

    mod = cal[0x210:0x220]
    print(f"MOD/AF/XTAL  (0xF210): {hexdump_line(mod)}")
    print(
        f"  mic_mod_depth={mod[0]}  cts_mod_depth={mod[1]}  dcs_mod_depth={mod[2]}  "
        f"vol_wb={mod[3]}  vol_nb={mod[4]}  b5={mod[5]}  xtal_adjust={mod[6]}"
    )

    band = cal[0x230:0x245]
    print(f"\nBAND BLOCK   (0xF230): {hexdump_line(band)}")

    model_area = cal[0x250:0x290]
    print(f"MODEL AREA   (0xF250): {hexdump_line(model_area[:32])}")
    print(f"  ascii @0xF250: {ascii_clean(model_area)!r}")
    print(f"  ascii @0xF255: {ascii_clean(cal[0x255:0x275])!r}")

    # Show any other non-FF 16-byte rows in 0xF120..0xF3FF
    print("\nOther non-FF rows in 0xF120..0xF3FF:")
    for off in range(0x120, 0x400, 16):
        if 0x200 <= off < 0x290:
            continue
        row = cal[off:off + 16]
        if any(b != 0xFF for b in row):
            print(f"  0x{CAL_START + off:04X}: {hexdump_line(row)}  |{ascii_clean(row)}|")


def main():
    args = sys.argv[1:]
    if not args:
        raise SystemExit("Usage: dump_hw_info.py PORT [OUT_DIR] [--full-flash]")
    full_flash = "--full-flash" in args
    pos = [a for a in args if a != "--full-flash"]
    port = pos[0]
    out_dir = pos[1] if len(pos) > 1 else os.path.join(here, "..", "my-backup")
    os.makedirs(out_dir, exist_ok=True)

    cps = Cps(port)
    try:
        cal = read_raw(cps, CAL_START, CAL_SIZE)
        decode_cal(cal)
        cal_path = os.path.join(out_dir, "cal_block_f000.bin")
        open(cal_path, "wb").write(cal)
        print(f"\nSaved 4 KB calibration sector -> {cal_path}")

        print("\n=== INSTALLED OVERLAY APP SLOTS (0..15) ===")
        for slot in range(SLOT_COUNT):
            addr = SLOT_BASE + slot * SLOT_SIZE if slot < 9 else 0x198000 + (slot - 9) * SLOT_SIZE
            hdr = read_raw(cps, addr, 128)
            if hdr[:4] == b"OVL1":
                bhash, segs = struct.unpack_from("<IB", hdr, 4)
                name = hdr[12:28].split(b"\0")[0].decode("ascii", "replace")
                total_img = sum(struct.unpack_from("<I", hdr, 28 + i * 20 + 4)[0] for i in range(segs))
                print(f"  slot {slot}: {name:16s}  segs={segs}  img={total_img:5d} B  abi_hash={bhash:#010x}")
            else:
                print(f"  slot {slot}: (empty)")

        settings = cps.send(READ, 0x9000)[2]
        print(f"\n=== SETTINGS ({len(settings)} bytes) ===")
        print(
            f"  sql={settings[0]}  tail_elim={bool(settings[1])}  busy_lock={bool(settings[2])}  "
            f"tx_forbid={bool(settings[3])}  dual_standby={bool(settings[5])}  "
            f"vox={bool(settings[6])}  beeps={bool(settings[9])}  roger={settings[10]}  "
            f"save_level={settings[15]}  band_lock={settings[29]}"
        )

        if full_flash:
            print("\n=== FULL 2 MB SPI FLASH DUMP ===")
            full = read_raw(cps, 0, FLASH_SIZE)
            full_path = os.path.join(out_dir, "full_spi_flash_2mb.bin")
            open(full_path, "wb").write(full)
            print(f"Saved full 2 MB SPI flash -> {full_path}")
    finally:
        cps.end()
        print("Done; radio restarting.")


if __name__ == "__main__":
    main()
