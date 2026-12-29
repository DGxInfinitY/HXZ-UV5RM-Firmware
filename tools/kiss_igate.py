#!/usr/bin/env python3
"""HXZ Firmware Bidirectional KISS Serial Monitor & RX/TX APRS-IS iGate.

Connects to the UV-5RM running HXZ's `APRS DIGI` app (with KISS 115200 = ON)
over the K1 USB-serial programming cable (e.g., /dev/ttyUSB2).

Features:
  - RF -> APRS-IS (RX iGate): Decodes KISS AX.25 frames from the radio, tracks
    recently heard local RF stations, and gates valid packets to APRS-IS with
    standard `,qAR,<CALL>` q-construct (skipping TCPIP/NOGATE/RFONLY).
  - APRS-IS -> RF (TX iGate, opt-in via --tx-igate): Listens to APRS-IS, gates
    APRS messages addressed to locally heard RF stations (or --tx-allow calls)
    back to RF using official APRS 1.0.1 third-party (`}`) encapsulation with
    duplicate suppression and thermal/channel rate limiting.
  - Optional APRS-IS iGate position beacon (--pos LAT LON) so your station
    appears on aprs.fi with the official `I` iGate symbol.
  - Live interactive console commands while running:
      /status   Show counters and rate-limit state
      /heard    List recently heard RF stations
      /tx LINE  Manually transmit a TNC2 packet over RF via KISS
      /quit     Exit cleanly

Examples:
  # Monitor decoded RF packets only:
  python3 kiss_igate.py /dev/ttyUSB2

  # RX-only APRS-IS iGate:
  python3 kiss_igate.py /dev/ttyUSB2 --igate N0CALL-10 12345 --pos 39.73920 -104.99030

  # Full live Bidirectional RX + TX APRS-IS iGate:
  python3 kiss_igate.py /dev/ttyUSB2 --igate N0CALL-10 12345 --tx-igate \
      --pos 39.73920 -104.99030 --tx-allow N0CALL-7

  # Safe dry-run of TX-iGate rules (logs IS->RF packets without keying radio):
  python3 kiss_igate.py /dev/ttyUSB2 --igate N0CALL-10 12345 --tx-igate --tx-dry-run \
      --pos 39.73920 -104.99030 --tx-allow N0CALL-7

  # Send one manual APRS packet via KISS TX and exit:
  python3 kiss_igate.py /dev/ttyUSB2 --send "N0CALL-1>APZ001,WIDE1-1:>HXZ KISS TX test"
"""

import argparse
import math
import queue
import re
import select
import socket
import sys
import threading
import time
import serial

KISS_FEND = 0xC0
KISS_FESC = 0xDB
KISS_TFEND = 0xDC
KISS_TFESC = 0xDD

# Matches apps/digi/src/logic.rs MAX_FRAME (148) minus 2-byte AX.25 FCS
MAX_DIGI_AX25_BYTES = 144


def ts() -> str:
    return time.strftime("%H:%M:%S")


def aprs_passcode(callsign: str) -> int:
    """Compute standard APRS-IS numeric passcode for a licensed callsign."""
    base = callsign.split("-")[0].upper().encode("ascii")
    h = 0x73E2
    for i in range(0, len(base), 2):
        h ^= base[i] << 8
        if i + 1 < len(base):
            h ^= base[i + 1]
    return h & 0x7FFF


def format_aprs_pos(lat: float, lon: float) -> str:
    """Format decimal degrees into APRS DDMM.mmN/DDDMM.mmW (with I overlay for iGate)."""
    lat_hem = "N" if lat >= 0 else "S"
    lon_hem = "E" if lon >= 0 else "W"
    alat, alon = abs(lat), abs(lon)
    lat_d, lat_m = int(alat), (alat - int(alat)) * 60.0
    lon_d, lon_m = int(alon), (alon - int(alon)) * 60.0
    return f"{lat_d:02d}{lat_m:05.2f}{lat_hem}I{lon_d:03d}{lon_m:05.2f}{lon_hem}&"


def kiss_escape(payload: bytes) -> bytes:
    out = bytearray()
    for b in payload:
        if b == KISS_FEND:
            out.extend((KISS_FESC, KISS_TFEND))
        elif b == KISS_FESC:
            out.extend((KISS_FESC, KISS_TFESC))
        else:
            out.append(b)
    return bytes(out)


def decode_ax25_addr(raw7: bytes) -> tuple[str, bool, bool]:
    call = "".join(chr(b >> 1) for b in raw7[:6]).strip()
    ctrl = raw7[6]
    ssid = (ctrl >> 1) & 0x0F
    h_bit = bool(ctrl & 0x80)
    last = bool(ctrl & 0x01)
    text = f"{call}-{ssid}" if ssid else call
    return text, h_bit, last


def ax25_to_tnc2(frame: bytes) -> tuple[str, str, list[str]] | None:
    """Convert raw AX.25 (without FCS) into (tnc2_str, src_call, path_list)."""
    if len(frame) < 16:
        return None
    dest, _, _ = decode_ax25_addr(frame[0:7])
    src, _, src_last = decode_ax25_addr(frame[7:14])
    path: list[str] = []
    pos = 14
    last = src_last
    while not last:
        if pos + 7 > len(frame):
            return None
        digi, h_bit, last = decode_ax25_addr(frame[pos:pos + 7])
        path.append(digi + ("*" if h_bit else ""))
        pos += 7
    if pos + 2 > len(frame):
        return None
    info = frame[pos + 2:].decode("latin-1", errors="replace").replace("\r", "").replace("\n", "")
    header = f"{src}>{dest}" + ("," + ",".join(path) if path else "")
    return f"{header}:{info}", src, path


def encode_ax25_addr(call_ssid: str, h_bit: bool = False, last: bool = False) -> bytes:
    parts = call_ssid.upper().strip().rstrip("*").split("-")
    call = parts[0].ljust(6)[:6]
    ssid = int(parts[1]) & 0x0F if len(parts) > 1 and parts[1].isdigit() else 0
    out = bytearray((ord(c) << 1) for c in call)
    ctrl = 0x60 | (ssid << 1) | (0x80 if h_bit else 0) | (1 if last else 0)
    out.append(ctrl)
    return bytes(out)


def tnc2_to_ax25(tnc2: str) -> bytes:
    """Encode TNC2 string 'SRC>DEST,PATH1,PATH2:INFO' into raw AX.25 (without FCS)."""
    if ":" not in tnc2 or ">" not in tnc2.split(":", 1)[0]:
        raise ValueError("Expected TNC2 format: SRC>DEST,WIDE1-1:INFO")
    head, info = tnc2.split(":", 1)
    src, rest = head.split(">", 1)
    addrs = [a.strip() for a in rest.split(",") if a.strip()]
    if not addrs:
        raise ValueError("Missing destination callsign")
    dest = addrs[0]
    digis = addrs[1:]
    out = bytearray()
    out.extend(encode_ax25_addr(dest, last=False))
    out.extend(encode_ax25_addr(src, last=(len(digis) == 0)))
    for idx, d in enumerate(digis):
        out.extend(encode_ax25_addr(d, h_bit=d.endswith("*"), last=(idx == len(digis) - 1)))
    out.extend((0x03, 0xF0))
    out.extend(info.encode("latin-1"))
    return bytes(out)


def send_kiss_cmd(ser: serial.Serial, cmd: int, payload: bytes, lock: threading.Lock | None = None) -> None:
    """Send a raw KISS command frame (0x00=DATA, 0x01=TXDELAY, 0x03=SLOTTIME, 0x04=TXTAIL, 0x06=SETHW)."""
    frame = bytes([KISS_FEND, cmd & 0xFF]) + kiss_escape(payload) + bytes([KISS_FEND])

    def _write() -> None:
        # 4 wake FEND pulses spaced 15 ms apart guarantee digi.app enters and holds
        # its tight 115200-baud UART capture loop even across LCD draws or FIFO polls.
        for _ in range(4):
            ser.write(bytes([KISS_FEND]))
            ser.flush()
            time.sleep(0.015)
        ser.write(frame)
        ser.flush()

    if lock is not None:
        with lock:
            _write()
    else:
        _write()


def send_raw_ax25(ser: serial.Serial, ax25: bytes, lock: threading.Lock | None = None) -> bytes:
    """Transmit a raw AX.25 frame (without FCS; digi.app appends CRC-16 FCS)."""
    if len(ax25) < 16 or len(ax25) > MAX_DIGI_AX25_BYTES:
        raise ValueError(f"Raw AX.25 length must be 16..{MAX_DIGI_AX25_BYTES} B (got {len(ax25)})")
    send_kiss_cmd(ser, 0x00, ax25, lock)
    return ax25


def send_kiss_packet(ser: serial.Serial, tnc2: str, lock: threading.Lock | None = None) -> bytes:
    ax25 = tnc2_to_ax25(tnc2)
    return send_raw_ax25(ser, ax25, lock)


class TcpKissServer:
    """Standard multi-client TCP KISS server (e.g. 127.0.0.1:8001 for Pat, YAAC, Xastir, APRSdroid).

    Broadcasts decoded RF AX.25 frames to all connected TCP KISS clients and forwards
    client KISS Data (0x00) and parameter frames (0x01/0x03/0x04/0x06) via callbacks.
    """

    def __init__(
        self,
        host: str,
        port: int,
        on_tx_frame,
        on_kiss_cmd=None,
        on_log=None,
        on_clients_changed=None,
    ):
        self.host = host
        self.port = int(port)
        self.on_tx_frame = on_tx_frame
        self.on_kiss_cmd = on_kiss_cmd
        self.on_log = on_log or (lambda lvl, msg: print(f"[{ts()}] [TCP-KISS {lvl}] {msg}"))
        self.on_clients_changed = on_clients_changed
        self.stop_ev = threading.Event()
        self.srv_sock: socket.socket | None = None
        self.clients: list[socket.socket] = []
        self.clients_lock = threading.Lock()

    def start(self) -> None:
        s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        s.bind((self.host, self.port))
        s.listen(8)
        s.settimeout(0.5)
        self.srv_sock = s
        self.stop_ev.clear()
        threading.Thread(target=self._accept_loop, name="tcp-kiss-accept", daemon=True).start()
        self.on_log("INFO", f"TCP KISS server listening on {self.host}:{self.port}")
        self._notify_count()

    def stop(self) -> None:
        self.stop_ev.set()
        if self.srv_sock is not None:
            try:
                self.srv_sock.close()
            except OSError:
                pass
            self.srv_sock = None
        with self.clients_lock:
            for c in list(self.clients):
                try:
                    c.close()
                except OSError:
                    pass
            self.clients.clear()
        self._notify_count()

    def client_count(self) -> int:
        with self.clients_lock:
            return len(self.clients)

    def _notify_count(self) -> None:
        if self.on_clients_changed is not None:
            self.on_clients_changed(self.client_count())

    def broadcast_ax25(self, ax25: bytes) -> None:
        """Broadcast a raw AX.25 frame (without FCS) as a KISS Data frame to all TCP clients."""
        if not ax25:
            return
        frame = bytes([KISS_FEND, 0x00]) + kiss_escape(ax25) + bytes([KISS_FEND])
        dead: list[socket.socket] = []
        with self.clients_lock:
            targets = list(self.clients)
        for c in targets:
            try:
                c.sendall(frame)
            except OSError:
                dead.append(c)
        if dead:
            with self.clients_lock:
                for c in dead:
                    if c in self.clients:
                        self.clients.remove(c)
                    try:
                        c.close()
                    except OSError:
                        pass
            self._notify_count()

    def _accept_loop(self) -> None:
        while not self.stop_ev.is_set() and self.srv_sock is not None:
            try:
                conn, addr = self.srv_sock.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            conn.settimeout(0.5)
            with self.clients_lock:
                self.clients.append(conn)
            self.on_log("INFO", f"TCP KISS client connected: {addr[0]}:{addr[1]}")
            self._notify_count()
            threading.Thread(
                target=self._client_loop, args=(conn, addr), name=f"tcp-kiss-{addr[1]}", daemon=True
            ).start()

    def _client_loop(self, conn: socket.socket, addr) -> None:
        in_frame = False
        in_esc = False
        buf = bytearray()
        try:
            while not self.stop_ev.is_set():
                try:
                    chunk = conn.recv(1024)
                except socket.timeout:
                    continue
                if not chunk:
                    break
                for b in chunk:
                    if b == KISS_FEND:
                        if in_frame and len(buf) >= 1:
                            cmd = buf[0] & 0x0F
                            payload = bytes(buf[1:])
                            if cmd == 0 and len(payload) >= 16:
                                self.on_tx_frame(payload)
                            elif cmd in (1, 3, 4, 6) and len(payload) >= 1 and self.on_kiss_cmd:
                                self.on_kiss_cmd(cmd, payload)
                        buf.clear()
                        in_frame = True
                        in_esc = False
                        continue
                    if not in_frame:
                        continue
                    if in_esc:
                        in_esc = False
                        buf.append(KISS_FEND if b == KISS_TFEND else KISS_FESC if b == KISS_TFESC else b)
                    elif b == KISS_FESC:
                        in_esc = True
                    else:
                        buf.append(b)
        except OSError:
            pass
        finally:
            with self.clients_lock:
                if conn in self.clients:
                    self.clients.remove(conn)
            try:
                conn.close()
            except OSError:
                pass
            self.on_log("INFO", f"TCP KISS client disconnected: {addr[0]}:{addr[1]}")
            self._notify_count()


_UNCOMP_RE = re.compile(
    r"(\d{2})(\d{2}\.\d{2})([NS])(.)(\d{3})(\d{2}\.\d{2})([EW])(.)"
)


def _decode_mice(dest: str, info: str) -> tuple[float, float, str] | None:
    """Decode APRS Mic-E position from destination field (6 chars) + info (` or ')."""
    dest = dest.split("-")[0].upper()
    if len(dest) < 6 or len(info) < 9:
        return None
    digits = []
    north = True
    lon_offset = 0
    west = False
    for idx, ch in enumerate(dest[:6]):
        o = ord(ch)
        if 48 <= o <= 57:
            d, bit = o - 48, 0
        elif 65 <= o <= 74:
            d, bit = o - 65, 1
        elif 80 <= o <= 89:
            d, bit = o - 80, 1
        elif ch in ("K", "L", "Z"):
            d, bit = 0, (1 if ch != "L" else 0)
        else:
            return None
        digits.append(d)
        if idx == 3:
            north = bool(bit)
        elif idx == 4:
            lon_offset = 100 if bit else 0
        elif idx == 5:
            west = bool(bit)
    lat_deg = digits[0] * 10 + digits[1]
    lat_min = digits[2] * 10 + digits[3] + (digits[4] * 10 + digits[5]) / 100.0
    lat = lat_deg + lat_min / 60.0
    if not north:
        lat = -lat

    d_byte = ord(info[1]) - 28
    m_byte = ord(info[2]) - 28
    h_byte = ord(info[3]) - 28
    lon_deg = d_byte + lon_offset
    if 180 <= lon_deg <= 189:
        lon_deg -= 80
    elif 190 <= lon_deg <= 199:
        lon_deg -= 190
    lon_min = m_byte - (60 if m_byte >= 60 else 0)
    lon = lon_deg + (lon_min + h_byte / 100.0) / 60.0
    if west:
        lon = -lon
    if not (-90.0 <= lat <= 90.0 and -180.0 <= lon <= 180.0):
        return None
    sym = info[8] + info[7] if len(info) >= 9 else "/-"
    return lat, lon, sym


def parse_aprs_position(tnc2: str) -> tuple[float, float, str] | None:
    """Extract (lat, lon, symbol) from uncompressed, compressed, Mic-E, or third-party APRS."""
    if ":" not in tnc2 or ">" not in tnc2.split(":", 1)[0]:
        return None
    head, info = tnc2.split(":", 1)
    # Unwrap third-party (`}`) packets to inspect inner payload
    if info.startswith("}") and ":" in info[1:]:
        return parse_aprs_position(info[1:])
    if not info:
        return None
    dest = head.split(">", 1)[1].split(",", 1)[0].strip()

    # 1. Mic-E (` or ')
    if info[0] in ("`", "'"):
        return _decode_mice(dest, info)

    # 2. Uncompressed (!, =, /, @, or Object ;)
    m = _UNCOMP_RE.search(info[:48])
    if m:
        lat = int(m.group(1)) + float(m.group(2)) / 60.0
        if m.group(3) == "S":
            lat = -lat
        lon = int(m.group(5)) + float(m.group(6)) / 60.0
        if m.group(7) == "W":
            lon = -lon
        if -90.0 <= lat <= 90.0 and -180.0 <= lon <= 180.0:
            return lat, lon, m.group(4) + m.group(8)

    # 3. Compressed Base91 (!/yyyyxxxx$...)
    pos = info[1:] if info[0] in ("!", "=") else (info[8:] if info[0] in ("/", "@") and len(info) > 8 else "")
    if len(pos) >= 10 and pos[0] in ("/", "\\") or (len(pos) >= 10 and pos[0].isalnum()):
        try:
            y_chars, x_chars = pos[1:5], pos[5:9]
            if all(33 <= ord(c) <= 124 for c in y_chars + x_chars):
                y = sum((ord(c) - 33) * (91 ** (3 - i)) for i, c in enumerate(y_chars))
                x = sum((ord(c) - 33) * (91 ** (3 - i)) for i, c in enumerate(x_chars))
                lat = 90.0 - y / 380926.0
                lon = -180.0 + x / 190463.0
                if -90.0 <= lat <= 90.0 and -180.0 <= lon <= 180.0:
                    return lat, lon, pos[0] + pos[9]
        except Exception:
            pass
    return None


def haversine_km_bearing(lat1: float, lon1: float, lat2: float, lon2: float) -> tuple[float, float]:
    """Return (distance_km, bearing_deg) from (lat1, lon1) to (lat2, lon2)."""
    r = 6371.0
    p1, p2 = math.radians(lat1), math.radians(lat2)
    dp = math.radians(lat2 - lat1)
    dl = math.radians(lon2 - lon1)
    a = math.sin(dp / 2) ** 2 + math.cos(p1) * math.cos(p2) * math.sin(dl / 2) ** 2
    km = 2 * r * math.asin(min(1.0, math.sqrt(a)))
    y = math.sin(dl) * math.cos(p2)
    x = math.cos(p1) * math.sin(p2) - math.sin(p1) * math.cos(p2) * math.cos(dl)
    brg = (math.degrees(math.atan2(y, x)) + 360.0) % 360.0
    return km, brg


def parse_is_message(line: str) -> tuple[str, str, str, str, str] | None:
    """If an APRS-IS TNC2 line is an APRS message, return (src, dest, path, addressee, info)."""
    if not line or line.startswith("#") or ":" not in line:
        return None
    head, info = line.split(":", 1)
    if ">" not in head:
        return None
    if not info.startswith(":") or len(info) < 11 or info[10] != ":":
        return None
    src, rest = head.split(">", 1)
    parts = rest.split(",", 1)
    dest = parts[0].strip()
    path = parts[1].strip() if len(parts) > 1 else ""
    addressee = info[1:10].strip().upper()
    msg_body = info[11:]
    # Skip telemetry metadata & bulletins (avoid RF spam)
    if addressee.startswith(("BLN", "NWS", "SKY")):
        return None
    if msg_body.startswith(("PARM.", "UNIT.", "EQNS.", "BITS.")):
        return None
    return src.strip().upper(), dest.strip().upper(), path.upper(), addressee, info


def build_third_party_rf(igate_call: str, rf_path: str, src: str, dest: str, info: str) -> str:
    """Wrap an APRS-IS packet in official APRS 1.0.1 third-party (`}`) RF format."""
    rf_head = f"{igate_call}>APZ001" + (f",{rf_path}" if rf_path else "")
    prefix = f"}}{src}>{dest},TCPIP,{igate_call}*:"
    # Ensure total AX.25 payload fits within digi.app's 144-byte buffer
    tnc2 = f"{rf_head}:{prefix}{info}"
    encoded_len = len(tnc2_to_ax25(tnc2))
    if encoded_len > MAX_DIGI_AX25_BYTES:
        over = encoded_len - MAX_DIGI_AX25_BYTES
        tnc2 = f"{rf_head}:{prefix}{info[:-over]}"
    return tnc2


class Gateway:
    def __init__(self, ser: serial.Serial, args: argparse.Namespace):
        self.ser = ser
        self.ser_lock = threading.Lock()
        self.args = args
        self.stop_ev = threading.Event()

        self.igate_call = args.igate[0].upper() if args.igate else ""
        self.igate_pass = args.igate[1] if args.igate else ""
        self.tx_allow = {
            c.strip().upper()
            for c in (args.tx_allow.split(",") if args.tx_allow else [])
            if c.strip()
        }

        self.sock: socket.socket | None = None
        self.sock_lock = threading.Lock()
        self.tx_queue: queue.Queue[tuple[str, bytes, str]] = queue.Queue(maxsize=48)
        self.tcp_kiss: TcpKissServer | None = None

        self.heard_rf: dict[str, tuple[float, int]] = {}  # call -> (timestamp, hops)
        self.heard_lock = threading.Lock()
        self.tx_dedup: dict[str, float] = {}  # key -> timestamp
        self.tx_times: list[float] = []  # rolling window for burst protection

        self.stats = {"rf_rx": 0, "is_gated": 0, "is_rx": 0, "rf_tx": 0, "rf_tx_skip": 0}

    def record_heard(self, src: str, path: list[str]) -> None:
        hops = sum(1 for p in path if p.endswith("*"))
        now = time.time()
        src_u = src.upper()
        with self.heard_lock:
            self.heard_rf[src_u] = (now, hops)
            # Prune expired entries
            ttl = self.args.heard_ttl * 60.0
            expired = [k for k, (t, _) in self.heard_rf.items() if now - t > ttl]
            for k in expired:
                del self.heard_rf[k]

    def is_locally_heard(self, addressee: str) -> bool:
        addr_u = addressee.upper()
        if addr_u in self.tx_allow or addr_u.split("-")[0] in self.tx_allow:
            return True
        now = time.time()
        ttl = self.args.heard_ttl * 60.0
        with self.heard_lock:
            rec = self.heard_rf.get(addr_u)
            if rec is not None and (now - rec[0]) <= ttl and rec[1] <= self.args.max_hops:
                return True
        return False

    def build_is_filter(self) -> str:
        if self.args.filter:
            return self.args.filter
        if self.args.pos:
            lat, lon = self.args.pos
            return f"t/m r/{lat:.4f}/{lon:.4f}/{self.args.radius}"
        return "t/m"

    def connect_aprs_is(self) -> bool:
        self.close_aprs_is()
        try:
            s = socket.create_connection((self.args.server, self.args.aprs_port), timeout=10)
            s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            s.settimeout(2.0)
            try:
                banner = s.recv(512).decode("latin-1", "replace").strip()
                if banner:
                    print(f"[{ts()}] [APRS-IS] {banner}")
            except socket.timeout:
                pass

            filt = self.build_is_filter() if self.args.tx_igate else ""
            login = f"user {self.igate_call} pass {self.igate_pass} vers HXZ-Gateway 2.0"
            if filt:
                login += f" filter {filt}"
            s.sendall((login + "\r\n").encode("ascii"))
            try:
                resp = s.recv(512).decode("latin-1", "replace").strip()
                if resp:
                    print(f"[{ts()}] [APRS-IS] {resp}")
            except socket.timeout:
                pass
            s.settimeout(1.0)
            with self.sock_lock:
                self.sock = s
            return True
        except OSError as exc:
            print(f"[{ts()}] [APRS-IS] connect failed: {exc}")
            return False

    def close_aprs_is(self) -> None:
        with self.sock_lock:
            if self.sock is not None:
                try:
                    self.sock.close()
                except OSError:
                    pass
                self.sock = None

    def send_aprs_is_line(self, line: str) -> bool:
        with self.sock_lock:
            if self.sock is None:
                return False
            try:
                self.sock.sendall((line + "\r\n").encode("latin-1"))
                return True
            except OSError as exc:
                print(f"[{ts()}] [APRS-IS] write error: {exc}")
                try:
                    self.sock.close()
                except OSError:
                    pass
                self.sock = None
                return False

    def gate_rf_to_is(self, tnc2: str) -> None:
        head, info = tnc2.split(":", 1)
        upper_head = head.upper()
        if any(tag in upper_head for tag in (",TCPIP", ",NOGATE", ",RFONLY")):
            return
        line = f"{head},qAR,{self.igate_call}:{info}"
        if self.send_aprs_is_line(line):
            self.stats["is_gated"] += 1
            print(f"[{ts()}] RF->IS : {line}")

    def maybe_gate_is_to_rf(self, line: str) -> None:
        parsed = parse_is_message(line)
        if parsed is None:
            return
        src, dest, path, addressee, info = parsed
        if src == self.igate_call:
            return
        if any(tag in path for tag in ("NOGATE", "RFONLY", f",{self.igate_call}")):
            return
        if not self.is_locally_heard(addressee):
            return

        # 30-second duplicate suppression
        now = time.time()
        dedup_key = f"{src}>{addressee}:{info}"
        self.tx_dedup = {k: t for k, t in self.tx_dedup.items() if now - t < 30.0}
        if dedup_key in self.tx_dedup:
            self.stats["rf_tx_skip"] += 1
            return
        self.tx_dedup[dedup_key] = now

        rf_tnc2 = build_third_party_rf(self.igate_call, self.args.rf_path, src, dest, info)
        ax25 = tnc2_to_ax25(rf_tnc2)
        try:
            self.tx_queue.put_nowait((f"IS->RF ({addressee})", ax25, rf_tnc2))
        except queue.Full:
            self.stats["rf_tx_skip"] += 1
            print(f"[{ts()}] [WARN] TX queue full, dropped IS->RF packet for {addressee}")

    def _on_tcp_tx_frame(self, ax25: bytes) -> None:
        if len(ax25) > MAX_DIGI_AX25_BYTES:
            print(f"[{ts()}] [TCP-KISS WARN] Dropped oversized frame ({len(ax25)} > {MAX_DIGI_AX25_BYTES} B)")
            return
        dec = ax25_to_tnc2(ax25)
        label = dec[0] if dec else f"<RAW AX.25 {len(ax25)} B>"
        try:
            self.tx_queue.put_nowait(("TCP TX", ax25, label))
        except queue.Full:
            self.stats["rf_tx_skip"] += 1
            print(f"[{ts()}] [TCP-KISS WARN] TX queue full, dropped frame")

    def _on_tcp_kiss_cmd(self, cmd: int, payload: bytes) -> None:
        try:
            send_kiss_cmd(self.ser, cmd, payload, self.ser_lock)
            print(f"[{ts()}] [TCP-KISS] Forwarded KISS cmd 0x{cmd:02X} ({payload.hex()})")
        except Exception as exc:
            print(f"[{ts()}] [TCP-KISS ERR] {exc}")

    def serial_rx_loop(self) -> None:
        in_frame = False
        in_esc = False
        buf = bytearray()
        while not self.stop_ev.is_set():
            try:
                chunk = self.ser.read(256)
            except serial.SerialException as exc:
                print(f"[{ts()}] [SERIAL] read error: {exc}")
                self.stop_ev.set()
                return
            if not chunk:
                continue
            for b in chunk:
                if b == KISS_FEND:
                    if in_frame and len(buf) >= 17 and (buf[0] & 0x0F) == 0:
                        raw = bytes(buf[1:])
                        if self.tcp_kiss is not None:
                            self.tcp_kiss.broadcast_ax25(raw)
                        res = ax25_to_tnc2(raw)
                        if res is not None:
                            tnc2, src, path = res
                            self.stats["rf_rx"] += 1
                            self.record_heard(src, path)
                            print(f"[{ts()}] RF RX  : {tnc2}")
                            if self.igate_call:
                                self.gate_rf_to_is(tnc2)
                    buf.clear()
                    in_frame = True
                    in_esc = False
                    continue
                if not in_frame:
                    continue
                if in_esc:
                    in_esc = False
                    buf.append(KISS_FEND if b == KISS_TFEND else KISS_FESC if b == KISS_TFESC else b)
                elif b == KISS_FESC:
                    in_esc = True
                else:
                    buf.append(b)

    def aprs_is_loop(self) -> None:
        leftover = ""
        last_beacon = 0.0
        beacon_interval = self.args.is_beacon_min * 60.0
        while not self.stop_ev.is_set():
            if self.sock is None:
                if not self.connect_aprs_is():
                    self.stop_ev.wait(10.0)
                    continue
                leftover = ""

            # Send periodic APRS-IS iGate position beacon if --pos is configured
            now = time.time()
            if self.args.pos and beacon_interval > 0 and (now - last_beacon) >= beacon_interval:
                lat, lon = self.args.pos
                mode = "RX/TX" if self.args.tx_igate else "RX"
                pos_pkt = f"{self.igate_call}>APZ001,TCPIP*:!{format_aprs_pos(lat, lon)}HXZ {mode} iGate"
                if self.send_aprs_is_line(pos_pkt):
                    last_beacon = now
                    print(f"[{ts()}] IS BCN : {pos_pkt}")

            with self.sock_lock:
                s = self.sock
            if s is None:
                continue
            try:
                data = s.recv(2048)
                if not data:
                    print(f"[{ts()}] [APRS-IS] disconnected, reconnecting...")
                    self.close_aprs_is()
                    self.stop_ev.wait(5.0)
                    continue
                leftover += data.decode("latin-1", errors="replace")
                while "\n" in leftover:
                    raw_line, leftover = leftover.split("\n", 1)
                    line = raw_line.strip("\r")
                    if not line or line.startswith("#"):
                        continue
                    self.stats["is_rx"] += 1
                    if self.args.tx_igate:
                        self.maybe_gate_is_to_rf(line)
            except socket.timeout:
                continue
            except OSError as exc:
                print(f"[{ts()}] [APRS-IS] read error ({exc}), reconnecting...")
                self.close_aprs_is()
                self.stop_ev.wait(5.0)

    def serial_tx_loop(self) -> None:
        last_tx = 0.0
        while not self.stop_ev.is_set():
            try:
                tag, ax25, label = self.tx_queue.get(timeout=0.25)
            except queue.Empty:
                continue

            now = time.time()
            # Rolling 5-minute burst protection for automated IS->RF gating
            self.tx_times = [t for t in self.tx_times if now - t < 300.0]
            if tag.startswith("IS->RF") and len(self.tx_times) >= self.args.max_tx_5min:
                self.stats["rf_tx_skip"] += 1
                print(f"[{ts()}] [RATE] 5-min TX limit ({self.args.max_tx_5min}) reached; skipped {label}")
                continue

            # Inter-packet cooldown for channel courtesy + radio PA cooling
            cd = self.args.tx_cooldown if tag.startswith("IS->RF") else 0.5
            wait_s = cd - (now - last_tx)
            if wait_s > 0:
                self.stop_ev.wait(wait_s)
                if self.stop_ev.is_set():
                    return

            if self.args.tx_dry_run and tag.startswith("IS->RF"):
                print(f"[{ts()}] DRYRUN : {tag} -> {label}")
                last_tx = time.time()
                continue

            try:
                send_raw_ax25(self.ser, ax25, self.ser_lock)
                last_tx = time.time()
                self.tx_times.append(last_tx)
                self.stats["rf_tx"] += 1
                print(f"[{ts()}] {tag:7s}: ({len(ax25)} B) {label}")
            except Exception as exc:
                print(f"[{ts()}] [TX ERR] {exc}")

    def handle_console_line(self, line: str) -> None:
        cmd = line.strip()
        if not cmd:
            return
        if cmd in ("/quit", "/exit", "quit"):
            self.stop_ev.set()
        elif cmd == "/status":
            with self.heard_lock:
                n_heard = len(self.heard_rf)
            print(
                f"[{ts()}] STATUS | RF_RX={self.stats['rf_rx']} RF->IS={self.stats['is_gated']} "
                f"IS_RX={self.stats['is_rx']} RF_TX={self.stats['rf_tx']} "
                f"SKIP={self.stats['rf_tx_skip']} HEARD={n_heard} Q={self.tx_queue.qsize()}"
            )
        elif cmd == "/heard":
            now = time.time()
            with self.heard_lock:
                items = sorted(self.heard_rf.items(), key=lambda kv: kv[1][0], reverse=True)
            if not items:
                print(f"[{ts()}] HEARD  | (none yet)")
            else:
                for call, (t, hops) in items:
                    age = int(now - t)
                    print(f"[{ts()}] HEARD  | {call:10s} hops={hops} age={age}s")
        elif cmd.startswith("/tx "):
            pkt = cmd[4:].strip()
            try:
                ax25 = tnc2_to_ax25(pkt)  # Validate syntax immediately
                self.tx_queue.put_nowait(("MANUAL", ax25, pkt))
            except Exception as exc:
                print(f"[{ts()}] [ERR] {exc}")
        else:
            print("Commands: /status | /heard | /tx SRC>APZ001,WIDE1-1:>text | /quit")

    def run(self) -> None:
        threads = [
            threading.Thread(target=self.serial_rx_loop, name="serial-rx", daemon=True),
            threading.Thread(target=self.serial_tx_loop, name="serial-tx", daemon=True),
        ]
        if self.igate_call:
            threads.append(threading.Thread(target=self.aprs_is_loop, name="aprs-is", daemon=True))
        for t in threads:
            t.start()

        if self.args.kiss_port > 0:
            self.tcp_kiss = TcpKissServer(
                self.args.kiss_host,
                self.args.kiss_port,
                on_tx_frame=self._on_tcp_tx_frame,
                on_kiss_cmd=self._on_tcp_kiss_cmd,
            )
            self.tcp_kiss.start()

        mode = (
            "RX+TX iGate (DRY-RUN TX)" if (self.igate_call and self.args.tx_igate and self.args.tx_dry_run)
            else "RX+TX iGate" if (self.igate_call and self.args.tx_igate)
            else "RX-only iGate" if self.igate_call
            else "KISS Monitor"
        )
        print(f"HXZ Gateway running [{mode}] on {self.args.port} @ {self.args.baud} baud")
        if self.igate_call:
            print(f"  Callsign : {self.igate_call} | Server: {self.args.server}:{self.args.aprs_port}")
            if self.args.tx_igate:
                print(f"  TX Filter: {self.build_is_filter()} | RF Path: {self.args.rf_path}")
                print(f"  TX Guard : cooldown={self.args.tx_cooldown}s, max={self.args.max_tx_5min}/5min, "
                      f"heard_ttl={self.args.heard_ttl}m, max_hops={self.args.max_hops}")
                if self.tx_allow:
                    print(f"  TX Allow : {', '.join(sorted(self.tx_allow))}")
        print("Type /status, /heard, /tx SRC>APZ001,WIDE1-1:>msg, or /quit (Ctrl+C to stop).")

        interactive = sys.stdin.isatty()
        try:
            while not self.stop_ev.is_set():
                if interactive:
                    r, _, _ = select.select([sys.stdin], [], [], 0.5)
                    if r:
                        line = sys.stdin.readline()
                        if not line:
                            break
                        self.handle_console_line(line)
                else:
                    self.stop_ev.wait(0.5)
        except KeyboardInterrupt:
            print("\nStopping...")
        finally:
            self.stop_ev.set()
            if self.tcp_kiss is not None:
                self.tcp_kiss.stop()
            self.close_aprs_is()


def main() -> None:
    p = argparse.ArgumentParser(description="HXZ UV-5RM KISS Serial Monitor & RX/TX APRS-IS Gateway")
    p.add_argument("port", nargs="?", help="Serial port connected to UV-5RM (e.g., /dev/ttyUSB2)")
    p.add_argument("--gui", action="store_true", help="Launch the PyQt6 HXZ Gateway GUI")
    p.add_argument("--baud", type=int, default=115200, help="Serial baud rate (default: 115200)")
    p.add_argument("--send", help="Send one TNC2 APRS frame via KISS TX and exit")
    p.add_argument("--calc-passcode", metavar="CALL", help="Print APRS-IS passcode for CALL and exit")
    p.add_argument("--kiss-port", type=int, default=8001,
                   help="TCP KISS server port for Pat/YAAC/Xastir/APRSdroid (0=disable, default: 8001)")
    p.add_argument("--kiss-host", default="127.0.0.1",
                   help="TCP KISS bind address (default: 127.0.0.1; use 0.0.0.0 for LAN)")

    ig = p.add_argument_group("APRS-IS Gateway Options")
    ig.add_argument("--igate", nargs=2, metavar=("CALL", "PASSCODE"),
                    help="Connect to APRS-IS (RX-only unless --tx-igate is also given)")
    ig.add_argument("--tx-igate", action="store_true",
                    help="Enable bidirectional IS->RF TX iGate for messages to heard stations")
    ig.add_argument("--tx-dry-run", action="store_true",
                    help="Log IS->RF packets without keying the radio (test filter/rules safely)")
    ig.add_argument("--tx-allow", default="",
                    help="Comma-separated callsigns always allowed for IS->RF messages (e.g. N0CALL-7)")
    ig.add_argument("--pos", nargs=2, type=float, metavar=("LAT", "LON"),
                    help="Station coordinates for APRS-IS range filter & iGate beacon")
    ig.add_argument("--radius", type=int, default=50, help="APRS-IS filter radius in km (default: 50)")
    ig.add_argument("--filter", default="", help="Override raw APRS-IS filter string")
    ig.add_argument("--rf-path", default="WIDE1-1", help="RF digi path for TX-gated frames (default: WIDE1-1)")
    ig.add_argument("--heard-ttl", type=int, default=60, help="Minutes a heard RF station stays eligible (default: 60)")
    ig.add_argument("--max-hops", type=int, default=1, help="Max RF digi hops for TX-iGate eligibility (default: 1)")
    ig.add_argument("--tx-cooldown", type=float, default=8.0, help="Min seconds between RF TX packets (default: 8)")
    ig.add_argument("--max-tx-5min", type=int, default=12, help="Max RF TX packets per 5 minutes (default: 12)")
    ig.add_argument("--is-beacon-min", type=int, default=20, help="Minutes between APRS-IS iGate beacons (0=off)")
    ig.add_argument("--server", default="noam.aprs2.net", help="APRS-IS server host (default: noam.aprs2.net)")
    ig.add_argument("--aprs-port", type=int, default=14580, help="APRS-IS server port")

    args = p.parse_args()

    if args.gui or (len(sys.argv) == 1):
        from hxz_gateway_gui import launch_gui
        launch_gui(args.port)
        return

    if args.calc_passcode:
        print(f"APRS-IS passcode for {args.calc_passcode.upper()}: {aprs_passcode(args.calc_passcode)}")
        return
    if not args.port:
        p.error("serial port is required (e.g., /dev/ttyUSB2)")
    if args.tx_igate and not args.igate:
        p.error("--tx-igate requires --igate CALL PASSCODE")

    ser = serial.Serial(args.port, args.baud, timeout=0.05)
    try:
        if args.send:
            ax25 = send_kiss_packet(ser, args.send)
            print(f"[{ts()}] KISS TX ({len(ax25)} B): {args.send}")
            return
        Gateway(ser, args).run()
    finally:
        ser.close()


if __name__ == "__main__":
    main()
