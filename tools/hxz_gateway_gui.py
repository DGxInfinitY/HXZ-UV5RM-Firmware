#!/usr/bin/env python3
"""HXZ Tactical APRS Gateway & Raw AX.25 GUI (PyQt6).

Polished desktop console for your UV-5RM running HXZ Firmware `APRS DIGI`:
  - Live color-coded Traffic Console (RF RX, RF->IS, IS->RF, Manual TX, Raw AX.25 hex)
  - Passed-Traffic Tactical Map (ONLY stations heard/gated through your station —
    dark-inverted OpenStreetMap tile underlay with offline radar-ring fallback,
    mouse pan/zoom, Mic-E + compressed + uncompressed position decoding, station trails)
  - Serial Timing & Live Radio Control (standard KISS TXDelay/SlotTime/TXTail +
    HXZ SETHARDWARE commands for Digi Mode, TX Power, AFSK Gain, Freq, RX Modem)
  - Raw AX.25 Hex Composer & TNC2 Packet Sender
  - Bidirectional RX + TX APRS-IS iGate with dry-run mode & channel/PA guardrails
  - Persistent settings in ~/.config/hxz_gateway.json

Launch directly:
  python3 hxz_gateway_gui.py
or via kiss_igate.py with no arguments:
  python3 kiss_igate.py
"""

from __future__ import annotations

import json
import math
import os
import queue
import socket
import sys
import threading
import time
import urllib.request
from dataclasses import dataclass, field

import serial
import serial.tools.list_ports

from PyQt6.QtCore import Qt, QObject, QPointF, QRectF, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QImage, QPainter, QPainterPath, QPen, QBrush
from PyQt6.QtWidgets import (
    QApplication,
    QCheckBox,
    QComboBox,
    QDoubleSpinBox,
    QFileDialog,
    QFormLayout,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMessageBox,
    QPlainTextEdit,
    QPushButton,
    QSpinBox,
    QSplitter,
    QTabWidget,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
    QWidget,
)

# Ensure sibling kiss_igate.py is importable regardless of cwd
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import kiss_igate as ki  # noqa: E402

CONFIG_PATH = os.path.expanduser("~/.config/hxz_gateway.json")
TILE_CACHE_DIR = os.path.expanduser("~/.cache/hxz_map_tiles")

DEFAULT_CONFIG = {
    "port": "/dev/ttyUSB2",
    "baud": 115200,
    "callsign": "N0CALL-10",
    "passcode": "",
    "server": "noam.aprs2.net",
    "aprs_port": 14580,
    "enable_is": False,
    "tx_igate": False,
    "tx_dry_run": True,
    "tx_allow": "",
    "lat": 0.0,
    "lon": 0.0,
    "radius": 50,
    "custom_filter": "",
    "rf_path": "WIDE1-1",
    "heard_ttl": 60,
    "max_hops": 1,
    "tx_cooldown": 8.0,
    "max_tx_5min": 12,
    "is_beacon_min": 20,
    # Serial KISS timing & live radio settings
    "kiss_txdelay_ms": 250,
    "kiss_slottime_ms": 20,
    "kiss_txtail_ms": 30,
    "radio_digi_mode": 1,
    "radio_power": 2,
    "radio_tone_gain": 56,
    "radio_freq_idx": 0,
    "radio_rx_modem": 0,
    "map_tiles": True,
    "tcp_kiss_en": True,
    "tcp_kiss_host": "127.0.0.1",
    "tcp_kiss_port": 8001,
}

HXZ_STYLESHEET = """
QMainWindow, QWidget {
    background-color: #0e1014;
    color: #e6e9ef;
    font-family: 'Inter', 'Segoe UI', 'Ubuntu', sans-serif;
    font-size: 12px;
}
QTabWidget::pane {
    border: 1px solid #262b35;
    background: #12151b;
    border-radius: 6px;
}
QTabBar::tab {
    background: #171b22;
    color: #9aa4b2;
    padding: 7px 16px;
    margin-right: 3px;
    border-top-left-radius: 5px;
    border-top-right-radius: 5px;
    border: 1px solid #242933;
    border-bottom: none;
    font-weight: 600;
}
QTabBar::tab:selected {
    background: #212631;
    color: #f5a623;
    border-color: #f5a623;
}
QGroupBox {
    border: 1px solid #262c38;
    border-radius: 6px;
    margin-top: 10px;
    padding-top: 10px;
    font-weight: 600;
    color: #f5a623;
}
QGroupBox::title {
    subcontrol-origin: margin;
    left: 10px;
    padding: 0 5px;
}
QLineEdit, QComboBox, QSpinBox, QDoubleSpinBox, QPlainTextEdit {
    background-color: #0b0d11;
    color: #f0f4f8;
    border: 1px solid #2d3442;
    border-radius: 4px;
    padding: 4px 7px;
    selection-background-color: #b87312;
}
QLineEdit:focus, QComboBox:focus, QSpinBox:focus, QDoubleSpinBox:focus {
    border: 1px solid #f5a623;
}
QPushButton {
    background-color: #1f2530;
    color: #e6e9ef;
    border: 1px solid #353e4e;
    border-radius: 5px;
    padding: 6px 12px;
    font-weight: 600;
}
QPushButton:hover {
    background-color: #293140;
    border-color: #f5a623;
}
QPushButton:pressed {
    background-color: #161a22;
}
QPushButton#primaryBtn {
    background-color: #c77c10;
    color: #0b0d11;
    border: 1px solid #f5a623;
}
QPushButton#primaryBtn:hover {
    background-color: #f5a623;
}
QPushButton#dangerBtn {
    background-color: #7f1d1d;
    color: #fee2e2;
    border: 1px solid #dc2626;
}
QPushButton#dangerBtn:hover {
    background-color: #991b1b;
}
QTableWidget {
    background-color: #0b0d11;
    alternate-background-color: #11151c;
    gridline-color: #222834;
    border: 1px solid #262c38;
    border-radius: 4px;
}
QHeaderView::section {
    background-color: #191e27;
    color: #f5a623;
    padding: 5px;
    border: none;
    border-right: 1px solid #262c38;
    font-weight: 600;
}
QCheckBox {
    spacing: 6px;
}
QCheckBox::indicator {
    width: 15px;
    height: 15px;
    border-radius: 3px;
    border: 1px solid #485266;
    background: #0b0d11;
}
QCheckBox::indicator:checked {
    background: #f5a623;
    border-color: #f5a623;
}
"""


@dataclass
class StationRecord:
    call: str
    lat: float | None = None
    lon: float | None = None
    symbol: str = "/-"
    direction: str = "RF RX"  # RF RX, RF->IS, IS->RF, TX
    hops: int = 0
    count: int = 0
    last_ts: float = field(default_factory=time.time)
    last_path: str = ""
    last_packet: str = ""
    trail: list[tuple[float, float]] = field(default_factory=list)


class EngineSignals(QObject):
    packet = pyqtSignal(str, str, str, object)  # kind, text, raw_hex, station_meta
    status_changed = pyqtSignal(dict)
    station_updated = pyqtSignal(object)  # StationRecord
    log_msg = pyqtSignal(str, str)  # level, message


class GatewayEngine:
    """Thread-safe serial KISS + optional bidirectional APRS-IS engine for the GUI."""

    def __init__(self, signals: EngineSignals):
        self.sig = signals
        self.cfg: dict = dict(DEFAULT_CONFIG)
        self.ser: serial.Serial | None = None
        self.ser_lock = threading.Lock()
        self.sock: socket.socket | None = None
        self.sock_lock = threading.Lock()
        self.stop_ev = threading.Event()
        self.running = False
        self.is_connected = False
        self.tcp_kiss: ki.TcpKissServer | None = None
        self.tcp_clients = 0

        self.tx_queue: queue.Queue[tuple[str, bytes, str]] = queue.Queue(maxsize=48)
        self.heard_rf: dict[str, tuple[float, int]] = {}
        self.stations: dict[str, StationRecord] = {}
        self.lock = threading.Lock()
        self.tx_dedup: dict[str, float] = {}
        self.tx_times: list[float] = []
        self.stats = {"rf_rx": 0, "is_gated": 0, "is_rx": 0, "rf_tx": 0, "skip": 0}

    def update_config(self, cfg: dict) -> None:
        self.cfg = dict(cfg)

    def start(self, cfg: dict) -> None:
        self.stop()
        self.cfg = dict(cfg)
        stop_ev = threading.Event()
        self.stop_ev = stop_ev
        self.stats = {"rf_rx": 0, "is_gated": 0, "is_rx": 0, "rf_tx": 0, "skip": 0}
        self.ser = serial.Serial(self.cfg["port"], int(self.cfg["baud"]), timeout=0.05)
        self.running = True
        self._emit_status()

        threading.Thread(target=self._serial_rx_loop, args=(stop_ev,), name="gui-ser-rx", daemon=True).start()
        threading.Thread(target=self._serial_tx_loop, args=(stop_ev,), name="gui-ser-tx", daemon=True).start()
        if self.cfg.get("enable_is") and self.cfg.get("callsign") and self.cfg.get("passcode"):
            threading.Thread(target=self._aprs_is_loop, args=(stop_ev,), name="gui-aprs-is", daemon=True).start()

        if self.cfg.get("tcp_kiss_en") and int(self.cfg.get("tcp_kiss_port", 0)) > 0:
            try:
                srv = ki.TcpKissServer(
                    self.cfg.get("tcp_kiss_host", "127.0.0.1"),
                    int(self.cfg.get("tcp_kiss_port", 8001)),
                    on_tx_frame=self._on_tcp_tx_frame,
                    on_kiss_cmd=self._on_tcp_kiss_cmd,
                    on_log=lambda lvl, msg: self.sig.log_msg.emit(lvl, f"[TCP-KISS] {msg}"),
                    on_clients_changed=self._on_tcp_clients,
                )
                srv.start()
                self.tcp_kiss = srv
            except OSError as exc:
                self.sig.log_msg.emit("WARN", f"TCP KISS server failed to bind: {exc}")

        self.sig.log_msg.emit("INFO", f"Connected to {self.cfg['port']} @ {self.cfg['baud']} baud")
        self._emit_status()

    def stop(self) -> None:
        self.stop_ev.set()
        self.running = False
        if self.tcp_kiss is not None:
            self.tcp_kiss.stop()
            self.tcp_kiss = None
        self.tcp_clients = 0
        self._close_is()
        with self.ser_lock:
            if self.ser is not None:
                try:
                    self.ser.close()
                except Exception:
                    pass
                self.ser = None
        while not self.tx_queue.empty():
            try:
                self.tx_queue.get_nowait()
            except queue.Empty:
                break
        self._emit_status()

    def _on_tcp_clients(self, count: int) -> None:
        self.tcp_clients = count
        self._emit_status()

    def _on_tcp_tx_frame(self, ax25: bytes) -> None:
        if len(ax25) > ki.MAX_DIGI_AX25_BYTES:
            self.sig.log_msg.emit("WARN", f"[TCP-KISS] Dropped oversized frame ({len(ax25)} B)")
            return
        dec = ki.ax25_to_tnc2(ax25)
        label = dec[0] if dec else f"<RAW AX.25 {len(ax25)} B>"
        try:
            self.tx_queue.put_nowait(("TCP TX", ax25, label))
        except queue.Full:
            self.stats["skip"] += 1
            self.sig.log_msg.emit("WARN", "[TCP-KISS] TX queue full, dropped frame")
            self._emit_status()

    def _on_tcp_kiss_cmd(self, cmd: int, payload: bytes) -> None:
        if not self.running or self.ser is None:
            return
        try:
            ki.send_kiss_cmd(self.ser, cmd, payload, self.ser_lock)
            self.sig.log_msg.emit("INFO", f"[TCP-KISS] Forwarded cmd 0x{cmd:02X} ({payload.hex()})")
        except Exception as exc:
            self.sig.log_msg.emit("ERROR", f"[TCP-KISS] cmd failed: {exc}")

    def _emit_status(self) -> None:
        self.sig.status_changed.emit({
            "serial": self.running and self.ser is not None,
            "aprs_is": self.is_connected,
            "tcp_on": self.tcp_kiss is not None,
            "tcp_port": int(self.cfg.get("tcp_kiss_port", 8001)),
            "tcp_clients": self.tcp_clients,
            **self.stats,
        })

    def enqueue_tnc2(self, tag: str, tnc2: str) -> None:
        ax25 = ki.tnc2_to_ax25(tnc2)
        if len(ax25) > ki.MAX_DIGI_AX25_BYTES:
            raise ValueError(f"Frame too large ({len(ax25)} > {ki.MAX_DIGI_AX25_BYTES} B)")
        self.tx_queue.put_nowait((tag, ax25, tnc2))

    def enqueue_raw_ax25(self, raw: bytes) -> None:
        if len(raw) < 16 or len(raw) > ki.MAX_DIGI_AX25_BYTES:
            raise ValueError(f"Raw AX.25 must be 16..{ki.MAX_DIGI_AX25_BYTES} bytes (got {len(raw)})")
        decoded = ki.ax25_to_tnc2(raw)
        label = decoded[0] if decoded else f"<RAW AX.25 {len(raw)} B>"
        self.tx_queue.put_nowait(("RAW TX", raw, label))

    def push_radio_timing(self, cfg: dict, save_flash: bool = False) -> None:
        if not self.running or self.ser is None:
            raise RuntimeError("Connect serial port first")
        self.cfg = dict(cfg)
        cmds = [
            (0x01, bytes([max(5, min(100, int(cfg["kiss_txdelay_ms"] // 10)))])),
            (0x03, bytes([max(1, min(50, int(cfg["kiss_slottime_ms"] // 10)))])),
            (0x04, bytes([max(1, min(50, int(cfg["kiss_txtail_ms"] // 10)))])),
            (0x06, bytes([1, int(cfg["radio_digi_mode"]) & 3])),
            (0x06, bytes([2, int(cfg["radio_power"]) & 3])),
            (0x06, bytes([3, max(20, min(90, int(cfg["radio_tone_gain"])))])),
            (0x06, bytes([4, int(cfg["radio_freq_idx"]) & 3])),
            (0x06, bytes([5, int(cfg["radio_rx_modem"]) & 1])),
        ]
        if save_flash:
            cmds.append((0x06, bytes([0x11])))
        for cmd, payload in cmds:
            ki.send_kiss_cmd(self.ser, cmd, payload, self.ser_lock)
            time.sleep(0.03)
        msg = "Pushed KISS timing & radio params to UV-5RM" + (" + SAVED to flash" if save_flash else "")
        self.sig.log_msg.emit("INFO", msg)

    def trigger_radio_beacon(self) -> None:
        if not self.running or self.ser is None:
            raise RuntimeError("Connect serial port first")
        ki.send_kiss_cmd(self.ser, 0x06, bytes([0x10]), self.ser_lock)
        self.sig.log_msg.emit("INFO", "Triggered UV-5RM ID beacon via KISS SETHARDWARE (0x10)")

    def _upsert_station(
        self, call: str, direction: str, tnc2: str, path: list[str], hops: int
    ) -> StationRecord:
        now = time.time()
        pos = ki.parse_aprs_position(tnc2)
        call_u = call.upper()
        with self.lock:
            rec = self.stations.get(call_u)
            if rec is None:
                rec = StationRecord(call=call_u)
                self.stations[call_u] = rec
            rec.direction = direction
            rec.hops = hops
            rec.count += 1
            rec.last_ts = now
            rec.last_path = ",".join(path)
            rec.last_packet = tnc2
            if pos is not None:
                lat, lon, sym = pos
                rec.lat, rec.lon, rec.symbol = lat, lon, sym
                if not rec.trail or abs(rec.trail[-1][0] - lat) > 1e-4 or abs(rec.trail[-1][1] - lon) > 1e-4:
                    rec.trail.append((lat, lon))
                    if len(rec.trail) > 40:
                        rec.trail = rec.trail[-40:]
            snap = StationRecord(
                call=rec.call, lat=rec.lat, lon=rec.lon, symbol=rec.symbol,
                direction=rec.direction, hops=rec.hops, count=rec.count,
                last_ts=rec.last_ts, last_path=rec.last_path,
                last_packet=rec.last_packet, trail=list(rec.trail),
            )
        self.sig.station_updated.emit(snap)
        return snap

    def _record_heard(self, src: str, hops: int) -> None:
        now = time.time()
        ttl = float(self.cfg.get("heard_ttl", 60)) * 60.0
        with self.lock:
            self.heard_rf[src.upper()] = (now, hops)
            for k in [k for k, (t, _) in self.heard_rf.items() if now - t > ttl]:
                del self.heard_rf[k]

    def _is_locally_heard(self, addressee: str) -> bool:
        addr_u = addressee.upper()
        allow = {c.strip().upper() for c in self.cfg.get("tx_allow", "").split(",") if c.strip()}
        if addr_u in allow or addr_u.split("-")[0] in allow:
            return True
        now = time.time()
        ttl = float(self.cfg.get("heard_ttl", 60)) * 60.0
        max_hops = int(self.cfg.get("max_hops", 1))
        with self.lock:
            rec = self.heard_rf.get(addr_u)
            if rec is not None and (now - rec[0]) <= ttl and rec[1] <= max_hops:
                return True
        return False

    def _serial_rx_loop(self, stop_ev: threading.Event) -> None:
        in_frame = False
        in_esc = False
        buf = bytearray()
        while not stop_ev.is_set() and self.ser is not None:
            try:
                ser = self.ser
                if ser is None or not ser.is_open:
                    break
                chunk = ser.read(256)
            except (serial.SerialException, OSError, TypeError) as exc:
                if not stop_ev.is_set():
                    self.sig.log_msg.emit("ERROR", f"Serial read error: {exc}")
                stop_ev.set()
                break
            if not chunk:
                continue
            for b in chunk:
                if b == ki.KISS_FEND:
                    if in_frame and len(buf) >= 17 and (buf[0] & 0x0F) == 0:
                        raw = bytes(buf[1:])
                        if self.tcp_kiss is not None:
                            self.tcp_kiss.broadcast_ax25(raw)
                        res = ki.ax25_to_tnc2(raw)
                        if res is not None:
                            tnc2, src, path = res
                            hops = sum(1 for p in path if p.endswith("*"))
                            self.stats["rf_rx"] += 1
                            self._record_heard(src, hops)
                            raw_hex = raw.hex(" ").upper()
                            rec = self._upsert_station(src, "RF RX", tnc2, path, hops)
                            self.sig.packet.emit("RF RX", tnc2, raw_hex, rec)
                            if self.cfg.get("enable_is") and self.is_connected:
                                self._gate_rf_to_is(tnc2, src, path, hops, raw_hex)
                            self._emit_status()
                    buf.clear()
                    in_frame = True
                    in_esc = False
                    continue
                if not in_frame:
                    continue
                if in_esc:
                    in_esc = False
                    buf.append(ki.KISS_FEND if b == ki.KISS_TFEND else ki.KISS_FESC if b == ki.KISS_TFESC else b)
                elif b == ki.KISS_FESC:
                    in_esc = True
                else:
                    buf.append(b)
        self.running = False
        self._emit_status()

    def _gate_rf_to_is(self, tnc2: str, src: str, path: list[str], hops: int, raw_hex: str) -> None:
        head, info = tnc2.split(":", 1)
        uh = head.upper()
        if any(tag in uh for tag in (",TCPIP", ",NOGATE", ",RFONLY")):
            return
        call = self.cfg["callsign"].strip().upper()
        line = f"{head},qAR,{call}:{info}"
        if self._send_is_line(line):
            self.stats["is_gated"] += 1
            rec = self._upsert_station(src, "RF->IS", tnc2, path, hops)
            self.sig.packet.emit("RF->IS", line, raw_hex, rec)
            self._emit_status()

    def _build_filter(self) -> str:
        custom = self.cfg.get("custom_filter", "").strip()
        if custom:
            return custom
        lat = float(self.cfg.get("lat", 0.0))
        lon = float(self.cfg.get("lon", 0.0))
        rad = int(self.cfg.get("radius", 50))
        if lat != 0.0 or lon != 0.0:
            return f"t/m r/{lat:.4f}/{lon:.4f}/{rad}"
        return "t/m"

    def _connect_is(self) -> bool:
        self._close_is()
        call = self.cfg["callsign"].strip().upper()
        passcode = self.cfg["passcode"].strip()
        host = self.cfg["server"].strip()
        port = int(self.cfg["aprs_port"])
        try:
            s = socket.create_connection((host, port), timeout=10)
            s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            s.settimeout(2.0)
            try:
                banner = s.recv(512).decode("latin-1", "replace").strip()
                if banner:
                    self.sig.log_msg.emit("INFO", f"APRS-IS: {banner}")
            except socket.timeout:
                pass
            login = f"user {call} pass {passcode} vers HXZ-GUI 2.1"
            if self.cfg.get("tx_igate"):
                login += f" filter {self._build_filter()}"
            s.sendall((login + "\r\n").encode("ascii"))
            try:
                resp = s.recv(512).decode("latin-1", "replace").strip()
                if resp:
                    self.sig.log_msg.emit("INFO", f"APRS-IS: {resp}")
            except socket.timeout:
                pass
            s.settimeout(1.0)
            with self.sock_lock:
                self.sock = s
            self.is_connected = True
            self._emit_status()
            return True
        except OSError as exc:
            self.sig.log_msg.emit("WARN", f"APRS-IS connect failed: {exc}")
            self.is_connected = False
            self._emit_status()
            return False

    def _close_is(self) -> None:
        with self.sock_lock:
            if self.sock is not None:
                try:
                    self.sock.close()
                except OSError:
                    pass
                self.sock = None
        self.is_connected = False

    def _send_is_line(self, line: str) -> bool:
        with self.sock_lock:
            if self.sock is None:
                return False
            try:
                self.sock.sendall((line + "\r\n").encode("latin-1"))
                return True
            except OSError as exc:
                self.sig.log_msg.emit("WARN", f"APRS-IS write failed: {exc}")
                try:
                    self.sock.close()
                except OSError:
                    pass
                self.sock = None
                self.is_connected = False
                return False

    def _maybe_gate_is_to_rf(self, line: str) -> None:
        parsed = ki.parse_is_message(line)
        if parsed is None:
            return
        src, dest, path, addressee, info = parsed
        igate_call = self.cfg["callsign"].strip().upper()
        if src == igate_call:
            return
        if any(tag in path for tag in ("NOGATE", "RFONLY", f",{igate_call}")):
            return
        if not self._is_locally_heard(addressee):
            return

        now = time.time()
        key = f"{src}>{addressee}:{info}"
        self.tx_dedup = {k: t for k, t in self.tx_dedup.items() if now - t < 30.0}
        if key in self.tx_dedup:
            self.stats["skip"] += 1
            self._emit_status()
            return
        self.tx_dedup[key] = now

        rf_tnc2 = ki.build_third_party_rf(igate_call, self.cfg.get("rf_path", "WIDE1-1"), src, dest, info)
        ax25 = ki.tnc2_to_ax25(rf_tnc2)
        try:
            self.tx_queue.put_nowait((f"IS->RF", ax25, rf_tnc2))
        except queue.Full:
            self.stats["skip"] += 1
            self._emit_status()

    def _aprs_is_loop(self, stop_ev: threading.Event) -> None:
        leftover = ""
        last_bcn = 0.0
        while not stop_ev.is_set():
            if self.sock is None:
                if not self._connect_is():
                    stop_ev.wait(10.0)
                    continue
                leftover = ""

            now = time.time()
            bcn_min = int(self.cfg.get("is_beacon_min", 20))
            lat, lon = float(self.cfg.get("lat", 0.0)), float(self.cfg.get("lon", 0.0))
            if bcn_min > 0 and (lat != 0.0 or lon != 0.0) and (now - last_bcn) >= bcn_min * 60.0:
                call = self.cfg["callsign"].strip().upper()
                mode = "RX/TX" if self.cfg.get("tx_igate") else "RX"
                pkt = f"{call}>APZ001,TCPIP*:!{ki.format_aprs_pos(lat, lon)}HXZ {mode} iGate"
                if self._send_is_line(pkt):
                    last_bcn = now
                    self.sig.packet.emit("IS BCN", pkt, "", None)

            with self.sock_lock:
                s = self.sock
            if s is None:
                continue
            try:
                data = s.recv(2048)
                if not data:
                    if not stop_ev.is_set():
                        self.sig.log_msg.emit("WARN", "APRS-IS disconnected, reconnecting...")
                        self._close_is()
                        self._emit_status()
                    stop_ev.wait(5.0)
                    continue
                leftover += data.decode("latin-1", errors="replace")
                while "\n" in leftover:
                    raw_line, leftover = leftover.split("\n", 1)
                    line = raw_line.strip("\r")
                    if not line:
                        continue
                    if line.startswith("#"):
                        if not line.startswith("# aprsc"):
                            self.sig.log_msg.emit("INFO", f"APRS-IS: {line}")
                        continue
                    self.stats["is_rx"] += 1
                    if self.cfg.get("tx_igate"):
                        self._maybe_gate_is_to_rf(line)
            except socket.timeout:
                continue
            except OSError as exc:
                if not stop_ev.is_set():
                    self.sig.log_msg.emit("WARN", f"APRS-IS read error: {exc}")
                    self._close_is()
                    self._emit_status()
                stop_ev.wait(5.0)

    def _serial_tx_loop(self, stop_ev: threading.Event) -> None:
        last_tx = 0.0
        while not stop_ev.is_set():
            try:
                tag, ax25, label = self.tx_queue.get(timeout=0.25)
            except queue.Empty:
                continue
            now = time.time()
            max_5m = int(self.cfg.get("max_tx_5min", 12))
            self.tx_times = [t for t in self.tx_times if now - t < 300.0]
            if tag == "IS->RF" and len(self.tx_times) >= max_5m:
                self.stats["skip"] += 1
                self.sig.log_msg.emit("WARN", f"Rate limit ({max_5m}/5m) skipped IS->RF")
                self._emit_status()
                continue

            cooldown = float(self.cfg.get("tx_cooldown", 8.0)) if tag == "IS->RF" else 1.0
            wait_s = cooldown - (now - last_tx)
            if wait_s > 0:
                stop_ev.wait(wait_s)
                if stop_ev.is_set():
                    return

            raw_hex = ax25.hex(" ").upper()
            if tag == "IS->RF" and self.cfg.get("tx_dry_run"):
                self.sig.packet.emit("DRYRUN", label, raw_hex, None)
                last_tx = time.time()
                continue

            if self.ser is None:
                continue
            try:
                ki.send_raw_ax25(self.ser, ax25, self.ser_lock)
                last_tx = time.time()
                self.tx_times.append(last_tx)
                self.stats["rf_tx"] += 1
                dec = ki.ax25_to_tnc2(ax25)
                rec = None
                if dec is not None:
                    rec = self._upsert_station(dec[1], tag, dec[0], dec[2], 0)
                self.sig.packet.emit(tag, label, raw_hex, rec)
                self._emit_status()
            except Exception as exc:
                self.sig.log_msg.emit("ERROR", f"TX failed: {exc}")


# --- Lightweight Passed-Traffic Tactical Map Widget ---

def latlon_to_world_px(lat: float, lon: float, zoom: int) -> tuple[float, float]:
    lat = max(-85.0511, min(85.0511, lat))
    n = 256.0 * (2 ** zoom)
    x = (lon + 180.0) / 360.0 * n
    s = math.sin(math.radians(lat))
    y = (0.5 - math.log((1.0 + s) / (1.0 - s)) / (4.0 * math.pi)) * n
    return x, y


def world_px_to_latlon(x: float, y: float, zoom: int) -> tuple[float, float]:
    n = 256.0 * (2 ** zoom)
    lon = x / n * 360.0 - 180.0
    lat = math.degrees(math.atan(math.sinh(math.pi * (1.0 - 2.0 * y / n))))
    return lat, lon


class TileLoader(QObject):
    tile_ready = pyqtSignal(int, int, int)

    def __init__(self) -> None:
        super().__init__()
        os.makedirs(TILE_CACHE_DIR, exist_ok=True)
        self.cache: dict[tuple[int, int, int], QImage] = {}
        self.inflight: set[tuple[int, int, int]] = set()
        self.lock = threading.Lock()

    def get_tile(self, z: int, x: int, y: int) -> QImage | None:
        key = (z, x, y)
        if key in self.cache:
            return self.cache[key]
        path = os.path.join(TILE_CACHE_DIR, f"{z}_{x}_{y}.png")
        if os.path.exists(path):
            img = self._load_dark_tile(path)
            if img is not None:
                self.cache[key] = img
                return img
        with self.lock:
            if key in self.inflight:
                return None
            self.inflight.add(key)
        threading.Thread(target=self._fetch, args=(z, x, y, path), daemon=True).start()
        return None

    @staticmethod
    def _load_dark_tile(path: str) -> QImage | None:
        img = QImage(path)
        if img.isNull():
            return None
        img = img.convertToFormat(QImage.Format.Format_RGB32)
        # Tactical dark inversion so amber/green/cyan station pins pop crisply
        img.invertPixels(QImage.InvertMode.InvertRgb)
        return img

    def _fetch(self, z: int, x: int, y: int, path: str) -> None:
        url = f"https://tile.openstreetmap.org/{z}/{x}/{y}.png"
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "HXZ-APRS-Gateway/2.1 (Amateur Radio)"})
            with urllib.request.urlopen(req, timeout=6) as resp:
                data = resp.read()
            tmp = path + ".tmp"
            with open(tmp, "wb") as f:
                f.write(data)
            os.replace(tmp, path)
            img = self._load_dark_tile(path)
            if img is not None:
                self.cache[(z, x, y)] = img
                self.tile_ready.emit(z, x, y)
        except Exception:
            pass
        finally:
            with self.lock:
                self.inflight.discard((z, x, y))


class TacticalMapWidget(QWidget):
    station_selected = pyqtSignal(object)

    def __init__(self) -> None:
        super().__init__()
        self.setMinimumSize(460, 360)
        self.setMouseTracking(True)
        self.qth_lat = 0.0
        self.qth_lon = 0.0
        self.qth_call = "QTH"
        self.center_lat = self.qth_lat
        self.center_lon = self.qth_lon
        self.zoom = 11
        self.use_tiles = True
        self.stations: dict[str, StationRecord] = {}
        self.selected_call: str | None = None
        self._dragging = False
        self._last_mouse: QPointF | None = None

        self.tiles = TileLoader()
        self.tiles.tile_ready.connect(lambda *_: self.update())

    def set_qth(self, call: str, lat: float, lon: float, recenter: bool = False) -> None:
        self.qth_call = call or "QTH"
        self.qth_lat = lat
        self.qth_lon = lon
        if recenter:
            self.center_lat, self.center_lon = lat, lon
        self.update()

    def update_station(self, rec: StationRecord) -> None:
        if rec.lat is not None and rec.lon is not None:
            self.stations[rec.call] = rec
            self.update()

    def clear_stations(self) -> None:
        self.stations.clear()
        self.selected_call = None
        self.update()

    def center_qth(self) -> None:
        self.center_lat, self.center_lon = self.qth_lat, self.qth_lon
        self.update()

    def fit_traffic(self) -> None:
        pts = [(self.qth_lat, self.qth_lon)] + [
            (r.lat, r.lon) for r in self.stations.values() if r.lat is not None and r.lon is not None
        ]
        if len(pts) == 1:
            self.center_qth()
            return
        lats = [p[0] for p in pts]
        lons = [p[1] for p in pts]
        self.center_lat = (min(lats) + max(lats)) / 2.0
        self.center_lon = (min(lons) + max(lons)) / 2.0
        span = max(max(lats) - min(lats), max(lons) - min(lons), 0.02)
        for z in range(14, 3, -1):
            w_span = 360.0 / (2 ** z) * (self.width() / 256.0)
            if w_span > span * 1.4:
                self.zoom = z
                break
        self.update()

    def _to_screen(self, lat: float, lon: float) -> QPointF:
        cx, cy = latlon_to_world_px(self.center_lat, self.center_lon, self.zoom)
        px, py = latlon_to_world_px(lat, lon, self.zoom)
        return QPointF(self.width() / 2.0 + (px - cx), self.height() / 2.0 + (py - cy))

    def wheelEvent(self, ev) -> None:
        delta = 1 if ev.angleDelta().y() > 0 else -1
        self.zoom = max(4, min(15, self.zoom + delta))
        self.update()

    def mousePressEvent(self, ev) -> None:
        if ev.button() == Qt.MouseButton.LeftButton:
            pos = ev.position()
            # Check station pin hit first
            for rec in self.stations.values():
                if rec.lat is None or rec.lon is None:
                    continue
                sp = self._to_screen(rec.lat, rec.lon)
                if math.hypot(sp.x() - pos.x(), sp.y() - pos.y()) <= 13:
                    self.selected_call = rec.call
                    self.station_selected.emit(rec)
                    self.update()
                    return
            self._dragging = True
            self._last_mouse = pos

    def mouseMoveEvent(self, ev) -> None:
        if self._dragging and self._last_mouse is not None:
            cur = ev.position()
            dx = cur.x() - self._last_mouse.x()
            dy = cur.y() - self._last_mouse.y()
            self._last_mouse = cur
            cx, cy = latlon_to_world_px(self.center_lat, self.center_lon, self.zoom)
            self.center_lat, self.center_lon = world_px_to_latlon(cx - dx, cy - dy, self.zoom)
            self.update()

    def mouseReleaseEvent(self, ev) -> None:
        self._dragging = False
        self._last_mouse = None

    def paintEvent(self, _ev) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        w, h = self.width(), self.height()
        p.fillRect(0, 0, w, h, QColor("#0a0d12"))

        cx, cy = latlon_to_world_px(self.center_lat, self.center_lon, self.zoom)
        if self.use_tiles:
            n_tiles = 2 ** self.zoom
            x0 = int(math.floor((cx - w / 2.0) / 256.0))
            x1 = int(math.floor((cx + w / 2.0) / 256.0))
            y0 = max(0, int(math.floor((cy - h / 2.0) / 256.0)))
            y1 = min(n_tiles - 1, int(math.floor((cy + h / 2.0) / 256.0)))
            p.setOpacity(0.55)
            for tx in range(x0, x1 + 1):
                wx = tx % n_tiles
                for ty in range(y0, y1 + 1):
                    img = self.tiles.get_tile(self.zoom, wx, ty)
                    if img is not None:
                        sx = w / 2.0 + (tx * 256.0 - cx)
                        sy = h / 2.0 + (ty * 256.0 - cy)
                        p.drawImage(int(sx), int(sy), img)
            p.setOpacity(1.0)

        # Range rings centered on QTH (5, 15, 30, 50 km)
        qth_pt = self._to_screen(self.qth_lat, self.qth_lon)
        meters_per_px = 156543.03392 * math.cos(math.radians(self.qth_lat)) / (2 ** self.zoom)
        ring_pen = QPen(QColor(245, 166, 35, 65), 1, Qt.PenStyle.DashLine)
        p.setPen(ring_pen)
        p.setFont(QFont("Monospace", 8))
        for km in (5, 15, 30, 50):
            r_px = (km * 1000.0) / max(meters_per_px, 0.1)
            if 18 < r_px < max(w, h) * 1.4:
                p.drawEllipse(qth_pt, r_px, r_px)
                p.drawText(int(qth_pt.x() + 4), int(qth_pt.y() - r_px + 11), f"{km} km")

        # Draw passed stations (RF link line + trail + pin + label)
        for rec in self.stations.values():
            if rec.lat is None or rec.lon is None:
                continue
            sp = self._to_screen(rec.lat, rec.lon)
            col = (
                QColor("#22c55e") if rec.direction in ("RF RX", "RF->IS")
                else QColor("#38bdf8") if rec.direction == "IS->RF"
                else QColor("#f5a623")
            )

            # Dashed RF link line to QTH
            link_col = QColor(col)
            link_col.setAlpha(95)
            p.setPen(QPen(link_col, 1, Qt.PenStyle.DotLine))
            p.drawLine(qth_pt, sp)

            # Trail polyline for mobile stations
            if len(rec.trail) >= 2:
                trail_col = QColor(col)
                trail_col.setAlpha(170)
                p.setPen(QPen(trail_col, 2))
                path = QPainterPath()
                first = self._to_screen(*rec.trail[0])
                path.moveTo(first)
                for pt_ll in rec.trail[1:]:
                    path.lineTo(self._to_screen(*pt_ll))
                p.drawPath(path)

            # Pin marker
            is_sel = rec.call == self.selected_call
            p.setPen(QPen(QColor("#ffffff" if is_sel else "#0b0d11"), 2))
            p.setBrush(QBrush(col))
            p.drawEllipse(sp, 7 if is_sel else 5.5, 7 if is_sel else 5.5)

            # Callsign pill
            p.setFont(QFont("Monospace", 9, QFont.Weight.Bold))
            tag = f"{rec.call}"
            tw = p.fontMetrics().horizontalAdvance(tag) + 10
            rect = QRectF(sp.x() + 10, sp.y() - 9, tw, 18)
            p.setBrush(QBrush(QColor(14, 16, 20, 225)))
            p.setPen(QPen(col, 1))
            p.drawRoundedRect(rect, 3, 3)
            p.drawText(rect, Qt.AlignmentFlag.AlignCenter, tag)

        # Draw QTH diamond pin on top
        p.setPen(QPen(QColor("#0b0d11"), 2))
        p.setBrush(QBrush(QColor("#f5a623")))
        diamond = QPainterPath()
        diamond.moveTo(qth_pt.x(), qth_pt.y() - 8)
        diamond.lineTo(qth_pt.x() + 8, qth_pt.y())
        diamond.lineTo(qth_pt.x(), qth_pt.y() + 8)
        diamond.lineTo(qth_pt.x() - 8, qth_pt.y())
        diamond.closeSubpath()
        p.drawPath(diamond)

        p.setFont(QFont("Monospace", 9, QFont.Weight.Bold))
        qtag = f"QTH: {self.qth_call}"
        qw = p.fontMetrics().horizontalAdvance(qtag) + 10
        qrect = QRectF(qth_pt.x() + 11, qth_pt.y() - 9, qw, 18)
        p.setBrush(QBrush(QColor(33, 24, 8, 235)))
        p.setPen(QPen(QColor("#f5a623"), 1))
        p.drawRoundedRect(qrect, 3, 3)
        p.drawText(qrect, Qt.AlignmentFlag.AlignCenter, qtag)

        # Bottom-left HUD overlay
        hud = f"PASSED TRAFFIC ONLY: {len(self.stations)} station(s) | Zoom {self.zoom} | Drag=Pan Wheel=Zoom"
        p.fillRect(8, h - 24, w - 16, 18, QColor(10, 13, 18, 195))
        p.setPen(QColor("#9aa4b2"))
        p.setFont(QFont("Monospace", 8))
        p.drawText(14, h - 11, hud)


class MainWindow(QMainWindow):
    def __init__(self, initial_port: str | None = None) -> None:
        super().__init__()
        self.setWindowTitle("HXZ APRS Gateway & Raw AX.25 Console — UV-5RM")
        self.resize(1120, 720)
        self.cfg = self._load_config()
        if initial_port:
            self.cfg["port"] = initial_port

        self.signals = EngineSignals()
        self.engine = GatewayEngine(self.signals)
        self.log_entries: list[tuple[str, str, str, str]] = []  # (ts, kind, text, hex)

        self._build_ui()
        self._apply_cfg_to_ui()
        self._wire_signals()

        # Refresh heard-station ages every 5 seconds
        self._age_timer = QTimer(self)
        self._age_timer.timeout.connect(self._refresh_heard_table)
        self._age_timer.start(5000)

    def _load_config(self) -> dict:
        cfg = dict(DEFAULT_CONFIG)
        try:
            if os.path.exists(CONFIG_PATH):
                with open(CONFIG_PATH, "r", encoding="utf-8") as f:
                    cfg.update(json.load(f))
        except Exception:
            pass
        return cfg

    def _save_config(self) -> None:
        self._read_ui_into_cfg()
        try:
            os.makedirs(os.path.dirname(CONFIG_PATH), exist_ok=True)
            with open(CONFIG_PATH, "w", encoding="utf-8") as f:
                json.dump(self.cfg, f, indent=2)
        except Exception:
            pass

    def _make_badge(self, text: str, color: str = "#64748b") -> QLabel:
        lbl = QLabel(text)
        lbl.setStyleSheet(
            f"background:#171c24; color:{color}; border:1px solid {color}; "
            f"border-radius:4px; padding:2px 8px; font-weight:700; font-family:monospace;"
        )
        return lbl

    def _set_badge(self, lbl: QLabel, text: str, color: str) -> None:
        lbl.setText(text)
        lbl.setStyleSheet(
            f"background:#171c24; color:{color}; border:1px solid {color}; "
            f"border-radius:4px; padding:2px 8px; font-weight:700; font-family:monospace;"
        )

    def _build_ui(self) -> None:
        root = QWidget()
        self.setCentralWidget(root)
        outer = QVBoxLayout(root)
        outer.setContentsMargins(10, 10, 10, 10)
        outer.setSpacing(8)

        # --- Top Bar ---
        top = QHBoxLayout()
        title = QLabel("HXZ GATEWAY")
        title.setStyleSheet("color:#f5a623; font-size:16px; font-weight:800; letter-spacing:1px;")
        top.addWidget(title)
        top.addSpacing(8)

        self.port_combo = QComboBox()
        self.port_combo.setEditable(True)
        self.port_combo.setMinimumWidth(145)
        self._refresh_ports()
        top.addWidget(QLabel("Port:"))
        top.addWidget(self.port_combo)

        btn_ref = QPushButton("Scan")
        btn_ref.setToolTip("Refresh serial ports")
        btn_ref.clicked.connect(self._refresh_ports)
        top.addWidget(btn_ref)

        self.baud_combo = QComboBox()
        self.baud_combo.addItems(["115200", "57600", "38400", "9600"])
        top.addWidget(self.baud_combo)

        self.btn_connect = QPushButton("Connect")
        self.btn_connect.setObjectName("primaryBtn")
        self.btn_connect.setMinimumWidth(105)
        self.btn_connect.clicked.connect(self._toggle_connect)
        top.addWidget(self.btn_connect)

        top.addStretch(1)
        self.b_ser = self._make_badge("SER: OFF", "#64748b")
        self.b_is = self._make_badge("IS: OFF", "#64748b")
        self.b_tcp = self._make_badge("KISS: OFF", "#64748b")
        self.b_rx = self._make_badge("RF RX: 0", "#22c55e")
        self.b_gate = self._make_badge("RF→IS: 0", "#f5a623")
        self.b_tx = self._make_badge("RF TX: 0", "#38bdf8")
        for b in (self.b_ser, self.b_is, self.b_tcp, self.b_rx, self.b_gate, self.b_tx):
            top.addWidget(b)
        outer.addLayout(top)

        # --- Tabs ---
        self.tabs = QTabWidget()
        outer.addWidget(self.tabs, 1)

        self._build_traffic_tab()
        self._build_map_tab()
        self._build_serial_timing_tab()
        self._build_igate_tab()

    def _build_traffic_tab(self) -> None:
        tab = QWidget()
        v = QVBoxLayout(tab)
        v.setSpacing(8)

        # Filter bar
        bar = QHBoxLayout()
        bar.addWidget(QLabel("Filter:"))
        self.filter_combo = QComboBox()
        self.filter_combo.addItems(["All Traffic", "RF RX Only", "RF->IS", "IS->RF / DRYRUN", "Manual / TCP / Raw TX"])
        self.filter_combo.currentIndexChanged.connect(self._rerender_log)
        bar.addWidget(self.filter_combo)

        self.chk_raw_hex = QCheckBox("Show Raw AX.25 Hex")
        self.chk_raw_hex.stateChanged.connect(self._rerender_log)
        bar.addWidget(self.chk_raw_hex)
        bar.addStretch(1)

        btn_bcn = QPushButton("Radio ID Beacon")
        btn_bcn.clicked.connect(self._on_radio_beacon)
        bar.addWidget(btn_bcn)

        btn_exp = QPushButton("Export Log")
        btn_exp.clicked.connect(self._export_log)
        bar.addWidget(btn_exp)

        btn_clr = QPushButton("Clear")
        btn_clr.clicked.connect(self._clear_log)
        bar.addWidget(btn_clr)
        v.addLayout(bar)

        # Live feed
        self.traffic_view = QPlainTextEdit()
        self.traffic_view.setReadOnly(True)
        self.traffic_view.setFont(QFont("Monospace", 10))
        self.traffic_view.setMaximumBlockCount(1000)
        v.addWidget(self.traffic_view, 1)

        # Composer box (TNC2 + Raw AX.25 Hex)
        comp = QGroupBox("Transmit Composer (TNC2 / Raw AX.25)")
        cv = QVBoxLayout(comp)

        mode_row = QHBoxLayout()
        self.tx_mode_combo = QComboBox()
        self.tx_mode_combo.addItems(["TNC2 APRS Packet", "Raw AX.25 Frame (Hex, no FCS)"])
        self.tx_mode_combo.currentIndexChanged.connect(self._on_tx_mode_changed)
        mode_row.addWidget(QLabel("Mode:"))
        mode_row.addWidget(self.tx_mode_combo)
        self.tx_preview_lbl = QLabel("")
        self.tx_preview_lbl.setStyleSheet("color:#9aa4b2; font-family:monospace;")
        mode_row.addWidget(self.tx_preview_lbl, 1)
        cv.addLayout(mode_row)

        # TNC2 row
        self.tnc2_widget = QWidget()
        tr = QHBoxLayout(self.tnc2_widget)
        tr.setContentsMargins(0, 0, 0, 0)
        self.tx_src = QLineEdit()
        self.tx_src.setPlaceholderText("SRC-SSID")
        self.tx_src.setFixedWidth(105)
        self.tx_dest = QLineEdit("APZ001")
        self.tx_dest.setFixedWidth(75)
        self.tx_path = QLineEdit("WIDE1-1")
        self.tx_path.setFixedWidth(145)
        self.tx_info = QLineEdit(">HXZ Gateway test")
        self.tx_info.setPlaceholderText("APRS info payload (e.g. >Status or :DEST     :Hello)")
        self.tx_info.returnPressed.connect(self._on_send_tx)
        btn_send = QPushButton("Transmit RF")
        btn_send.setObjectName("primaryBtn")
        btn_send.clicked.connect(self._on_send_tx)
        tr.addWidget(QLabel("Src:"))
        tr.addWidget(self.tx_src)
        tr.addWidget(QLabel("Dest:"))
        tr.addWidget(self.tx_dest)
        tr.addWidget(QLabel("Path:"))
        tr.addWidget(self.tx_path)
        tr.addWidget(QLabel("Info:"))
        tr.addWidget(self.tx_info, 1)
        tr.addWidget(btn_send)
        cv.addWidget(self.tnc2_widget)

        # Raw AX.25 Hex row
        self.raw_widget = QWidget()
        rr = QHBoxLayout(self.raw_widget)
        rr.setContentsMargins(0, 0, 0, 0)
        self.raw_hex_edit = QLineEdit()
        self.raw_hex_edit.setFont(QFont("Monospace", 10))
        self.raw_hex_edit.setPlaceholderText(
            "Hex bytes (16..144 B, no FCS — e.g. 82 A0 B4 60 62 62 60 ...)"
        )
        self.raw_hex_edit.textChanged.connect(self._update_raw_preview)
        btn_from_tnc2 = QPushButton("Encode from TNC2")
        btn_from_tnc2.clicked.connect(self._fill_raw_from_tnc2)
        btn_send_raw = QPushButton("Send Raw AX.25")
        btn_send_raw.setObjectName("primaryBtn")
        btn_send_raw.clicked.connect(self._on_send_tx)
        rr.addWidget(self.raw_hex_edit, 1)
        rr.addWidget(btn_from_tnc2)
        rr.addWidget(btn_send_raw)
        self.raw_widget.setVisible(False)
        cv.addWidget(self.raw_widget)

        v.addWidget(comp)
        self.tabs.addTab(tab, "Live Traffic && Raw AX.25")

    def _build_map_tab(self) -> None:
        tab = QWidget()
        v = QVBoxLayout(tab)

        mbar = QHBoxLayout()
        btn_qth = QPushButton("Center QTH")
        btn_qth.clicked.connect(lambda: self.map_widget.center_qth())
        btn_fit = QPushButton("Fit Passed Traffic")
        btn_fit.clicked.connect(lambda: self.map_widget.fit_traffic())
        btn_zp = QPushButton("+")
        btn_zp.setFixedWidth(30)
        btn_zp.clicked.connect(lambda: self._zoom_map(1))
        btn_zm = QPushButton("-")
        btn_zm.setFixedWidth(30)
        btn_zm.clicked.connect(lambda: self._zoom_map(-1))
        self.chk_tiles = QCheckBox("Dark OSM Map Tiles")
        self.chk_tiles.setChecked(True)
        self.chk_tiles.stateChanged.connect(self._toggle_tiles)
        btn_mclr = QPushButton("Clear Pins")
        btn_mclr.clicked.connect(lambda: self.map_widget.clear_stations())

        mbar.addWidget(btn_qth)
        mbar.addWidget(btn_fit)
        mbar.addWidget(btn_zp)
        mbar.addWidget(btn_zm)
        mbar.addWidget(self.chk_tiles)
        mbar.addStretch(1)
        mbar.addWidget(QLabel("Green=RF RX/Gate  Cyan=IS→RF  Amber=QTH/TX"))
        mbar.addWidget(btn_mclr)
        v.addLayout(mbar)

        split = QSplitter(Qt.Orientation.Horizontal)
        self.map_widget = TacticalMapWidget()
        self.map_widget.station_selected.connect(self._on_station_selected)
        split.addWidget(self.map_widget)

        # Side inspector for clicked station
        side = QFrame()
        side.setFixedWidth(280)
        sv = QVBoxLayout(side)
        sv.addWidget(QLabel("<b>Selected Station</b>"))
        self.station_info = QPlainTextEdit()
        self.station_info.setReadOnly(True)
        self.station_info.setFont(QFont("Monospace", 9))
        self.station_info.setPlainText(
            "Only stations heard on RF or gated through your station appear here.\n\n"
            "Click any pin on the map to inspect its coordinates, distance/bearing "
            "from QTH, digi path, and last packet."
        )
        sv.addWidget(self.station_info, 1)
        split.addWidget(side)
        split.setStretchFactor(0, 1)
        v.addWidget(split, 1)

        self.tabs.addTab(tab, "Passed Traffic Map")

    def _build_serial_timing_tab(self) -> None:
        tab = QWidget()
        grid = QGridLayout(tab)
        grid.setSpacing(12)

        # Left: Live Radio KISS Control (sent over serial to digi.app)
        g_kiss = QGroupBox("UV-5RM Live KISS Timing && Radio Parameters (Over Serial)")
        fk = QFormLayout(g_kiss)

        self.sp_txdelay = QSpinBox()
        self.sp_txdelay.setRange(50, 1000)
        self.sp_txdelay.setSingleStep(10)
        self.sp_txdelay.setSuffix(" ms  (KISS 0x01)")
        fk.addRow("TXDelay (Preamble):", self.sp_txdelay)

        self.sp_slottime = QSpinBox()
        self.sp_slottime.setRange(10, 500)
        self.sp_slottime.setSingleStep(10)
        self.sp_slottime.setSuffix(" ms  (KISS 0x03)")
        fk.addRow("CSMA SlotTime:", self.sp_slottime)

        self.sp_txtail = QSpinBox()
        self.sp_txtail.setRange(10, 500)
        self.sp_txtail.setSingleStep(10)
        self.sp_txtail.setSuffix(" ms  (KISS 0x04)")
        fk.addRow("TXTail (Post-flag):", self.sp_txtail)

        self.cb_digi_mode = QComboBox()
        self.cb_digi_mode.addItems(["OFF", "WIDE1-1 Fill-In", "WIDE1 + WIDE2"])
        fk.addRow("Radio Digipeater:", self.cb_digi_mode)

        self.cb_power = QComboBox()
        self.cb_power.addItems(["HIGH (5W)", "MID", "LOW (Recommended)"])
        fk.addRow("Radio TX Power:", self.cb_power)

        self.sp_tone_gain = QSpinBox()
        self.sp_tone_gain.setRange(20, 90)
        self.sp_tone_gain.setSingleStep(2)
        fk.addRow("AFSK Tone Gain:", self.sp_tone_gain)

        self.cb_freq = QComboBox()
        self.cb_freq.addItems(["144.390 MHz (US)", "145.825 MHz (ISS)", "144.800 MHz (EU)", "Master VFO"])
        fk.addRow("APRS Frequency:", self.cb_freq)

        self.cb_rx_modem = QComboBox()
        self.cb_rx_modem.addItems(["FFSK 1200/2400 (APRS Exp)", "FSK 1200 Direct"])
        fk.addRow("BK4819 RX Modem:", self.cb_rx_modem)

        row_btns = QHBoxLayout()
        btn_push = QPushButton("Push to UV-5RM Live")
        btn_push.setObjectName("primaryBtn")
        btn_push.clicked.connect(lambda: self._push_radio_cfg(False))
        btn_save = QPushButton("Push + Save to Radio Flash")
        btn_save.clicked.connect(lambda: self._push_radio_cfg(True))
        row_btns.addWidget(btn_push)
        row_btns.addWidget(btn_save)
        fk.addRow(row_btns)
        grid.addWidget(g_kiss, 0, 0)

        # Right: Gateway Path & Channel Protection Timing
        g_gw = QGroupBox("Gateway RF Path && Channel Guardrails")
        fg = QFormLayout(g_gw)

        self.ed_rf_path = QLineEdit()
        self.ed_rf_path.setPlaceholderText("e.g. WIDE1-1 or WIDE1-1,WIDE2-1")
        fg.addRow("Default RF Path:", self.ed_rf_path)

        self.sp_cooldown = QDoubleSpinBox()
        self.sp_cooldown.setRange(1.0, 60.0)
        self.sp_cooldown.setSingleStep(1.0)
        self.sp_cooldown.setSuffix(" sec")
        fg.addRow("Min TX Cooldown:", self.sp_cooldown)

        self.sp_max_5m = QSpinBox()
        self.sp_max_5m.setRange(1, 60)
        self.sp_max_5m.setSuffix(" pkts / 5 min")
        fg.addRow("Burst Limit:", self.sp_max_5m)

        self.sp_heard_ttl = QSpinBox()
        self.sp_heard_ttl.setRange(5, 240)
        self.sp_heard_ttl.setSuffix(" min")
        fg.addRow("Heard Station TTL:", self.sp_heard_ttl)

        self.sp_max_hops = QSpinBox()
        self.sp_max_hops.setRange(0, 3)
        self.sp_max_hops.setSuffix(" hop(s)")
        fg.addRow("Max RF Hops (IS→RF):", self.sp_max_hops)

        self.sp_is_bcn = QSpinBox()
        self.sp_is_bcn.setRange(0, 120)
        self.sp_is_bcn.setSuffix(" min (0=off)")
        fg.addRow("APRS-IS Beacon:", self.sp_is_bcn)

        btn_apply_gw = QPushButton("Apply && Save PC Gateway Settings")
        btn_apply_gw.clicked.connect(self._apply_pc_settings)
        fg.addRow(btn_apply_gw)
        grid.addWidget(g_gw, 0, 1)

        # Bottom: TCP KISS Server (Pat Winlink / YAAC / Xastir / APRSdroid)
        g_tcp = QGroupBox("TCP KISS Server (Pat Winlink, YAAC, Xastir, APRSdroid)")
        ft = QHBoxLayout(g_tcp)
        self.chk_tcp_kiss = QCheckBox("Enable TCP KISS Server")
        self.cb_tcp_host = QComboBox()
        self.cb_tcp_host.setEditable(True)
        self.cb_tcp_host.addItems(["127.0.0.1", "0.0.0.0"])
        self.cb_tcp_host.setFixedWidth(120)
        self.sp_tcp_port = QSpinBox()
        self.sp_tcp_port.setRange(1024, 65535)
        self.sp_tcp_port.setFixedWidth(85)
        tcp_hint = QLabel("Point Pat / YAAC / APRSdroid TCP KISS here (reconnect to apply port changes).")
        tcp_hint.setStyleSheet("color:#9aa4b2;")
        ft.addWidget(self.chk_tcp_kiss)
        ft.addWidget(QLabel("Bind:"))
        ft.addWidget(self.cb_tcp_host)
        ft.addWidget(QLabel("Port:"))
        ft.addWidget(self.sp_tcp_port)
        ft.addWidget(tcp_hint, 1)
        grid.addWidget(g_tcp, 1, 0, 1, 2)

        note = QLabel(
            "Note: Live KISS timing (TXDelay, SlotTime, TXTail) and HXZ radio controls use "
            "standard KISS frames (0x01, 0x03, 0x04, 0x06) over the K1 cable while APRS DIGI is open."
        )
        note.setStyleSheet("color:#9aa4b2;")
        note.setWordWrap(True)
        grid.addWidget(note, 2, 0, 1, 2)
        grid.setRowStretch(3, 1)

        self.tabs.addTab(tab, "Serial && Timing")

    def _build_igate_tab(self) -> None:
        tab = QWidget()
        v = QVBoxLayout(tab)

        g_is = QGroupBox("APRS-IS Bidirectional iGate Settings")
        grid = QGridLayout(g_is)

        self.ed_call = QLineEdit()
        self.ed_pass = QLineEdit()
        btn_calc = QPushButton("Calc Passcode")
        btn_calc.clicked.connect(self._calc_passcode)
        self.ed_server = QLineEdit()
        self.sp_is_port = QSpinBox()
        self.sp_is_port.setRange(1, 65535)

        self.sp_lat = QDoubleSpinBox()
        self.sp_lat.setDecimals(5)
        self.sp_lat.setRange(-90.0, 90.0)
        self.sp_lon = QDoubleSpinBox()
        self.sp_lon.setDecimals(5)
        self.sp_lon.setRange(-180.0, 180.0)
        self.sp_radius = QSpinBox()
        self.sp_radius.setRange(5, 500)
        self.sp_radius.setSuffix(" km")
        self.ed_filter = QLineEdit()
        self.ed_filter.setPlaceholderText("Optional raw filter (blank = auto t/m + range)")
        self.ed_tx_allow = QLineEdit()
        self.ed_tx_allow.setPlaceholderText("Comma-separated callsigns always gated IS→RF (e.g. N0CALL-7)")

        self.chk_enable_is = QCheckBox("Enable APRS-IS (RF → IS)")
        self.chk_tx_igate = QCheckBox("Enable Bidirectional TX iGate (IS → RF)")
        self.chk_dry_run = QCheckBox("TX Dry-Run (Log IS→RF without keying radio)")

        grid.addWidget(QLabel("Callsign-SSID:"), 0, 0)
        grid.addWidget(self.ed_call, 0, 1)
        grid.addWidget(QLabel("Passcode:"), 0, 2)
        grid.addWidget(self.ed_pass, 0, 3)
        grid.addWidget(btn_calc, 0, 4)

        grid.addWidget(QLabel("APRS-IS Server:"), 1, 0)
        grid.addWidget(self.ed_server, 1, 1)
        grid.addWidget(QLabel("Port:"), 1, 2)
        grid.addWidget(self.sp_is_port, 1, 3)

        grid.addWidget(QLabel("QTH Lat / Lon:"), 2, 0)
        ll = QHBoxLayout()
        ll.addWidget(self.sp_lat)
        ll.addWidget(self.sp_lon)
        grid.addLayout(ll, 2, 1)
        grid.addWidget(QLabel("Range Filter:"), 2, 2)
        grid.addWidget(self.sp_radius, 2, 3)

        grid.addWidget(QLabel("TX-Allow Calls:"), 3, 0)
        grid.addWidget(self.ed_tx_allow, 3, 1, 1, 4)
        grid.addWidget(QLabel("Custom Filter:"), 4, 0)
        grid.addWidget(self.ed_filter, 4, 1, 1, 4)

        chk_row = QHBoxLayout()
        chk_row.addWidget(self.chk_enable_is)
        chk_row.addWidget(self.chk_tx_igate)
        chk_row.addWidget(self.chk_dry_run)
        chk_row.addStretch(1)
        btn_save_is = QPushButton("Save iGate Settings")
        btn_save_is.clicked.connect(self._apply_pc_settings)
        chk_row.addWidget(btn_save_is)
        grid.addLayout(chk_row, 5, 0, 1, 5)
        v.addWidget(g_is)

        # Heard Stations Table
        v.addWidget(QLabel("<b>Stations Passed Through This Gateway</b>"))
        self.heard_table = QTableWidget(0, 6)
        self.heard_table.setAlternatingRowColors(True)
        self.heard_table.setHorizontalHeaderLabels(["Callsign", "Last Mode", "Hops", "Pkts", "Distance", "Age"])
        self.heard_table.horizontalHeader().setSectionResizeMode(QHeaderView.ResizeMode.Stretch)
        self.heard_table.setEditTriggers(QTableWidget.EditTrigger.NoEditTriggers)
        v.addWidget(self.heard_table, 1)

        self.tabs.addTab(tab, "APRS-IS iGate && Heard")

    def _wire_signals(self) -> None:
        self.signals.packet.connect(self._on_packet)
        self.signals.status_changed.connect(self._on_status)
        self.signals.station_updated.connect(self._on_station_updated)
        self.signals.log_msg.connect(self._on_log_msg)

    def _refresh_ports(self) -> None:
        cur = self.port_combo.currentText()
        self.port_combo.clear()
        ports = [p.device for p in serial.tools.list_ports.comports()]
        for p in ports:
            self.port_combo.addItem(p)
        target = cur or self.cfg.get("port", "/dev/ttyUSB2")
        if target and self.port_combo.findText(target) == -1:
            self.port_combo.addItem(target)
        if target:
            self.port_combo.setCurrentText(target)

    def _apply_cfg_to_ui(self) -> None:
        c = self.cfg
        self.port_combo.setCurrentText(c["port"])
        self.baud_combo.setCurrentText(str(c["baud"]))
        self.ed_call.setText(c["callsign"])
        self.tx_src.setText(c["callsign"])
        self.ed_pass.setText(str(c["passcode"]))
        self.ed_server.setText(c["server"])
        self.sp_is_port.setValue(int(c["aprs_port"]))
        self.chk_enable_is.setChecked(bool(c["enable_is"]))
        self.chk_tx_igate.setChecked(bool(c["tx_igate"]))
        self.chk_dry_run.setChecked(bool(c["tx_dry_run"]))
        self.ed_tx_allow.setText(c["tx_allow"])
        self.sp_lat.setValue(float(c["lat"]))
        self.sp_lon.setValue(float(c["lon"]))
        self.sp_radius.setValue(int(c["radius"]))
        self.ed_filter.setText(c["custom_filter"])
        self.ed_rf_path.setText(c["rf_path"])
        self.tx_path.setText(c["rf_path"])
        self.sp_heard_ttl.setValue(int(c["heard_ttl"]))
        self.sp_max_hops.setValue(int(c["max_hops"]))
        self.sp_cooldown.setValue(float(c["tx_cooldown"]))
        self.sp_max_5m.setValue(int(c["max_tx_5min"]))
        self.sp_is_bcn.setValue(int(c["is_beacon_min"]))
        self.sp_txdelay.setValue(int(c["kiss_txdelay_ms"]))
        self.sp_slottime.setValue(int(c["kiss_slottime_ms"]))
        self.sp_txtail.setValue(int(c["kiss_txtail_ms"]))
        self.cb_digi_mode.setCurrentIndex(int(c["radio_digi_mode"]))
        self.cb_power.setCurrentIndex(int(c["radio_power"]))
        self.sp_tone_gain.setValue(int(c["radio_tone_gain"]))
        self.cb_freq.setCurrentIndex(int(c["radio_freq_idx"]))
        self.cb_rx_modem.setCurrentIndex(int(c["radio_rx_modem"]))
        self.chk_tiles.setChecked(bool(c.get("map_tiles", True)))
        self.chk_tcp_kiss.setChecked(bool(c.get("tcp_kiss_en", True)))
        self.cb_tcp_host.setCurrentText(str(c.get("tcp_kiss_host", "127.0.0.1")))
        self.sp_tcp_port.setValue(int(c.get("tcp_kiss_port", 8001)))
        self.map_widget.use_tiles = bool(c.get("map_tiles", True))
        self.map_widget.set_qth(c["callsign"], float(c["lat"]), float(c["lon"]), recenter=True)

    def _read_ui_into_cfg(self) -> None:
        self.cfg.update({
            "port": self.port_combo.currentText().strip(),
            "baud": int(self.baud_combo.currentText()),
            "callsign": self.ed_call.text().strip().upper(),
            "passcode": self.ed_pass.text().strip(),
            "server": self.ed_server.text().strip(),
            "aprs_port": self.sp_is_port.value(),
            "enable_is": self.chk_enable_is.isChecked(),
            "tx_igate": self.chk_tx_igate.isChecked(),
            "tx_dry_run": self.chk_dry_run.isChecked(),
            "tx_allow": self.ed_tx_allow.text().strip(),
            "lat": self.sp_lat.value(),
            "lon": self.sp_lon.value(),
            "radius": self.sp_radius.value(),
            "custom_filter": self.ed_filter.text().strip(),
            "rf_path": self.ed_rf_path.text().strip(),
            "heard_ttl": self.sp_heard_ttl.value(),
            "max_hops": self.sp_max_hops.value(),
            "tx_cooldown": self.sp_cooldown.value(),
            "max_tx_5min": self.sp_max_5m.value(),
            "is_beacon_min": self.sp_is_bcn.value(),
            "kiss_txdelay_ms": self.sp_txdelay.value(),
            "kiss_slottime_ms": self.sp_slottime.value(),
            "kiss_txtail_ms": self.sp_txtail.value(),
            "radio_digi_mode": self.cb_digi_mode.currentIndex(),
            "radio_power": self.cb_power.currentIndex(),
            "radio_tone_gain": self.sp_tone_gain.value(),
            "radio_freq_idx": self.cb_freq.currentIndex(),
            "radio_rx_modem": self.cb_rx_modem.currentIndex(),
            "map_tiles": self.chk_tiles.isChecked(),
            "tcp_kiss_en": self.chk_tcp_kiss.isChecked(),
            "tcp_kiss_host": self.cb_tcp_host.currentText().strip() or "127.0.0.1",
            "tcp_kiss_port": self.sp_tcp_port.value(),
        })

    def _toggle_connect(self) -> None:
        if self.engine.running:
            self.engine.stop()
            self.btn_connect.setText("Connect")
            self.btn_connect.setObjectName("primaryBtn")
            self.btn_connect.style().polish(self.btn_connect)
            self._append_line("SYS", "Disconnected.")
            return

        self._save_config()
        if self.cfg["enable_is"] and (not self.cfg["callsign"] or not self.cfg["passcode"]):
            QMessageBox.warning(self, "APRS-IS Config", "Enter Callsign and Passcode in the APRS-IS tab first.")
            return
        try:
            self.engine.start(self.cfg)
            self.map_widget.set_qth(self.cfg["callsign"], self.cfg["lat"], self.cfg["lon"])
            self.btn_connect.setText("Disconnect")
            self.btn_connect.setObjectName("dangerBtn")
            self.btn_connect.style().polish(self.btn_connect)
        except Exception as exc:
            QMessageBox.critical(self, "Serial Error", f"Failed to open {self.cfg['port']}:\n{exc}")

    def _apply_pc_settings(self) -> None:
        self._save_config()
        self.engine.update_config(self.cfg)
        self.tx_path.setText(self.cfg["rf_path"])
        if not self.tx_src.text().strip():
            self.tx_src.setText(self.cfg["callsign"])
        self.map_widget.set_qth(self.cfg["callsign"], self.cfg["lat"], self.cfg["lon"])
        self._append_line("SYS", "Saved PC gateway settings (reconnect if toggling APRS-IS login).")

    def _push_radio_cfg(self, save_flash: bool) -> None:
        self._save_config()
        try:
            self.engine.push_radio_timing(self.cfg, save_flash=save_flash)
        except Exception as exc:
            QMessageBox.warning(self, "Radio Config", str(exc))

    def _on_radio_beacon(self) -> None:
        try:
            self.engine.trigger_radio_beacon()
        except Exception as exc:
            QMessageBox.warning(self, "Radio Beacon", str(exc))

    def _calc_passcode(self) -> None:
        call = self.ed_call.text().strip()
        if not call:
            QMessageBox.information(self, "Passcode", "Enter your licensed callsign first.")
            return
        self.ed_pass.setText(str(ki.aprs_passcode(call)))

    def _on_tx_mode_changed(self, idx: int) -> None:
        self.tnc2_widget.setVisible(idx == 0)
        self.raw_widget.setVisible(idx == 1)
        self._update_raw_preview()

    def _fill_raw_from_tnc2(self) -> None:
        try:
            tnc2 = self._compose_tnc2()
            raw = ki.tnc2_to_ax25(tnc2)
            self.raw_hex_edit.setText(raw.hex(" ").upper())
        except Exception as exc:
            QMessageBox.warning(self, "TNC2 Encode", str(exc))

    def _update_raw_preview(self) -> None:
        if self.tx_mode_combo.currentIndex() != 1:
            self.tx_preview_lbl.setText("")
            return
        txt = self.raw_hex_edit.text().strip()
        if not txt:
            self.tx_preview_lbl.setText("Enter hex bytes without FCS")
            return
        try:
            raw = bytes.fromhex(txt.replace(",", " "))
            dec = ki.ax25_to_tnc2(raw)
            dstr = dec[0] if dec else "(non-UI / custom AX.25)"
            self.tx_preview_lbl.setText(f"{len(raw)}/{ki.MAX_DIGI_AX25_BYTES} B  |  {dstr}")
        except Exception as exc:
            self.tx_preview_lbl.setText(f"Invalid hex: {exc}")

    def _compose_tnc2(self) -> str:
        src = (self.tx_src.text().strip() or self.cfg["callsign"]).upper()
        dest = (self.tx_dest.text().strip() or "APZ001").upper()
        path = self.tx_path.text().strip().upper()
        info = self.tx_info.text()
        head = f"{src}>{dest}" + (f",{path}" if path else "")
        return f"{head}:{info}"

    def _on_send_tx(self) -> None:
        if not self.engine.running:
            QMessageBox.warning(self, "Not Connected", "Connect to your UV-5RM serial port first.")
            return
        try:
            if self.tx_mode_combo.currentIndex() == 0:
                self.engine.enqueue_tnc2("MANUAL", self._compose_tnc2())
            else:
                raw = bytes.fromhex(self.raw_hex_edit.text().strip().replace(",", " "))
                self.engine.enqueue_raw_ax25(raw)
        except Exception as exc:
            QMessageBox.warning(self, "Transmit Error", str(exc))

    def _on_packet(self, kind: str, text: str, raw_hex: str, _rec) -> None:
        self._append_line(kind, text, raw_hex)

    def _on_log_msg(self, level: str, msg: str) -> None:
        self._append_line(level, msg)

    def _append_line(self, kind: str, text: str, raw_hex: str = "") -> None:
        entry = (ki.ts(), kind, text, raw_hex)
        self.log_entries.append(entry)
        if len(self.log_entries) > 1500:
            self.log_entries = self.log_entries[-1000:]
        if self._matches_filter(kind):
            self._append_html_entry(entry)

    def _matches_filter(self, kind: str) -> bool:
        f = self.filter_combo.currentIndex()
        if f == 0:
            return True
        if f == 1:
            return kind == "RF RX"
        if f == 2:
            return kind == "RF->IS"
        if f == 3:
            return kind in ("IS->RF", "DRYRUN")
        if f == 4:
            return kind in ("MANUAL", "RAW TX", "TCP TX")
        return True

    def _append_html_entry(self, entry: tuple[str, str, str, str]) -> None:
        tstr, kind, text, raw_hex = entry
        col = {
            "RF RX": "#22c55e",
            "RF->IS": "#f5a623",
            "IS->RF": "#38bdf8",
            "DRYRUN": "#a78bfa",
            "MANUAL": "#fb923c",
            "RAW TX": "#fb923c",
            "TCP TX": "#c084fc",
            "IS BCN": "#94a3b8",
            "ERROR": "#ef4444",
            "WARN": "#eab308",
        }.get(kind, "#cbd5e1")
        esc = text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
        line = f'<span style="color:#64748b">[{tstr}]</span> <span style="color:{col};font-weight:700">{kind:6s}</span> {esc}'
        self.traffic_view.appendHtml(line)
        if self.chk_raw_hex.isChecked() and raw_hex:
            self.traffic_view.appendHtml(
                f'&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;&nbsp;<span style="color:#64748b">HEX: {raw_hex}</span>'
            )

    def _rerender_log(self) -> None:
        self.traffic_view.clear()
        for e in self.log_entries:
            if self._matches_filter(e[1]):
                self._append_html_entry(e)

    def _clear_log(self) -> None:
        self.log_entries.clear()
        self.traffic_view.clear()

    def _export_log(self) -> None:
        path, _ = QFileDialog.getSaveFileName(self, "Export Traffic Log", "hxz_aprs_log.txt", "Text Files (*.txt)")
        if not path:
            return
        with open(path, "w", encoding="utf-8") as f:
            for tstr, kind, text, raw_hex in self.log_entries:
                f.write(f"[{tstr}] {kind:6s} {text}\n")
                if raw_hex:
                    f.write(f"           HEX: {raw_hex}\n")
        self._append_line("SYS", f"Exported {len(self.log_entries)} lines to {path}")

    def _on_status(self, st: dict) -> None:
        self._set_badge(self.b_ser, "SER: ON" if st["serial"] else "SER: OFF", "#22c55e" if st["serial"] else "#64748b")
        self._set_badge(self.b_is, "IS: ON" if st["aprs_is"] else "IS: OFF", "#22c55e" if st["aprs_is"] else "#64748b")
        if st.get("tcp_on"):
            nc = st.get("tcp_clients", 0)
            col = "#f5a623" if nc > 0 else "#22c55e"
            self._set_badge(self.b_tcp, f"KISS:{st.get('tcp_port', 8001)}({nc})", col)
        else:
            self._set_badge(self.b_tcp, "KISS: OFF", "#64748b")
        self._set_badge(self.b_rx, f"RF RX: {st['rf_rx']}", "#22c55e")
        self._set_badge(self.b_gate, f"RF→IS: {st['is_gated']}", "#f5a623")
        self._set_badge(self.b_tx, f"RF TX: {st['rf_tx']}", "#38bdf8")

    def _on_station_updated(self, rec: StationRecord) -> None:
        self.map_widget.update_station(rec)
        self._refresh_heard_table()
        if self.map_widget.selected_call == rec.call:
            self._on_station_selected(rec)

    def _refresh_heard_table(self) -> None:
        now = time.time()
        with self.engine.lock:
            recs = sorted(self.engine.stations.values(), key=lambda r: r.last_ts, reverse=True)
        self.heard_table.setRowCount(len(recs))
        q_lat, q_lon = self.sp_lat.value(), self.sp_lon.value()
        for row, r in enumerate(recs):
            if r.lat is not None and r.lon is not None:
                km, brg = ki.haversine_km_bearing(q_lat, q_lon, r.lat, r.lon)
                dist = f"{km:.1f} km ({km * 0.621371:.1f} mi) {brg:.0f}°"
            else:
                dist = "No pos"
            age = int(now - r.last_ts)
            age_s = f"{age}s" if age < 60 else f"{age // 60}m {age % 60}s"
            vals = [r.call, r.direction, str(r.hops), str(r.count), dist, age_s]
            for col, val in enumerate(vals):
                self.heard_table.setItem(row, col, QTableWidgetItem(val))

    def _on_station_selected(self, rec: StationRecord) -> None:
        q_lat, q_lon = self.sp_lat.value(), self.sp_lon.value()
        lines = [
            f"Callsign : {rec.call}",
            f"Last Mode: {rec.direction}",
            f"Packets  : {rec.count} (hops={rec.hops})",
            f"Last Seen: {time.strftime('%H:%M:%S', time.localtime(rec.last_ts))}",
        ]
        if rec.lat is not None and rec.lon is not None:
            km, brg = ki.haversine_km_bearing(q_lat, q_lon, rec.lat, rec.lon)
            lines.append(f"Coords   : {rec.lat:.5f}, {rec.lon:.5f}")
            lines.append(f"Distance : {km:.2f} km ({km * 0.621371:.2f} mi)")
            lines.append(f"Bearing  : {brg:.0f}°")
            lines.append(f"Trail Pts: {len(rec.trail)}")
        lines.append(f"Path     : {rec.last_path or '(direct)'}")
        lines.append("")
        lines.append("Last Packet:")
        lines.append(rec.last_packet)
        self.station_info.setPlainText("\n".join(lines))

    def _zoom_map(self, delta: int) -> None:
        self.map_widget.zoom = max(4, min(15, self.map_widget.zoom + delta))
        self.map_widget.update()

    def _toggle_tiles(self) -> None:
        self.map_widget.use_tiles = self.chk_tiles.isChecked()
        self.map_widget.update()

    def closeEvent(self, ev) -> None:
        self._save_config()
        self.engine.stop()
        super().closeEvent(ev)


def launch_gui(initial_port: str | None = None) -> None:
    app = QApplication(sys.argv)
    app.setStyleSheet(HXZ_STYLESHEET)
    win = MainWindow(initial_port)
    win.show()
    sys.exit(app.exec())


if __name__ == "__main__":
    launch_gui(sys.argv[1] if len(sys.argv) > 1 else None)
