"""Install the HXZ Tactical Amber boot logo and full 14-app suite across the 16-slot layout.

  setup_hxz.py PORT [LOGO.rgb565] [APPS_DIR]

Writes only what differs, preserves channels, settings, quick messages (0x194000),
and calibration (0xF000), then reads every written slot and the logo back to verify.
Requires HXZ_Firmware.BF (16-slot firmware) to be flashed first.
"""
import os
import sys

here = os.path.dirname(os.path.abspath(__file__))
source = open(os.path.join(here, "cps_tool.py"), encoding="utf-8").read()
exec(source[:source.index("def do_logo")])

SLOT_BASE = 0x14C000
EXTRA_BASE = 0x198000
RAW_CHUNK = 64

# Reorganized 14-app HXZ Suite (slots 14-15 free)
# Slot 7 MUST stay text.app (bound to physical CALL button S1-SH)
LAYOUT = [
    # Core radio
    "settings.app",   # 0  SETTINGS
    "chanmgr.app",    # 1  CHAN MGR
    # Digital, Packet & APRS
    "packet.app",     # 2  PACKET
    "aprs.app",       # 3  APRS
    "digi.app",       # 4  APRS DIGI
    # Weak-signal & experimental modes
    "cw.app",         # 5  CW
    "ssb.app",        # 6  SSB LAB
    # Messaging (hardcoded CALL button shortcut)
    "text.app",       # 7  TEXT
    # RF Analysis & Scanning
    "spectrum.app",   # 8  SPECTRUM
    "bandsweep.app",  # 9  BAND SWEEP   (extra flash region 0x198000)
    "searchqt.app",   # 10 SEARCH/QT SCAN
    "foxhunt.app",    # 11 FOX HUNT
    "rptfinder.app",  # 12 RPT FINDER
    # Broadcast
    "fm.app",         # 13 FM
]


def slot_addr(slot):
    if slot < 9:
        return SLOT_BASE + slot * SLOT_SIZE
    return EXTRA_BASE + (slot - 9) * SLOT_SIZE


def read_raw(cps, addr, length):
    assert addr % RAW_CHUNK == 0
    out = bytearray()
    for i in range(-(-length // RAW_CHUNK)):
        out += cps.send(READ_RAW, addr // RAW_CHUNK + i)[2]
    return bytes(out[:length])


def name_of(data):
    return data[12:28].split(b"\0")[0].decode("ascii", "replace")


def read_logo(cps):
    got = bytearray()
    for off in range(0, LOGO_SIZE, CHUNK):
        got += cps.send(READ_LOGO, off)[2]
    return bytes(got[:LOGO_SIZE])


def main():
    if len(sys.argv) < 2:
        raise SystemExit("Usage: setup_hxz.py PORT [LOGO.rgb565] [APPS_DIR]")
    port = sys.argv[1]
    root = os.path.join(here, "..")
    logo_path = sys.argv[2] if len(sys.argv) > 2 else os.path.join(root, "release", "hxz_logo.rgb565")
    apps_dir = sys.argv[3] if len(sys.argv) > 3 else os.path.join(root, "release", "apps")

    apps = [open(os.path.join(apps_dir, name), "rb").read() for name in LAYOUT]
    logo = open(logo_path, "rb").read()
    assert len(logo) == LOGO_SIZE, len(logo)
    assert all(a[:4] == b"OVL1" and len(a) <= SLOT_SIZE for a in apps)

    cps = Cps(port)
    try:
        if read_logo(cps) == logo:
            print("HXZ logo already in place")
        else:
            for off in range(0, LOGO_SIZE, CHUNK):
                cps.send(WRITE_LOGO, off, logo[off:off + CHUNK], ERASE_TIMEOUT if off == 0 else FRAME_TIMEOUT)
            print("HXZ logo written")

        for slot, data in enumerate(apps):
            if read_raw(cps, slot_addr(slot), len(data)) == data:
                print(f"slot {slot:2d}: {name_of(data):16s} already in place")
                continue
            cps.send(APP_ERASE, slot, b"", ERASE_TIMEOUT)
            padded = data.ljust(-(-len(data) // CHUNK) * CHUNK, b"\xff")
            for off in range(0, len(padded), CHUNK):
                cps.send(APP_WRITE, off, padded[off:off + CHUNK])
            print(f"slot {slot:2d}: wrote {name_of(data):16s} ({len(data)} bytes)")

        print("\nRead-back verification:")
        if read_logo(cps) != logo:
            raise SystemExit("LOGO VERIFY FAILED")
        print("  HXZ logo verified")
        for slot, data in enumerate(apps):
            if read_raw(cps, slot_addr(slot), len(data)) != data:
                raise SystemExit(f"SLOT {slot} VERIFY FAILED")
            print(f"  slot {slot:2d}: {name_of(data):16s} verified")
    finally:
        cps.end()
        print("Done; radio restarting into HXZ Firmware.")


if __name__ == "__main__":
    main()
