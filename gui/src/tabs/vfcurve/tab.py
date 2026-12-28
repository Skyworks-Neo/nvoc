"""
VF Curve Tab - Interactive voltage-frequency curve chart with matplotlib,
plus VFP export/import, lock/unlock, and point adjustment controls.
"""

import csv
import os
import time as _time

import tkinter as tk
import customtkinter as ctk
from tkinter import filedialog
from typing import TYPE_CHECKING, Dict, List, Optional, Tuple


if TYPE_CHECKING:
    from src.app import App

from src.widgets.lightweight_controls import (
    ct_button_font,
    LiteButton,
    LiteEntry,
)
from src.parsing import (
    analyze_vfp_offsets,
    group_route_runs,
    load_vfp_deltas,
    route_for_index as _route_for_index,
    write_vfp_points,
)

# ── De-CTk'd panel palette (matches overclock.py / fan_control.py) ──
_PANEL_BG = "#2b2b2b"  # CTk dark frame/scroll background
_TEXT_FG = "#e5e5e5"  # default label text
_TEXT_FG_DIM = "#b3b3b3"  # 'gray70' hints
_FONT_BODY = ("Segoe UI", 11)
_FONT_HEADER = ("Segoe UI", 13, "bold")
_CARD_KW = dict(border_width=1, border_color="#1f4e79", corner_radius=10)
# Line-gap sentinel for the BIOS ladder segments — must be NaN, never None
# (None flips matplotlib onto a categorical axis: ghost tick marks).
_NAN = float("nan")

# ── Multi-curve palette ──
# Per-curve current/default colors. The current/default line styles
# (solid+marker / dashed) are inherited from the original single-curve look.
_CURVE_COLORS = {
    "gpc": {"current": "#00ccff", "default": "#1f4e79"},  # cyan / deep blue
    "xbar": {"current": "#FF8C00", "default": "#7a3d00"},  # bright orange / dark orange
    "msd": {"current": "#B026FF", "default": "#4B0082"},  # bright purple / dark purple
    # Pascal-HBM compute cards (GP100/V100): bank 0's 2nd 80-pt curve is
    # the HBM MEM V/F curve (live A/B: the MEM domain offset hits it).
    "mem": {"current": "#00CC66", "default": "#004D25"},  # bright green / dark green
    # Server Pascal dual-plane (P100 live campaign 2026-09-30): bank 0 =
    # 80 points x 2 planes — A 0..79 PRE-OC (voltage side), B 80..159 OC
    # (frequency side, index = A + 80). The GUI merges them into ONE
    # logical GPC OC curve (the B-plane segment); plane A is kept as the
    # axis authority only, and applies go through the paired-write call.
    "gpc_pre_oc": {"current": "#00ccff", "default": "#1f4e79"},
    "gpc_oc": {"current": "#00CC66", "default": "#004D25"},
    # Blackwell (RTX PRO 6000, 580.173.02): SYS owns a main curve (bank0
    # 383..509, operator-pinned 2026-10-12) — golden hue matches the SYS
    # ext-slot overlay. PWR/UPROC (510..636): identity A/B pending, pink.
    "sys": {"current": "#FFD24D", "default": "#7A6420"},
    "pwr_uproc": {"current": "#FF4D94", "default": "#7A0F3D"},
}
# Display label + private-domain class for the raw-converted prior.
# The third curve's attribution moved twice — HOST → SYS (voltage-lock)
# → MSD, pinned by the bit-5 offset A/B (+200 MHz into the ClkDomains
# bit-5 record shifted every point; the Host MEASURE channel stayed in
# its 825–1350 band) — see ClkVfSegment::domain_hint in nvapi-rs.
# NOTE the bits are DIFFERENT records: domain_bit below is the bit whose
# MEASURE_FREQ reads the live clock for the crosshair. For MSD that is
# bit 21 (the Msd channel — the domain this curve IS): the SYS channel
# (bit 2) co-moves in the same uncore band but reads a DIFFERENT value,
# so sampling bit 2 puts the green cross off the curve (live-seen: bit2
# 2095.8 vs bit21 2070.2 MHz at the same instant). The record whose
# offset WRITE shifts this curve is bit 5 (surfaced as MSD by the CLI's
# WRITE map).
_CURVE_META = {
    "gpc": {"label": "GPC", "class": "graphics", "domain_bit": 0},
    "xbar": {"label": "XBAR", "class": "fabric", "domain_bit": 1},
    "msd": {"label": "MSD", "class": "fabric", "domain_bit": 21},
    # HBM MEM (Pascal-HBM compute cards): class "graphics" = the neutral
    # g(def) prior — no HBM-specific C(def) calibration exists yet, so the
    # raw-converted path uses the base table like GPC.
    "mem": {"label": "MEM", "class": "graphics", "domain_bit": 4},
    # Server Pascal dual-plane planes. The MEASURE bits are unknown (the
    # planes are GPC-physical; rail attribution is still being mapped) —
    # domain_bit stays None so no live crosshair claims a rail. Applies go
    # through the paired-write call, not the raw-converted prior.
    "gpc_pre_oc": {"label": "GPC PRE-OC", "class": "graphics", "domain_bit": None},
    "gpc_oc": {"label": "GPC OC", "class": "graphics", "domain_bit": None},
    # Blackwell unpacks two more main curves: SYS (bank0 383..509,
    # operator-pinned A/B 2026-10-12) and the PWR or UPROC curve
    # (510..636 — range confirmed, identity A/B pending). SYS's MEASURE
    # channel is bit 2 on the older generations, but the MSD lesson (bit 2
    # co-moves in the uncore band at a DIFFERENT value) applies — no
    # verified Blackwell crosshair yet, so domain_bit stays None.
    "sys": {"label": "SYS", "class": "fabric", "domain_bit": None},
    "pwr_uproc": {"label": "PWR/UPROC", "class": "graphics", "domain_bit": None},
}

# ── Unknown-curve support ──
# 50-series (GB10) packs a FOURTH vf_curve the ordinal hint table can't
# name (domain "unknown"). Rather than dropping it, such curves get ids
# "unknown1", "unknown2", … (in segment order) and are displayed like any
# other curve — but with no domain_bit, so no live crosshair / direct read.


def _curve_meta_for(cid: str) -> dict:
    """Meta lookup with a synthesized fallback for unknownN curves."""
    meta = _CURVE_META.get(cid)
    if meta is not None:
        return meta
    label = "UNK" + cid[len("unknown") :] if cid.startswith("unknown") else cid.upper()
    # class "graphics" = neutral g(def) prior; only used for raw conversions.
    return {"label": label, "class": "graphics", "domain_bit": None}


# ClkDomains WRITE-record bit per curve id (the Ada-verified WRITE map —
# the same table the OC tab's clock-offset pager uses). Deliberately
# DISTINCT from _CURVE_META's domain_bit, which is the MEASURE bit: MSD
# measures on bit21 but its offset WRITE record is bit5; MEM measures on
# bit4 but writes on bit2. Used by _reset_vfp to also clear the domain
# GLOBAL offset — curve-point offsets and domain global offsets are
# separate RM storage, so a curve reset alone leaves a global offset
# still shifting the domain.
# The dual-plane GPC OC plane has NO known domain-global WRITE bit (the
# old "mem"→bit2 attribution belonged to the pre-rename mislabel) — no
# global reset is attempted for it.
_CURVE_WRITE_BIT = {"gpc": 0, "xbar": 1, "sys": 3, "msd": 5, "mem": 2}

# Reverse of _CURVE_WRITE_BIT for offset normalization (bit -> curve id).
_WRITE_BIT_TO_CURVE = {bit: cid for cid, bit in _CURVE_WRITE_BIT.items()}


# ── Extended-section domain-current overlays ──
# Each 488B private record carries optional EXT slots (+0x74+0x10*k pairs)
# gated by the record's +0x2C/+0x40 extension markers. The slots pack the
# curve domains that do NOT have their own main record block, ascending:
#   Turing (only GPC as main records): driver fabric relation is
#   table_available=false, so GPC-only tables fail closed unattributed
#   instead of fabricating XBAR/SYS/MSD/HOST labels.
#   Ampere (XBAR promoted to its own #127..253 block): the gpc block is
#   base-only and the XBAR block fills 3 slots = SYS/MSD/HOST.
#   Ada (MSD promoted too): the XBAR block fills 2 slots = SYS/HOST —
#   live A/B: the 35-distinct 225..1335 slot is HOST, not MSD.
# Attribution derives from the segments present in THIS table — never a
# generation table.
_EXT_POOL = ("XBAR", "SYS", "MSD", "HOST")
_EXT_CURVE_COLORS = {
    "XBAR": "#FF8C00",  # same hue as the xbar main curve
    "SYS": "#FFD24D",
    "MSD": "#B026FF",  # same hue as the msd main curve
    "HOST": "#B2E834",
}


def _extract_ext_curves(clk_data) -> List[dict]:
    """Display-only series per populated EXT slot, attributed by layout.

    Returns ``[{"owner", "slot", "label", "volts"(mV), "freqs"(MHz)}, …]``
    sorted by (owner, slot). Labels come from ``_EXT_POOL`` minus every
    domain that has its own main vf_curve segment in this table; slots
    beyond that dynamic roster are dropped — unattributable data stays
    in the CLI's domain_currents instead of being guessed at.
    Plausibility gate: ≥4 points, volt axis 100..2000 mV, freq axis
    10..8000 MHz — wrong-unit or half-zeroed (GCOFF) slot data never
    plots.
    """
    if not isinstance(clk_data, dict):
        return []
    segs = [
        s
        for s in (clk_data.get("segments") or [])
        if isinstance(s, dict) and s.get("kind") == "vf_curve"
    ]
    if not segs:
        return []
    ranges = [
        (
            s.get("bank"),
            int(s.get("start_index", 0)),
            int(s.get("end_index", -1)),
            str(s.get("domain", "?")),
        )
        for s in segs
    ]
    series: Dict[Tuple[str, int], Tuple[List[float], List[float]]] = {}
    for p in clk_data.get("points") or []:
        if not isinstance(p, dict):
            continue
        fs = p.get("domain_freq_mhz")
        vs = p.get("domain_volt_uV")
        if not isinstance(fs, list) or not isinstance(vs, list):
            continue
        bank = p.get("bank")
        try:
            idx = int(p.get("index", -1))
        except (TypeError, ValueError):
            continue
        owner = next((d for b, s, e, d in ranges if b == bank and s <= idx <= e), None)
        if owner is None:
            continue
        for k in range(min(4, len(fs), len(vs))):
            try:
                f = float(fs[k])
                v = float(vs[k])
            except (TypeError, ValueError):
                continue
            if f <= 0 or v <= 0:
                continue  # zeroed slot / GCOFF null: not plottable
            volts, freqs = series.setdefault((str(owner), k), ([], []))
            volts.append(v / 1000.0)
            freqs.append(f)
    out: List[dict] = []
    main_domains = {d for _, _, _, d in ranges}
    # The driver's own ext relation wins when present: fail closed if the
    # table could not derive it (Turing's populated GPC slots are not a
    # fabricated SYS curve), else follow its roster order verbatim.
    if "fabric_relations" in clk_data:
        relations = clk_data.get("fabric_relations")
        if (
            not isinstance(relations, dict)
            or relations.get("table_available") is not True
        ):
            return []
        raw_roster = relations.get("roster")
        if not isinstance(raw_roster, list):
            return []
        roster = [item.upper() for item in raw_roster if isinstance(item, str) and item]
    else:
        # Old pynvoc without the relation block: the pool-minus-mains rule is
        # live-verified for the Ampere/Ada packing (xbar/msd promoted to their
        # own main blocks). A GPC-ONLY table with populated ext slots is the
        # Turing shape — the driver relation is table_available=false there
        # and those slots are NOT a fabric relation, so attribute nothing
        # rather than fabricating XBAR/SYS/MSD/HOST labels.
        gpc_only = bool(series) and all(d == "gpc" for _, _, _, d in ranges)
        if gpc_only:
            return []
        roster = [nm for nm in _EXT_POOL if nm.lower() not in main_domains]
    for (owner, k), (volts, freqs) in series.items():
        label = roster[k] if k < len(roster) else None
        if label is None:
            continue
        if len(volts) < 4:
            continue  # stray records, not a curve
        if min(volts) < 100.0 or max(volts) > 2000.0:
            continue  # unit sanity (µV-as-mV or garbage never plots)
        if min(freqs) < 10.0 or max(freqs) > 8000.0:
            continue
        out.append({
            "owner": owner,
            "slot": k,
            "label": label,
            "volts": volts,
            "freqs": freqs,
        })
    out.sort(key=lambda e: (e["owner"], e["slot"]))
    return out


class _EffectiveCurve:
    """Forward-synthesized effective series for a curve (display only).

    Mirror of the TUI parsing.EffectiveCurve: the private base curve +
    ClkDomains slot-1 µV voltage addend (voltage-axis shift) + slot-0 kHz
    frequency offset. Display-only — never written back into
    _CurveData.frequencies; the editing paths operate on the base axes.
    """

    __slots__ = (
        "curve_id",
        "voltages",
        "freqs",
        "offset_mv",
        "offset_mhz",
        "applicable",
    )

    def __init__(self, curve_id: str):
        self.curve_id = curve_id
        self.voltages: List[float] = []
        self.freqs: List[float] = []
        self.offset_mv = 0.0
        self.offset_mhz = 0.0
        self.applicable = False


def _normalize_domain_offsets(raw) -> dict:
    """pynvoc private-freq-domain info payload -> {curve_id: offsets}.

    Entries carry ``bit`` / ``value_modifiable`` / ``values_kHz`` (an
    8-list: [0] = slot-0 kHz frequency offset, [1] = slot-1 µV voltage
    addend DESPITE the field name — the unit split is normalized here and
    nowhere else). ``value_modifiable`` False entries are dropped (value
    fields not driver data), as are bits outside the WRITE map (measure
    bits like msd's 21 / mem's 4 must never be conflated with their WRITE
    bits 5 / 2).
    """
    if not isinstance(raw, dict) or not raw.get("entries"):
        return {}
    offsets = {}
    for entry in raw["entries"]:
        if not isinstance(entry, dict) or not entry.get("value_modifiable"):
            continue
        try:
            bit = int(entry["bit"])
        except (KeyError, TypeError, ValueError):
            continue
        curve_id = _WRITE_BIT_TO_CURVE.get(bit)
        if curve_id is None:
            continue
        values = entry.get("values_kHz")
        if not isinstance(values, list) or len(values) < 2:
            continue
        try:
            offsets[curve_id] = {
                "slot0_khz": int(values[0] or 0),
                "slot1_uv": int(values[1] or 0),
            }
        except (TypeError, ValueError):
            continue
    return offsets


def _synthesize_effective(curve, offsets: dict) -> _EffectiveCurve:
    """Frontier synthesis: the base curve shifted by its OWN offsets.

    F_eff(v) = F_base(v − slot1); other domains' offsets are silent on
    this frontier (they lift the shared rail's operating point only once
    they exceed this domain's demand — a floor question, not a frontier
    one). Not applicable on zero offsets or degenerate base series
    (Pascal all-zero voltage axis, GCOFF null-filled segment).
    """
    own = offsets.get(curve.curve_id)
    off_mv = (own["slot1_uv"] / 1000.0) if own else 0.0
    off_mhz = (own["slot0_khz"] / 1000.0) if own else 0.0
    eff = _EffectiveCurve(curve.curve_id)
    eff.offset_mv = off_mv
    eff.offset_mhz = off_mhz
    if off_mv == 0.0 and off_mhz == 0.0:
        return eff
    if not any(v > 0 for v in curve.voltages):
        return eff  # Pascal-style all-zero voltage axis: nothing to shift
    if not curve.frequencies or all(f == 0 for f in curve.frequencies):
        return eff  # GCOFF / null-filled segment
    eff.voltages = [v + off_mv for v in curve.voltages]
    eff.freqs = [f + off_mhz for f in curve.frequencies]
    eff.applicable = True
    return eff


def _curve_direct_readable(cid: str) -> bool:
    """Whether the live crosshair must DIRECT-READ this curve's domain.

    True for xbar/msd/mem — curves whose live clock only the private
    MEASURE_FREQ path can see (the dashboard poll has no public clock for
    them). GPC is False even though it has a domain_bit: its operating point
    is fed by the dashboard's public Graphics clock instead. unknownN curves
    have no domain_bit. This single gate replaced the old hardcoded
    ("xbar", "sys") tuple that left the MEM (HBM) curve crosshair-less.
    """
    return cid != "gpc" and _curve_meta_for(cid)["domain_bit"] is not None


def _curve_colors_for(cid: str) -> dict:
    """Color lookup with a fixed fallback palette for unknownN curves
    (light yellow-green current / dark yellow-green default)."""
    return _CURVE_COLORS.get(cid) or {"current": "#B2E834", "default": "#557A1C"}


# ── Curve → VoltRails rail mapping ──
# GPC (and MSD, which has no rail of its own) ride the PRIMARY rail — the
# lowest rail bit, the core rail on every observed platform. XBAR and the
# Pascal-HBM MEM curve are fed by the SECONDARY rail (the next-lowest bit):
# RTX 50-series MSVDD powers the XBAR curve, GP100/GV100's bit-1 rail is the
# HBM MEM rail. Single-rail parts (mobile 4060, mask 0x1) fall back to the
# primary rail for every curve.
_SECONDARY_RAIL_CURVES = ("xbar", "mem", "gpc_oc")


def _has_private_segment(curve) -> bool:
    """True when a private V/F segment backs this curve's points.

    ``source`` is "public" only for the legacy flat public reads and the
    Pascal public-only GPC curve — those have no private table to clear. Every
    other source ("private", "hybrid") does. Test doubles built without a
    ``source`` default to private, matching their ``write_mode``.
    """
    return getattr(curve, "source", "private") != "public"


def _reset_runs(curve, start: int, end: int) -> List[Tuple[str, int, int, int]]:
    """``group_route_runs`` over a visible range with every delta zeroed."""
    routes = [_route_for_index(curve, i) for i in range(start, end + 1)]
    return group_route_runs(routes, [0] * len(routes), start)


def _public_runs_for(curve) -> List[Tuple[int, int]]:
    """Visible (frm, to) runs the PUBLIC table owns on this curve.

    Empty when the curve carries no per-point read (private-only segment, a
    legacy public curve): the whole-bank private clear cannot reach public
    points, but such curves have none to reach.
    """
    writable = getattr(curve, "public_writable", None)
    if not writable:
        return []
    runs = _reset_runs(curve, 0, len(writable) - 1)
    return [(frm, to) for route, frm, to, _d in runs if route == "public"]


def _clear_private_runs(
    native,
    gpu: str,
    bank: int,
    seg_start: int,
    runs: List[Tuple[int, int]],
    class_name: str,
    defaults_mhz: List[float],
) -> Tuple[str, int, bool]:
    """Zero the private points behind VISIBLE-index runs ``[(frm, to), …]``.

    mode-0 (kHz offset 0) per point; when the family rejects it, the
    raw-converted mode-1 clear for that run (delta 0 → the raw f-offset that
    zeroes the effect, ≈ D0 per the g(def) prior). Returns ``(mode, cleared,
    supported)`` with mode "mode-0" / "raw" / "mode-0+raw"; ``supported`` is
    False when the final write reports the family unsupported.
    """
    modes: List[str] = []
    cleared = 0
    for frm, to in runs:
        base = seg_start + frm
        span = to - frm + 1
        try:
            for offset in range(span):
                r = native.set_vfp_point_private(gpu, bank, base + offset, 0, True)
                if isinstance(r, dict) and r.get("supported") is False:
                    raise RuntimeError("private VFP family unsupported")
            cleared += span
            if "mode-0" not in modes:
                modes.append("mode-0")
            continue
        except Exception as exc:
            msg = str(exc).lower()
            if "argument" not in msg and "unsupported" not in msg:
                raise
        raw_deltas = []
        for local in range(frm, to + 1):
            def_mhz = (
                int(round(defaults_mhz[local])) if local < len(defaults_mhz) else 0
            )
            r = native.clk_vf_delta_for_target_mhz(def_mhz, 0.0, class_name)
            d = r.get("delta") if isinstance(r, dict) else None
            raw_deltas.append(int(d) if d is not None else 0)
        r2 = native.set_vfp_range_per_point_private(
            gpu, bank, base, base + len(raw_deltas) - 1, raw_deltas
        )
        if isinstance(r2, dict) and r2.get("supported") is False:
            return ("+".join(modes) if modes else "raw", cleared, False)
        cleared += len(raw_deltas)
        if "raw" not in modes:
            modes.append("raw")
    return "+".join(modes), cleared, True


class _CurveData:
    """One VF curve (GPC/XBAR/MSD) loaded from public or private NVAPI.

    ``voltages``/``frequencies``/``defaults`` are in display units (mV / MHz).
    ``source`` is "public" (GPC via the open VFP interface), "private"
    (any segment from ``query_private_vftable``) or "hybrid" (a private
    segment plus a healthy public read — modern consumer cards).
    ``seg_start``/``seg_end`` are the inclusive private point indices within
    ``bank`` (used for private apply/reset); for the public GPC curve they
    mirror the public index range.

    ``public_writable`` is the per-point editability read off the PUBLIC table
    (index-aligned with ``voltages``): True = the open VFP interface moves that
    point, False = it reads Fixed and only the private table can. ``None`` when
    no trustworthy public read backs the curve. ``write_mode`` is its AGGREGATE
    — "public" when at least one point is publicly writable, "private" when
    none is (private-only segment, public family unsupported, corrupt read, or
    every point Fixed). ``write_mode`` alone is the coarse gate (Shift+Reset,
    console); the per-point route is ``route_for_index``.
    """

    __slots__ = (
        "curve_id",
        "voltages",
        "frequencies",
        "defaults",
        "source",
        "bank",
        "seg_start",
        "seg_end",
        "write_mode",
        "has_fixed",
        "public_writable",
        "effective",
        "current_voltages",
        "grid_shift_mv",
    )

    def __init__(self, curve_id: str):
        self.curve_id = curve_id
        self.voltages: List[float] = []
        self.frequencies: List[float] = []
        self.defaults: List[float] = []
        # Voltage grid the CURRENT series is plotted on. None ⇒ same grid
        # as ``voltages``. Set when a healthy public read rides a shifted
        # grid (live gpc slot-1 volt offset: public = private + offset,
        # 1:1, live-verified on 4060/newer drivers) — the public column is
        # the real-time curve and keeps its OWN x axis; defaults stay on
        # the private grid, index-aligned.
        self.current_voltages: Optional[List[float]] = None
        # Informational: mean(public − private) per-index grid delta (mV)
        # when ``current_voltages`` is set — console reporting only, never
        # a gate (slot-0 / per-point private offsets stack on top and make
        # the frequency column non-uniform, which is fine).
        self.grid_shift_mv: float = 0.0
        self.source = "public"
        self.bank = 0
        self.seg_start = 0
        self.seg_end = 0
        # "public" (open VFP) | "private_mode0" (private freq-kHz offset) |
        # "private_raw_converted" (private mode-1 raw f-offset via g(def))
        self.write_mode = "public"
        self.has_fixed = False
        # Per-point public editability (see the class docstring). None until a
        # healthy public read is adopted; set through mark_public_read so the
        # aggregate stays in step with the list.
        self.public_writable: Optional[List[bool]] = None
        # Synthesized effective series (positive-slot1 display), see
        # _synthesize_effective. None when no offset data was read.
        self.effective: Optional[_EffectiveCurve] = None

    def mark_public_read(self, public_writable: Optional[List[bool]]) -> None:
        """Adopt the public table's per-point editability for this curve.

        ``None`` (or an empty read — no points, nothing to decide) = no
        trustworthy public read: the curve keeps its curve-level ``write_mode``
        and every point routes the old way.
        """
        if not public_writable:
            self.public_writable = None
            return
        self.public_writable = list(public_writable)
        self.has_fixed = any(not w for w in self.public_writable)
        self.write_mode = "public" if any(self.public_writable) else "private"

    def public_read_note(self) -> str:
        """Console suffix naming the per-point class mix, "" when unknown."""
        writable = self.public_writable
        if not writable:
            return ""
        fixed = sum(1 for w in writable if not w)
        if not fixed:
            return ""
        return f", {fixed}/{len(writable)} Fixed"


class VFCurveTab:
    """VF Curve management tab with interactive chart."""

    # ── Chart export directory (relative to GUI project root) ──
    _EXPORT_DIR = "vfp_cache"
    _DEFAULT_AUTO_REFRESH_INTERVAL_MS = 1000
    # vBIOS ladder state — class-level defaults so instances built via
    # __new__ (the test pattern) can call ensure_p0_bounds → _ensure_bios_curve
    # without running __init__. _bios_v_max non-None = the chart data IS the
    # BIOS ladder (upper-bound x array for the current-style line).
    _bios_curve: Optional[dict] = None
    _bios_curve_gpu: Optional[str] = None
    _bios_v_max: Optional[List[float]] = None

    @staticmethod
    def _np():
        """Lazy numpy: only the chart interaction paths need it (~34ms import)."""
        import numpy as np

        return np

    def __init__(self, parent: ctk.CTkFrame, app: "App"):
        self.app = app
        self.frame = parent

        # VF data (in display units: mV and MHz)
        self._voltages: List[float] = []
        self._frequencies: List[float] = []  # current
        self._defaults: List[float] = []  # default_frequency

        # ── Multi-curve state ──
        # One _CurveData per discovered curve (gpc/xbar/msd). _voltages /
        # _frequencies / _defaults above are kept as a live view of the active
        # curve's lists (same object references) so every existing single-curve
        # call site (drag, keyboard, space-key, lock, dashboard poll, tests)
        # continues to operate on the active curve unchanged.
        self._curves: Dict[str, _CurveData] = {}
        self._active_curve: str = "gpc"
        self._curve_visible: Dict[str, bool] = {}
        self._curve_lines: Dict[str, dict] = {}  # curve_id -> {"current","default"}
        # Display-only EXT-slot domain-current overlays (Turing XBAR/SYS/
        # MSD/HOST, Ampere xbar-block SYS/MSD/HOST) — visibility-togglable
        # in the selector, never activatable (no writable points).
        self._domain_curves: List[dict] = []
        self._domain_curve_visible: Dict[str, bool] = {}
        self._curve_selector_row: Optional[tk.Frame] = None
        self._curve_selector_btns: Dict[str, tk.Frame] = {}
        # per-GPU probe of which private write mode each curve supports, so a
        # mode-0 capability probe isn't repeated every refresh.
        self._curve_probe_cache: Dict[str, Dict[str, str]] = {}
        # Monotonic guard so a stale async query doesn't overwrite a newer load.
        self._curve_query_epoch: int = 0
        # Last GPC public-grid shift reported to the console (mV); the
        # auto-refresh rebuilds curves every tick, so the "[GUI] …public
        # grid" line only fires when the shift actually changes.
        self._last_grid_shift_log: Optional[float] = None

        # Selection state  (indices into the data arrays)
        self._sel_start: Optional[int] = None
        self._sel_end: Optional[int] = None

        # Single-point lock state: set of locked point indices
        self._locked_points = set()  # type: Set[int]

        # Frequency lock state (core/memory): (min_mhz, max_mhz)
        self._freq_core_lock = None  # type: Optional[Tuple[int, int]]
        self._freq_mem_lock = None  # type: Optional[Tuple[int, int]]
        self._freq_core_lock_backend = None  # type: Optional[str]
        self._freq_mem_lock_backend = None  # type: Optional[str]

        # Drag state
        self._dragging = False
        self._drag_start_y: Optional[float] = None
        self._drag_orig_freqs = None  # numpy array, created lazily

        # Live point state
        self._live_volt: Optional[float] = None
        self._live_freq: Optional[float] = None
        self._live_elements: list = []
        self._live_hline = None
        self._live_vline = None
        self._live_marker = None
        self._live_text = None
        self._cleaned_up = False
        # x-tick value whose label renders as "Volt/V" (set after each
        # curve load; consumed by the x-axis FuncFormatter in _style_axes)
        self._volt_unit_tick: Optional[float] = None
        self._chart_build_after_id: Optional[str] = None
        self._canvas_resize_after_id = None
        self._canvas_configure_bind_id: Optional[str] = None
        self._mpl_connection_ids: list[int] = []
        # Single resize authority: the canvas's latest <Configure> size,
        # coalesced here and applied once 60ms after the last step (or by
        # on_resize_state_changed's flush during an active window resize).
        self._pending_canvas_wh: Optional[Tuple[int, int]] = None
        self._is_resize_active = False
        # True while a mouse button is held on the chart (point drag /
        # selection drag). The dashboard poll's live-point update is deferred
        # to pending during interaction — its per-second matplotlib blit was
        # contending with the drag's own blit over the cached background,
        # making point drags stutter once per second.
        self._mouse_pressed = False
        self._pending_live_point: Optional[Tuple[Optional[float], Optional[float]]] = (
            None
        )
        self._pending_full_redraw = False
        self._refresh_curve_inflight = False
        self._refresh_curve_pending = False
        self._last_load_ts = 0.0  # dedupes back-to-back refresh chains
        self._auto_refresh_job: Optional[str] = None
        self._auto_refreshing = False
        self._auto_refresh_interval_ms = self._DEFAULT_AUTO_REFRESH_INTERVAL_MS
        self._auto_interval_var = ctk.StringVar(value="1.0")
        self._auto_toggle_btn = None
        # Live crosshair poller — independent of the dashboard poll so its
        # after(0,_on_done) cannot interpose a blit ahead of a mouse-press
        # event in the Tcl queue. The worker writes volt/freq into
        # _live_pending (GIL-safe scalar); this timer picks them up and
        # blits at a low cadence, skipping while the user is interacting.
        self._live_poll_job: Optional[str] = None
        self._live_pending: Tuple[Optional[float], Optional[float]] = (None, None)
        self._live_poll_inflight = False
        # Direct-read inflight guard for xbar/msd live-point polling.
        self._direct_read_inflight = False
        # Crosshair rail voltage (private VoltRails current — the true
        # operating voltage; see _live_poll_tick) + its poll guard. Refreshed
        # once per live tick; None ⇒ fall back to the status-setpoint feed.
        self._rail_volt_mv: Optional[float] = None
        self._rail_volt_inflight = False

        # ── P0 voltage-boundary vertical lines ──
        # Hardware walls (floor = min_hold, ceiling = min(vbios,vrm)) are
        # immutable per-GPU → cached once on first load, never re-queried on
        # subsequent refreshes. The effective wall (light red) is pushed in by
        # the overclock panel after a Volt Limit apply, since it only changes
        # on SET. None = not available / not drawn. All three lines fall
        # inside the curve's voltage range by design — no axis adjustment.
        self._p0_bounds: Optional[dict] = None
        self._p0_bounds_gpu: Optional[str] = None
        # Per-rail bounds: multi-rail parts (Pascal-HBM P100: core + HBM,
        # GB10/50-series: core + MSVDD) carry one p0 dict per rail_bit in the
        # ``p0_rails`` payload. The floor/ceiling/effective lines and the
        # wall-drag handle follow the ACTIVE curve's rail (gpc/msd → primary,
        # xbar/mem → secondary — see _SECONDARY_RAIL_CURVES).
        self._p0_rails: list = []  # raw p0_rails payload
        self._p0_bounds_by_rail: Dict[int, dict] = {}  # rail_bit → bounds dict
        self._p0_effective_by_rail: Dict[int, Optional[float]] = {}  # bit → eff mV
        self._p0_effective_wall_mv: Optional[float] = None  # ACTIVE rail's wall
        # Shift held at the moment the 🔁Reset button was pressed (captured by
        # the <Button-1> binding — Tk button commands carry no modifier state).
        # Shift+Reset clears the WHOLE private bank in one RMW write instead
        # of the per-point segment loop (slow on wide private curves: P100's
        # bank spans ~80–160 points × one escape each).
        self._reset_with_shift = False
        # The light-red effective wall is draggable: a drag moves a *pending*
        # dashed copy (clamp to [floor, ceiling]); on "Apply to GPU" the
        # pending value is written via set_volt_rail_target and the returned
        # effective wall updates the solid line. _p0_rail_bit is the PRIMARY
        # rail (resolved once from the volt_rails descriptor/mask) — the rail
        # the overclock panel's applies target; an active-curve wall apply
        # resolves its own rail via _active_p0_rail_bit().
        self._pending_wall_mv: Optional[float] = None
        self._dragging_wall: bool = False
        self._p0_rail_bit: int = 0
        self._pending_wall_line = None  # animated dashed axvline (blit overlay)
        # vBIOS GPU Boost 2.0 ladder (Maxwell/Kepler) — read-only overlay.
        # Queried once per GPU alongside the P0 bounds: the image read is a
        # multi-escape loop and the ROM is immutable under a session.
        self._bios_curve: Optional[dict] = None
        self._bios_curve_gpu: Optional[str] = None
        # Wall-drag handle: a triangle in the top figure margin (above the
        # axes) whose tip points down at the wall line. Clicks on it have
        # inaxes=None (it's outside the axes), so they never reach the
        # point-select logic — zero interference with curve editing.
        self._wall_handle = None  # animated Polygon patch (blit overlay)

        # ── P0 bind handles (melonVolt payload slots 1..3) ──
        # Ceiling triangle (top margin, dark red) writes slots 1+2 so the
        # VBIOS wall and VRM wall both move to the dragged value — that min
        # IS the P0 ceiling. Floor triangle (bottom margin, dark red) writes
        # slot 3 (VMIN/min-hold), clamped to >= 450 mV like the max side.
        # Pending values are mV; offsets derive from the per-rail baselines
        # (status wall − control offset) captured at p0-bounds load.
        self._pending_ceiling_mv: Optional[float] = None
        self._pending_floor_mv: Optional[float] = None
        self._dragging_ceiling: bool = False
        self._dragging_floor: bool = False
        self._ceiling_handle = None  # static Polygon (figure margin)
        self._floor_handle = None  # static Polygon (figure margin)
        self._p0_ceiling_vline = None  # solid indicator; follows the drag
        self._p0_floor_vline = None  # solid indicator; follows the drag
        self._volt_slots_by_rail: Dict[int, tuple] = {}
        self._volt_walls_by_rail: Dict[int, tuple] = {}

        # ── Top: chart area (controls row + plot) ──
        self._chart_area = tk.Frame(self.frame, bg=_PANEL_BG)
        self._chart_area.pack(fill="x", expand=False, padx=10, pady=(10, 5))

        chart_top = tk.Frame(self._chart_area, bg=_PANEL_BG)
        chart_top.pack(fill="x", pady=(0, 4))
        tk.Label(
            chart_top,
            text="📈 VF Curve",
            font=_FONT_HEADER,
            bg=_PANEL_BG,
            fg="#aaccff",
        ).pack(side="left", padx=8)

        io_row = tk.Frame(chart_top, bg=_PANEL_BG)
        io_row.pack(side="left", padx=(12, 0))
        LiteButton(io_row, text="📤Export", width=75, command=self._export_vfp).pack(
            side="left", padx=(0, 4)
        )
        LiteButton(io_row, text="📥Import", width=75, command=self._import_vfp).pack(
            side="left", padx=(0, 4)
        )
        reset_btn = LiteButton(
            io_row,
            text="🔁Reset",
            width=75,
            fg_color="#c0392b",
            hover_color="#96281b",
            command=self._reset_vfp,
        )
        # Shift+Reset → whole-bank private reset (one RMW, the
        # reset-private-vftable-offset path) instead of the per-point
        # segment clear. Tk button commands carry no modifier state, so
        # capture it on the press binding that fires before the command.
        reset_btn.bind("<Button-1>", self._on_reset_button_press, add="+")
        reset_btn.pack(side="left")

        auto_row = tk.Frame(chart_top, bg=_PANEL_BG)
        auto_row.pack(side="right")
        self._auto_toggle_btn = LiteButton(
            auto_row, text="▶ Auto", width=82, command=self._toggle_auto_refresh
        )
        self._auto_toggle_btn.pack(side="left", padx=(0, 8))
        tk.Label(
            auto_row, text="Refresh:", font=_FONT_BODY, bg=_PANEL_BG, fg=_TEXT_FG
        ).pack(side="left", padx=(0, 4))
        auto_interval_entry = LiteEntry(
            auto_row,
            textvariable=self._auto_interval_var,
            width=5,
            min_px=52,
            justify="right",
        )
        auto_interval_entry.pack(side="left", padx=(0, 2))
        tk.Label(
            auto_row, text="s", font=_FONT_BODY, bg=_PANEL_BG, fg=_TEXT_FG_DIM
        ).pack(side="left")
        auto_interval_entry.bind("<Return>", self._on_auto_interval_changed)
        auto_interval_entry.bind("<FocusOut>", self._on_auto_interval_changed)

        self._chart_frame = ctk.CTkFrame(self._chart_area)
        self._chart_frame.pack(fill="both", expand=True)

        # ── Per-curve selector row (below the chart, above the toolbar) ──
        # Only packed when more than one curve is discovered (see _rebuild_selector).
        self._curve_selector_host = tk.Frame(self.frame, bg=_PANEL_BG)

        # Schedule heavy chart init (and matplotlib import) to occur after UI starts
        self._chart_build_after_id = self.app.after(50, self._build_chart_if_alive)

        # ── Chart toolbar ──
        toolbar = tk.Frame(self.frame, bg=_PANEL_BG)
        toolbar.pack(fill="x", padx=10, pady=(0, 5))
        LiteButton(
            toolbar, text="🔄 Refresh Curve", width=140, command=self._refresh_curve
        ).pack(side="left", padx=5)
        LiteButton(
            toolbar, text="↩ Undo Drag Edit", width=140, command=self._undo_drag
        ).pack(side="left", padx=5)
        LiteButton(
            toolbar, text="🗑 Clear Selection", width=130, command=self._clear_selection
        ).pack(side="left", padx=5)
        LiteButton(
            toolbar,
            text="✅ Apply to GPU",
            width=130,
            fg_color="#1a6b2a",
            hover_color="#145220",
            command=self._apply_adj,
        ).pack(side="left", padx=5)
        tk.Label(toolbar, text="API:", font=_FONT_BODY, bg=_PANEL_BG, fg=_TEXT_FG).pack(
            side="left", padx=(10, 2)
        )
        self.freq_lock_api_var = ctk.StringVar(value="NVAPI")
        self.freq_lock_api_menu = ctk.CTkOptionMenu(
            toolbar,
            values=["NVAPI", "NVML"],
            variable=self.freq_lock_api_var,
            width=84,
            height=28,
            anchor="center",
            font=ct_button_font(toolbar),
        )
        self.freq_lock_api_menu.pack(side="left", padx=(0, 5))

        # ── Bottom half: host for the autoscan section ──
        self.autoscan_host = tk.Frame(self.frame, bg=_PANEL_BG)
        self.autoscan_host.pack(fill="both", expand=True, padx=10, pady=(0, 10))

        # ── State vars kept for logic compatibility (Point-Adj / lock UIs
        # removed: chart drag/wheel/space covers those operations) ──
        self.adj_start_var = ctk.StringVar(value="0")
        self.adj_end_var = ctk.StringVar(value="0")
        self.adj_delta_var = ctk.StringVar(value="0")
        self.lock_point_var = ctk.StringVar(value="55")
        self.lock_voltage_var = ctk.BooleanVar(value=False)
        self.core_lock_min_var = ctk.StringVar(value="0")
        self.core_lock_max_var = ctk.StringVar(value="0")
        self.mem_lock_min_var = ctk.StringVar(value="0")
        self.mem_lock_max_var = ctk.StringVar(value="0")

    # ────────────────────────────────────────────
    # Chart setup
    # ────────────────────────────────────────────
    def _fs(self, size: float) -> float:
        """Chart font size in points, boosted on floor-boosted displays
        (see ``_font_boost`` in ``_build_chart``). No-op elsewhere."""
        return size * getattr(self, "_font_boost", 1.0)

    @staticmethod
    def _chart_height_in(font_boost: float) -> float:
        """Figure height in inches for the display class: the original
        1.7in band on native ≥125% screens, the compensated 2.4in plot on
        100% displays the UI-scale floor lifted (font_boost > 1)."""
        return 2.4 if font_boost > 1.0 else 1.7

    def _build_chart_if_alive(self):
        self._chart_build_after_id = None
        if self._cleaned_up:
            return
        try:
            if not self._chart_frame.winfo_exists():
                return
        except Exception:
            return
        # Don't import matplotlib on the UI thread while the background warm-up
        # (font cache build) is still running — retry shortly instead.
        mpl_ready = getattr(self.app, "_mpl_ready", None)
        if mpl_ready is not None and not mpl_ready.is_set():
            self._chart_build_after_id = self.app.after(100, self._build_chart_if_alive)
            return
        self._build_chart(self._chart_frame)

    @staticmethod
    def _get_screen_dpi_scale(widget) -> float:
        """Return the effective DPI scaling factor of the screen hosting *widget*.

        On Windows at 150% scaling the physical DPI reported by Tk is ~144.
        We normalise against 96 (100% baseline) so the chart figure dpi
        grows proportionally and the canvas always fills its allocated space.
        """
        try:
            screen_dpi = widget.winfo_fpixels("1i")
            if screen_dpi < 90:
                screen_dpi = 96.0
            return screen_dpi / 96.0
        except Exception:
            return 1.0

    def _build_chart(self, parent: ctk.CTkFrame):
        """Create the matplotlib figure embedded in customtkinter."""
        if self._cleaned_up or getattr(self, "canvas", None) is not None:
            return

        # Lazy import matplotlib to avoid blocking GUI startup
        import matplotlib

        matplotlib.use("Agg")  # non-interactive backend; we blit to Tk manually
        from matplotlib.backends.backend_tkagg import FigureCanvasTkAgg
        from matplotlib.figure import Figure

        try:
            # Chart density keys off the app's OWN floor package, not CTk's
            # widget scaling: the widget/window half of the 100%-display
            # floor was reverted (de-CTk'd panels draw point-sized fonts
            # CTk scaling can't move — inflating the chrome only made big
            # buttons around small text), while the chart keeps its floored
            # look (see App._apply_min_ui_scale).
            scale = self.app._effective_ui_scale()
        except Exception:
            scale = self._get_screen_dpi_scale(self.app)
        fig_dpi = max(72, round(100 * scale))
        # Matplotlib's Tk backend applies its own device-pixel-ratio on top
        # of the figure dpi (fpixels/96; 2.0 on this 192-dpi Xft session).
        # Pass the dpi already divided by that ratio so the effective dpi
        # stays fig_dpi instead of being doubled. No-op where the backend
        # does not scale (Windows keeps its established behavior).
        fig_dpi_arg = fig_dpi
        try:
            ratio = max(1.0, float(self.app._matplotlib_dpi_ratio()))
            fig_dpi_arg = max(48, round(fig_dpi / ratio))
        except Exception:
            pass

        # Size the figure to the frame's REAL allocated width from the
        # start. The old hardcoded 9-inch build rendered a 9in×dpi-wide
        # canvas inside a much wider slot until the debounced resize
        # correction landed — the one-frame "wrong flat proportions, then
        # it re-renders right" flash on high-DPI screens.
        parent.update_idletasks()
        frame_w_px = parent.winfo_width()
        fig_w_in = frame_w_px / fig_dpi if frame_w_px > 80 else 9.0
        # Chart text boost: point fonts already scale with the figure dpi,
        # but on floor-boosted displays (100% screens raised to 1.25) the
        # proportional size still reads small next to the floored UI text.
        # Boost chart fonts by the same ratio the UI floor introduced — a
        # no-op on native ≥125% screens (their approved look is untouched).
        try:
            os_factor = max(0.5, self.app._os_dpi_factor())
        except Exception:
            os_factor = scale
        self._font_boost = max(1.0, scale / os_factor)
        # Height belongs to the same floor package as the font boost: the
        # 1.7in base is the approved look on native ≥125% screens, the
        # taller 2.4in plot (roomier band next to the boosted fonts and UI)
        # is for 100% displays the floor lifted — it must NOT leak onto
        # native high-DPI screens (the "too tall" 4K/2K regression).
        self.fig = Figure(
            figsize=(fig_w_in, self._chart_height_in(self._font_boost)),
            dpi=fig_dpi_arg,
        )
        self.fig.patch.set_facecolor("#2b2b2b")
        self.ax = self.fig.add_subplot(111)
        # y tick labels are back OUTSIDE the spine — left margin fits the
        # GHz numbers ("0.5", "1.0") plus a little headroom so the digits
        # never kiss the frame edge
        self.fig.subplots_adjust(left=0.062, right=0.995, top=0.92, bottom=0.12)
        self._style_axes()

        # Placeholder text
        self.ax.text(
            0.5,
            0.5,
            'Click  "Refresh Curve"  to load VF data',
            transform=self.ax.transAxes,
            ha="center",
            va="center",
            color="#888888",
            fontsize=self._fs(9),
        )

        self.canvas = FigureCanvasTkAgg(self.fig, master=parent)
        self.canvas.get_tk_widget().pack(fill="both", expand=True)

        # Allow the canvas widget to receive keyboard events
        tk_widget = self.canvas.get_tk_widget()
        tk_widget.configure(takefocus=True)
        tk_widget.bind("<Enter>", lambda e: tk_widget.focus_set())
        tk_widget.bind("<space>", self._on_space_key)

        # ── Keyboard navigation bindings ──
        tk_widget.bind("<Left>", self._on_key_left)
        tk_widget.bind("<Right>", self._on_key_right)
        tk_widget.bind("<Up>", self._on_key_up)
        tk_widget.bind("<Down>", self._on_key_down)
        # Tab / Shift-Tab  (return "break" to prevent focus from leaving canvas)
        tk_widget.bind("<Tab>", self._on_key_tab)
        tk_widget.bind("<Shift-Tab>", self._on_key_shift_tab)
        # ── Mouse wheel frequency adjustment ──
        tk_widget.bind("<MouseWheel>", self._on_mousewheel)
        tk_widget.bind("<Button-4>", self._on_mousewheel)
        tk_widget.bind("<Button-5>", self._on_mousewheel)

        # ── Single resize authority ──
        # matplotlib binds the canvas's <Configure> to its own resize()
        # handler, which re-renders on EVERY layout step — a tab entry or
        # window resize fired 3-4 full Agg renders as the geometry settled
        # (measured: sizes 200→170→300, one draw each). Strip that handler
        # and route canvas resizes through ONE debounced apply instead; the
        # 60ms coalesce costs nothing at startup (no size steps before the
        # first show) and collapses resize storms into a single redraw.
        self.canvas._tkcanvas.unbind("<Configure>")
        self._canvas_configure_bind_id = self.canvas._tkcanvas.bind(
            "<Configure>", self._on_canvas_configure
        )

        # Plot line references (created on first data load)
        self._line_current = None
        self._line_default = None
        self._sel_rect = None  # selection highlight
        self._sel_points = None  # selected point markers
        self._key_redraw_after_id = None  # deferred full redraw after key/wheel edits

        # Connect mouse events
        self._mpl_connection_ids = [
            self.canvas.mpl_connect("button_press_event", self._on_mouse_press),
            self.canvas.mpl_connect("button_release_event", self._on_mouse_release),
            self.canvas.mpl_connect("motion_notify_event", self._on_mouse_move),
        ]

        # Blitting: cache the static background after every full draw so
        # per-second live-point updates and fast curve edits only repaint
        # their own artists (~2x cheaper than a full-figure Agg render).
        self._blit_bg = None
        self._mpl_connection_ids.append(
            self.canvas.mpl_connect("draw_event", self._on_canvas_draw)
        )

        # Data may have loaded before the chart existed — draw it now.
        if self._pending_full_redraw or self._voltages:
            self._pending_full_redraw = False
            self._redraw()

        # Prebuild path: the tab page may not be laid out at construction
        # time, so the figure kept the 9-inch fallback width. Correct as
        # soon as the canvas has a real size — both right away (event-loop
        # turn) and on <Map> (tab first shown later); the size-delta guard
        # in _apply_canvas_size makes whichever fires second a no-op.
        def _snap_to_mapped_size() -> None:
            if self._cleaned_up:
                return

            def snap() -> None:
                if self._cleaned_up or not self._chart_frame.winfo_ismapped():
                    return
                widget = self.canvas.get_tk_widget()
                w, h = widget.winfo_width(), widget.winfo_height()
                if w > 1 and h > 1:
                    self._pending_canvas_wh = (w, h)
                    self._apply_canvas_size()

            self.app.after(0, snap)

        if frame_w_px <= 80:
            parent.after(0, _snap_to_mapped_size)
            parent.bind("<Map>", lambda _e: _snap_to_mapped_size(), add="+")

        # The selector row couldn't pack before the chart existed (its host
        # uses after=self._chart_area, which needs the chart area mapped).
        self._rebuild_selector()

    def _animated_artists(self):
        """Artists managed outside the static background (blit overlay)."""
        artists = []
        if self._line_current is not None:
            artists.append(self._line_current)
        if self._sel_rect is not None:
            artists.append(self._sel_rect)
        if self._sel_points is not None:
            artists.append(self._sel_points)
        if self._pending_wall_line is not None:
            artists.append(self._pending_wall_line)
        # NOTE: _wall_handle is NOT animated — it lives in the figure margin
        # above ax.bbox, which the blit overlay cannot repaint. It is static,
        # repainted on each full _redraw.
        for el in self._live_elements:
            artists.append(el)
        return artists

    def _on_canvas_draw(self, _event):
        if self._cleaned_up or self.ax is None:
            return
        # Skip the post-draw overlay blit while a mouse button is held: it
        # contends with the drag's own blit over the cached background and, if
        # it lands in the Tcl queue ahead of a pending press, delays the click.
        # The drag/release path re-establishes the overlay as needed.
        if self._mouse_pressed or self._dragging:
            return
        try:
            # Full draw finished: static content is in the buffer; cache it,
            # then paint the animated artists on top (they were skipped).
            self._blit_bg = self.canvas.copy_from_bbox(self.ax.bbox)
            overlay_changed = False
            for artist in self._animated_artists():
                if getattr(artist, "get_visible", lambda: True)():
                    self.ax.draw_artist(artist)
                    overlay_changed = True
            if overlay_changed:
                self.canvas.blit(self.ax.bbox)
        except Exception:
            self._blit_bg = None

    def _blit_animated(self):
        """Repaint only the animated artists over the cached background."""
        if self._blit_bg is None or self._cleaned_up:
            self.canvas.draw_idle()  # no valid background: full redraw
            return
        try:
            self.canvas.restore_region(self._blit_bg)
            for artist in self._animated_artists():
                if getattr(artist, "get_visible", lambda: True)():
                    self.ax.draw_artist(artist)
            self.canvas.blit(self.ax.bbox)
        except Exception:
            self._blit_bg = None
            self.canvas.draw_idle()

    def _on_canvas_configure(self, event):
        """Canvas <Configure>: record the latest size and coalesce.

        This is the ONLY figure-size writer (matplotlib's own Configure
        handler was stripped — see _build_chart). Layout settles in 2-3
        steps; applying once 60ms after the last step renders once instead
        of per-step. During an active window resize the apply is deferred
        to on_resize_state_changed's flush.
        """
        if self._cleaned_up or not hasattr(self, "fig") or not hasattr(self, "canvas"):
            return
        if not self._chart_frame.winfo_ismapped():
            return
        wh = (max(1, int(event.width)), max(1, int(event.height)))
        if wh == getattr(self, "_pending_canvas_wh", None):
            return
        self._pending_canvas_wh = wh

        if self._is_resize_active:
            return

        if self._canvas_resize_after_id is not None:
            try:
                self.app.after_cancel(self._canvas_resize_after_id)
            except Exception:
                pass
        self._canvas_resize_after_id = self.app.after(60, self._apply_canvas_size)

    def _apply_canvas_size(self):
        """Apply the coalesced canvas size to the figure — one redraw."""
        self._canvas_resize_after_id = None
        wh = getattr(self, "_pending_canvas_wh", None)
        self._pending_canvas_wh = None
        if wh is None or self._cleaned_up:
            return
        if not hasattr(self, "fig") or not hasattr(self, "canvas"):
            return
        width, height = wh
        if width <= 0 or height <= 0 or not self._chart_frame.winfo_ismapped():
            return

        dpi = self.fig.get_dpi()
        cur_w, cur_h = self.fig.get_size_inches()
        if abs(width / dpi - cur_w) * dpi < 2 and abs(height / dpi - cur_h) * dpi < 2:
            return

        self._blit_bg = None  # stale background: size changed
        # matplotlib's own canvas-size applier: set_size_inches + photo
        # reconfigure + redraw in one step (forward=False — the widget size
        # is the authority here, not the figure's).
        if hasattr(self.canvas, "_resize_figure_for_canvas_size"):
            self.canvas._resize_figure_for_canvas_size(width, height)
        else:  # older matplotlib without the helper
            self.fig.set_size_inches(width / dpi, height / dpi)
            self.canvas.draw_idle()
        # Support-log the live chart plane: turns "chart flat/small on
        # screen X" reports into a one-line post-mortem (dpi carries the
        # effective scale the chart actually rendered at).
        console = getattr(self.app, "console", None)
        if console is not None:
            console.mirror(
                f"chart resize: canvas={width}x{height}px dpi={dpi:g} "
                f"fig_px=({round(width / dpi * dpi)}x{round(height / dpi * dpi)})"
            )

    def _style_axes(self):
        from matplotlib.ticker import FuncFormatter

        ax = self.ax
        ax.set_facecolor("#1e1e1e")
        # axis labels one size smaller; ticks relabeled in V / GHz so the
        # numbers stay short (0.5 / 0.6 / ... and 0.5 / 1 / 1.5 / ...) —
        # plot data itself stays in mV / MHz
        # y-axis unit caption hugs the spine's RIGHT side at the axis top
        # (extending left would push it out of the figure)
        ax.text(
            0.0,
            1.02,
            "f/GHz",
            transform=ax.transAxes,
            ha="left",
            va="bottom",
            color="#e08020",
            fontsize=self._fs(7),
        )

        # one decimal on BOTH axes (0.5 / 1.0 / 1.5 ...) — uniform columns.
        # NOTE: with a FuncFormatter attached, matplotlib regenerates tick
        # TEXT on every draw, so the "Volt/V" unit caption must come FROM
        # the formatter itself — a later set_text() on the label would be
        # silently overwritten (color survives, text doesn't).
        def x_format(v, _pos):
            if self._volt_unit_tick is not None and v == self._volt_unit_tick:
                return "Volt/V"
            return f"{v / 1000.0:.1f}"

        ax.xaxis.set_major_formatter(FuncFormatter(x_format))
        ax.yaxis.set_major_formatter(FuncFormatter(lambda v, _pos: f"{v / 1000.0:.1f}"))
        # tick marks grow INWARD from the spines (direction="in"); the
        # numbers stay outside, so each axis reads number + inward bar
        ax.tick_params(colors="#cccccc", labelsize=self._fs(6), direction="in")
        for spine in ax.spines.values():
            spine.set_color("#555555")
        ax.grid(True, color="#333333", linewidth=0.5, alpha=0.7)

    # ────────────────────────────────────────────
    # Data loading
    # ────────────────────────────────────────────

    def _start_auto_refresh(self) -> None:
        if self._auto_refreshing:
            return
        self._auto_refreshing = True
        if self._auto_toggle_btn is not None:
            self._auto_toggle_btn.configure(text="⏸ Pause")
        self._schedule_next_auto_refresh()

    def _stop_auto_refresh(self) -> None:
        self._auto_refreshing = False
        if self._auto_toggle_btn is not None:
            self._auto_toggle_btn.configure(text="▶ Auto")
        if self._auto_refresh_job:
            try:
                self.app.after_cancel(self._auto_refresh_job)
            except Exception:
                pass
            self._auto_refresh_job = None

    def cleanup(self) -> None:
        """Release matplotlib resources."""
        self._cleaned_up = True

        if self._chart_build_after_id is not None:
            try:
                self.app.after_cancel(self._chart_build_after_id)
            except Exception:
                # Best-effort cleanup: callback may already be canceled or app may be shutting down.
                pass
            self._chart_build_after_id = None

        if self._canvas_resize_after_id is not None:
            try:
                self.app.after_cancel(self._canvas_resize_after_id)
            except Exception:
                # Best-effort cleanup: timer may already be canceled/destroyed during teardown.
                pass
            self._canvas_resize_after_id = None

        if self._key_redraw_after_id is not None:
            try:
                self.app.after_cancel(self._key_redraw_after_id)
            except Exception:
                pass
            self._key_redraw_after_id = None

        self._stop_auto_refresh()
        self.stop_live_poll()

        if self._canvas_configure_bind_id is not None:
            try:
                tkcanvas = self.canvas._tkcanvas
                tkcanvas.unbind("<Configure>", self._canvas_configure_bind_id)
                # matplotlib's own handler was stripped at build time —
                # restore it so a later re-entrancy still resizes.
                tkcanvas.bind("<Configure>", self.canvas.resize)
            except Exception:
                # Best-effort teardown: widget/bind may already be gone during shutdown.
                pass
            self._canvas_configure_bind_id = None

        canvas = getattr(self, "canvas", None)
        for cid in self._mpl_connection_ids:
            try:
                if canvas is not None:
                    canvas.mpl_disconnect(cid)
            except Exception:
                # Best-effort cleanup: callback may already be disconnected or canvas invalid during shutdown.
                pass
        self._mpl_connection_ids.clear()

        self._live_elements.clear()
        self._live_hline = None
        self._live_vline = None
        self._live_marker = None
        self._live_text = None

        self._line_current = None
        self._line_default = None
        self._sel_rect = None
        self._sel_points = None
        self._pending_wall_line = None
        self._wall_handle = None

        if canvas is not None:
            try:
                canvas.get_tk_widget().destroy()
            except Exception:
                # Best-effort cleanup: widget may already be destroyed during shutdown.
                pass
            try:
                canvas._tkphoto = None
            except Exception:
                # Best-effort teardown: ignore backend-specific cleanup failures.
                pass
            self.canvas = None

        fig = getattr(self, "fig", None)
        if fig is not None:
            try:
                fig.clear()
            except Exception:
                # Best-effort cleanup: figure may already be disposed during shutdown.
                pass
            self.fig = None
        self.ax = None

    def _toggle_auto_refresh(self) -> None:
        if self._auto_refreshing:
            self._stop_auto_refresh()
        else:
            self._start_auto_refresh()

    def _on_auto_interval_changed(self, _event: object = None) -> None:
        try:
            secs = float(self._auto_interval_var.get())
            secs = max(0.2, min(60.0, secs))
            self._auto_refresh_interval_ms = int(secs * 1000)
            self._auto_interval_var.set(f"{secs:.1f}")
        except ValueError:
            self._auto_interval_var.set(f"{self._auto_refresh_interval_ms / 1000:.1f}")

        if self._auto_refreshing:
            self._schedule_next_auto_refresh()

    def _schedule_next_auto_refresh(self) -> None:
        if not self._auto_refreshing:
            return
        if self._auto_refresh_job:
            try:
                self.app.after_cancel(self._auto_refresh_job)
            except Exception:
                pass
        self._auto_refresh_job = self.app.after(
            self._auto_refresh_interval_ms, self._auto_refresh_tick
        )

    def _auto_refresh_tick(self) -> None:
        self._auto_refresh_job = None
        if not self._auto_refreshing:
            return

        # Skip the VFP RM-escape query during a resize drag: it is a heavier
        # sweep than the status poll and also contends with DWM at the driver
        # level. Re-arm; resize end re-renders from cached points.
        if self._is_resize_active:
            self._schedule_next_auto_refresh()
            return

        if self.app.selected_gpu_target() is None:
            self._schedule_next_auto_refresh()
            return

        if self._refresh_curve_inflight:
            self._schedule_next_auto_refresh()
            return

        try:
            current_tab = self.app.tabview.get()
            if not str(current_tab).endswith("VF Curve"):
                self._schedule_next_auto_refresh()
                return
        except Exception:
            pass

        self._refresh_curve(force=True)

    def _refresh_curve(self, force: bool = False):
        """Query VFP points (public GPC + private XBAR/MSD) then load+plot.

        ``force`` bypasses the 2.5 s back-to-back dedup gate — the auto-refresh
        timer uses it so a sub-2.5 s interval (the default is 1.0 s) keeps
        ticking instead of stalling on the gate and never rescheduling.
        """
        # Teardown guard: after cleanup() the matplotlib canvas/figure are
        # gone. An inflight worker may still complete and re-arm this chain
        # via after(0,_refresh_curve) — short-circuit instead of touching
        # freed resources or submitting new work to a shutting-down runner.
        if self._cleaned_up:
            self._refresh_curve_inflight = False
            self._refresh_curve_pending = False
            return
        if self._refresh_curve_inflight:
            self._refresh_curve_pending = True
            return
        # A just-loaded curve is still current: skip the duplicate query
        # when two refresh chains fire back-to-back (e.g. tab entry +
        # post-PPAB-enable refresh). Manual/auto timer passes force=True.
        if not force and _time.monotonic() - self._last_load_ts < 2.5:
            return

        gpu = self.app.selected_gpu_target()
        if gpu is None:
            self.app.console.append("[GUI] No GPU selected.\n")
            return

        self._refresh_curve_inflight = True
        if not self._auto_refreshing:
            self.app.console.append("[GUI] Querying VF curve via pynvoc...\n")

        # Epoch guard: a newer refresh must not be overwritten by a stale one.
        epoch = self._curve_query_epoch + 1
        self._curve_query_epoch = epoch

        def _worker():
            gpc_points = None
            gpc_err = None
            clk_data = None
            try:
                gpc_points = self.app.backend.query_public_vftable(gpu)
            except Exception as exc:
                gpc_err = str(exc)
            try:
                clk_data = self.app.backend.query_private_vftable(gpu)
            except Exception:
                clk_data = None
            # ClkDomains offsets (slot0 kHz / slot1 µV readback) feed the
            # effective-curve synthesis; best-effort like the others.
            domain_info = None
            try:
                domain_info = self.app.backend.query_private_freq_domain_info(gpu)
            except Exception:
                domain_info = None
            self.app.after(
                0,
                lambda: self._on_multi_query_done(
                    epoch, gpu, gpc_points, gpc_err, clk_data, domain_info
                ),
            )

        self.app.run_background("vfcurve-refresh", _worker)

    def _on_multi_query_done(
        self, epoch, gpu, gpc_points, gpc_err, clk_data, domain_info=None
    ):
        self._refresh_curve_inflight = False
        # After cleanup() the figure/canvas are gone — drop the result and
        # do NOT re-arm the refresh chain, or a late worker would re-submit
        # into a shutting-down GuiTaskRunner (RuntimeError / join extension).
        if self._cleaned_up:
            self._refresh_curve_pending = False
            return
        # Stale worker (a newer refresh superseded this one): drop silently.
        if epoch != self._curve_query_epoch:
            # A refresh requested while this one was inflight (notably the
            # reload fired by a GPU switch) still needs to run — consume
            # the pending flag here, or it would linger forever.
            if self._refresh_curve_pending:
                self._refresh_curve_pending = False
                self.app.after(0, lambda: self._refresh_curve(force=True))
            return

        public_unsupported = gpc_err is not None and (
            "not supported" in gpc_err.lower() or "no implementation" in gpc_err.lower()
        )
        built = self._build_curves(
            gpu, gpc_points, gpc_err, public_unsupported, clk_data, domain_info
        )
        if not built:
            # No curve on THIS GPU. When the GPU genuinely has no V/F
            # interface (open family rejected AND no private segments),
            # the previous GPU's curve must leave the chart; a transient
            # error keeps the current display (same-GPU refresh blip).
            # The legacy generations error out in various ways ("not
            # supported" but also plain failures), so the fallback fires on
            # the no-interface verdicts — _show_bios_fallback keeps the
            # verdict message when this GPU has no ladder table.
            no_vf_interface = public_unsupported or (
                gpc_err is None
                and not gpc_points
                and not (clk_data and clk_data.get("segments"))
            )
            if no_vf_interface:
                self._clear_curve_display("No VF curve on this GPU")
                if public_unsupported:
                    self.app.console.append(
                        "[GUI] VF curve not supported on this GPU.\n"
                    )
                else:
                    self.app.console.append("[GUI] VFP query failed.\n")
                # Maxwell/Kepler branch: the vBIOS still carries the full
                # GPU Boost 2.0 ladder — render it as THE curve (read-only)
                # instead of leaving the dead-end message.
                self._show_bios_fallback()
            elif gpc_err:
                self.app.console.append(f"[GUI] VFP query failed: {gpc_err}\n")
        else:
            self._last_load_ts = _time.monotonic()
            if not self._auto_refreshing:
                cur = self._curves.get(self._active_curve)
                n = len(cur.voltages) if cur else 0
                # Segment scale-correction tag (Pascal driver defect): the
                # private GPC values went through the (f+50)/2 decode.
                corrected = any(
                    s.get("freq_scale_corrected")
                    for s in (clk_data or {}).get("segments", [])
                    if isinstance(s, dict)
                )
                tag = " (corrected)" if corrected else ""
                self.app.console.append(
                    f"[GUI] VF curve loaded ({n} points on "
                    f"{self._active_curve.upper()}{tag}).\n"
                )
            self._load_active_curve()
            # P0 voltage-boundary lines: hardware walls are queried once per
            # GPU (cache hit short-circuits here on subsequent refreshes), so
            # this never adds a per-second NVAPI read to the auto-refresh.
            self.ensure_p0_bounds(gpu)

        if self._refresh_curve_pending:
            self._refresh_curve_pending = False
            self.app.after(0, self._refresh_curve)
        elif self._auto_refreshing:
            self._schedule_next_auto_refresh()

    def _curve_label(self, cid: str) -> str:
        """Display label with the dual-plane rename: on server Pascal
        dual-plane cards the PUBLIC GPC curve is the LIM (voltage-side
        PRE-OC limit) plane — same ladder, so it renders as GPC LIM while
        the merged private curve is GPC OC."""
        label = _curve_meta_for(cid)["label"]
        if cid == "gpc" and getattr(self, "_dual_plane_gpc", False):
            return "GPC LIM"
        return label

    def _build_curves(
        self, gpu, gpc_points, gpc_err, public_unsupported, clk_data, domain_info=None
    ) -> bool:
        """Populate ``self._curves`` from public + private reads.

        Returns False when no curve could be built at all. Per-curve
        ``write_mode`` is set so ``_apply_adj`` / reset know how to reach the
        GPU:

        * a curve with a healthy, index-aligned public read whose default
          plane is the base → ``"public"``, and ``public_writable`` names the
          points the public table can actually move (per-point routing:
          ``"prog"``/``"dyn"`` public, ``"fixed"`` private — for that point
          only). This is the Ada/consumer shape, where the private table
          STACKS on the public one.
        * any private segment without that read, GPC with every point Fixed /
          public unsupported, or a corrupt public read → ``"private"`` (apply
          dynamically tries mode-0 then falls back to raw-converted).

        Point-id ranges (seg_start/seg_end, bank) come straight from the
        private segment structure — never hardcoded.
        """
        curves: Dict[str, _CurveData] = {}
        prev_visible = self._curve_visible or {}

        # ── GPC: the private GPC segment (when its voltage axis is
        # populated) is the default-axis authority; the public read only
        # donates current frequencies on an unshifted grid. Public-only
        # base remains for Pascal-style all-zero private voltage axes. ──
        gpc_curve = None
        if gpc_points:
            gpc_curve = _CurveData("gpc")
            gpc_curve.source = "public"
            gpc_curve.voltages = [p["voltage_uv"] / 1000.0 for p in gpc_points]
            gpc_curve.frequencies = [p["frequency_khz"] / 1000.0 for p in gpc_points]
            # Pascal: the public default plane reads all-zero (its private
            # voltage axis is freq-indexed instead). Fall back to PRIVATE
            # defaults — NOT public currents: the currents move with the OC
            # state and would make every apply compound off a moving base.
            pub_def_populated = sum(
                1 for p in gpc_points if (p.get("default_frequency_khz") or 0) > 0
            ) * 2 >= len(gpc_points)
            gpc_curve.defaults = [
                (
                    (p.get("default_frequency_khz") or 0)
                    if pub_def_populated
                    else p["frequency_khz"]
                )
                / 1000.0
                for p in gpc_points
            ]
            gpc_curve.seg_start = 0
            gpc_curve.seg_end = len(gpc_points) - 1 if gpc_points else 0
            # Public family present: traditional OC for every point it can
            # move, the private table only for the Fixed ones.
            gpc_curve.mark_public_read([
                p.get("point_type") != "fixed" for p in gpc_points
            ])
        elif public_unsupported:
            # Open family rejected — the private GPC segment (if any) is the
            # only GPC source. Located below from clk_data.
            pass

        # ── Private segments: GPC (default-axis authority), XBAR, MSD,
        # unknownN. Server Pascal dual-plane cards report the 80+80 pair
        # (gpc_pre_oc + gpc_oc): the GUI merges them into ONE logical GPC
        # OC curve — plane A (gpc_pre_oc) is kept as the axis authority
        # only, plane B (gpc_oc) is the displayed/edited curve, and every
        # apply goes through the paired-write call (nvoc_core keeps
        # plane A >= plane B at every instant).
        private_gpc: Optional[_CurveData] = None
        unknown_count = 0
        self._dual_plane_gpc = False
        if clk_data and clk_data.get("segments"):
            segs = clk_data["segments"]
            pts = clk_data.get("points", [])
            vf_hints = {
                seg.get("domain") for seg in segs if seg.get("kind") == "vf_curve"
            }
            dual_plane_gpc = "gpc_pre_oc" in vf_hints and "gpc_oc" in vf_hints
            self._dual_plane_gpc = dual_plane_gpc
            for seg in segs:
                if seg.get("kind") != "vf_curve":
                    continue  # pstate_bins are not curves — never plotted
                hint = seg.get("domain", "unknown")
                bank = int(seg.get("bank", 0))
                s = int(seg.get("start_index", 0))
                e = int(seg.get("end_index", s))
                seg_pts = [
                    p
                    for p in pts
                    if int(p.get("bank", 0)) == bank
                    and s <= int(p.get("index", -1)) <= e
                ]
                if not seg_pts:
                    continue
                if dual_plane_gpc and hint == "gpc_pre_oc":
                    # merged into the logical GPC OC curve — plane A is the
                    # axis authority only, never a separate displayed curve
                    # (per-plane freedom stays with the CLI --unsafe path).
                    curve_id = "gpc_pre_oc"
                elif hint in _CURVE_COLORS:
                    curve_id = hint
                else:
                    # Unnamed domain (50-series 4th curve): display as
                    # unknownN — and NEVER as the private-GPC fallback.
                    unknown_count += 1
                    curve_id = f"unknown{unknown_count}"
                cd = _CurveData(curve_id)
                cd.source = "private"
                cd.bank = bank
                cd.seg_start = s
                cd.seg_end = e
                cd.voltages = [p["voltage_uV"] / 1000.0 for p in seg_pts]
                cd.frequencies = [p["freq_current_mhz"] for p in seg_pts]
                cd.defaults = [p["freq_default_mhz"] for p in seg_pts]
                cd.write_mode = "private"
                if cd.curve_id in ("gpc", "gpc_pre_oc"):
                    private_gpc = cd
                else:
                    curves[cd.curve_id] = cd

        # Resolve GPC source. The private GPC segment is the DEFAULT-axis
        # authority whenever its voltage axis is populated (Pascal server
        # cards: all-zero axis → keep the public source). A HEALTHY public
        # read (whole frequency column populated, same point count) IS the
        # real-time current curve and is adopted wholesale — frequencies
        # AND voltage grid. Under an active gpc slot-1 volt offset the
        # public grid rides at private + offset (1:1 additive, live-verified
        # on 4060/newer drivers; older drivers instead zero the read out —
        # the #0-sentinel broken case below). No grid-match requirement:
        # slot-0 / per-point private offsets stack on top and legitimately
        # make both columns diverge from the private table per-point.
        private_gpc_usable = (
            private_gpc is not None
            and any(v > 0 for v in private_gpc.voltages)
            and not self._is_pascal_gpu()
        )
        if private_gpc_usable:
            cd = private_gpc
            # Populated-fraction gate: a HEALTHY public read populates the
            # whole frequency column; the broken positive-slot1 read zeroes
            # every data word but lets the #0 sentinel survive (live V100:
            # #0 450 mV/0.4 MHz + 127 zero rows) — so `any(freq>0)` cannot
            # tell them apart.
            nonzero_freq = (
                sum(1 for p in gpc_points if p.get("frequency_khz", 0) > 0)
                if gpc_points
                else 0
            )
            # The default plane must be populated too — an all-zero default
            # column (driver serves frequencies but no defaults) would
            # poison every apply (delta = target − default). Private
            # defaults remain the base in that shape.
            nonzero_def = (
                sum(1 for p in gpc_points if (p.get("default_frequency_khz") or 0) > 0)
                if gpc_points
                else 0
            )
            if (
                gpc_points
                and len(gpc_points) == len(cd.voltages)
                and nonzero_freq * 2 >= len(gpc_points)
            ):
                # Healthy public read: adopt its live CURRENT frequencies on
                # their OWN voltage grid (shifted under a volt offset — the
                # current line then extends past the private table's top,
                # the extrapolated region the driver actually serves).
                # Defaults ALSO come from the public read: live 16-series
                # measurement — after a full reset the public default sits
                # a small BIAS above the private default, and the public
                # value is what the driver's own delta arithmetic keys off.
                # Building the curve on private defaults makes every
                # apply grow the frequency by that bias (public delta
                # write = target − public_default, refreshed curve shows
                # the drift, next apply adds again). Exception: the broken
                # positive-slot1 state (frequency column zeroed except the
                # #0 sentinel) — there the public default plane is corrupt
                # and the private axis stays the authority.
                diffs = [
                    p["voltage_uv"] / 1000.0 - v
                    for p, v in zip(gpc_points, cd.voltages)
                ]
                pub_grid = [p["voltage_uv"] / 1000.0 for p in gpc_points]
                if any(abs(d) > 0.01 for d in diffs):
                    cd.current_voltages = pub_grid
                    cd.grid_shift_mv = (max(diffs) + min(diffs)) / 2.0
                cd.frequencies = [p["frequency_khz"] / 1000.0 for p in gpc_points]
                if nonzero_def * 2 >= len(gpc_points):
                    cd.defaults = [
                        (p.get("default_frequency_khz") or 0) / 1000.0
                        for p in gpc_points
                    ]
                    # Public default plane adopted ⇒ the public write is the
                    # honest base for every point it can move. Routing is
                    # PER POINT: an Ada/consumer GPC reads all-prog and goes
                    # entirely public (the private table STACKS on top there —
                    # a private write would double the offset invisibly),
                    # while a Fixed point among them still needs the private
                    # table. Only adopt when the default plane is public: the
                    # else-shape keeps PRIVATE defaults, and a public write
                    # (delta = target − default) would bake the private/public
                    # bias in as an error on every apply. Such a curve keeps
                    # the private route it had.
                    cd.mark_public_read([
                        p.get("point_type") != "fixed" for p in gpc_points
                    ])
                cd.source = "hybrid"
            else:
                # Absent or broken public read (the known breakage: old
                # driver + positive slot-1 zeroes everything but the #0
                # sentinel): private currents AND defaults are the honest
                # view — the public default plane is corrupt there. No usable
                # per-point classes either: has_fixed marks the whole curve
                # as not publicly writable (public_writable stays None).
                cd.has_fixed = True
            curves["gpc"] = cd
        elif gpc_curve is not None:
            # Pascal path (private barred from the default-axis authority).
            # When its public default plane is the all-zero shape, the
            # curve's defaults must come from the PRIVATE segment — public
            # currents would be a moving base under an active OC state.
            if (
                self._is_pascal_gpu()
                and private_gpc is not None
                and len(private_gpc.defaults) == len(gpc_curve.defaults)
                and not pub_def_populated
            ):
                gpc_curve.defaults = list(private_gpc.defaults)
            curves["gpc"] = gpc_curve
        elif private_gpc is not None:
            # Public absent AND private voltage axis empty — last resort.
            curves["gpc"] = private_gpc

        if not curves:
            self._curves = {}
            self._curve_visible = {}
            self._domain_curves = []
            self._domain_curve_visible = {}
            return False

        # Canonical display order GPC → XBAR → MSD → MEM → others (unknownN
        # keep discovery order; stable sort). The selector, plot draws and
        # legend all iterate this dict directly — without this, a
        # public-source GPC (inserted last above) would sort after the
        # private segments.
        order = {"gpc": 0, "gpc_oc": 1, "xbar": 2, "msd": 3, "mem": 4, "gpc_pre_oc": 5}
        # (gpc_pre_oc is merged away on dual-plane cards; kept for safety)
        curves = dict(sorted(curves.items(), key=lambda kv: order.get(kv[0], 4)))

        # Effective-series synthesis is the FALLBACK for the broken-positive-
        # slot1 state and nothing else: it triggers only when the public read
        # came back present-but-corrupt (fill path bails → the frequency
        # column zeroes out EXCEPT the #0 sentinel, live V100: #0 survives
        # with 450 mV/0.4 MHz) AND the private default axis is authoritative.
        # A healthy public read (hybrid) already carries the live currents; a
        # shifted grid (negative slot1) displays fine through the private
        # axis; an absent public family is "not supported", not breakage —
        # none of those synthesize.
        public_broken = (
            bool(gpc_points)
            and len(gpc_points) > 1
            and (sum(1 for p in gpc_points if p.get("frequency_khz", 0) > 0) <= 1)
        )
        offsets = _normalize_domain_offsets(domain_info)
        if offsets and public_broken:
            gpc_cd = curves.get("gpc")
            if gpc_cd is not None and gpc_cd.source != "public":
                gpc_cd.effective = _synthesize_effective(gpc_cd, offsets)

        # Carry over visibility (default: every discovered curve visible), and
        # keep the active curve valid (fallback to first visible).
        self._curves = curves
        # EXT-slot domain-current overlays (display-only). A label that
        # collides with a main curve is KEPT — Ada's xbar block fills an
        # MSD-scale ext slot alongside the msd main segment, and the two
        # are not proven identical; the draw path tags the overlay
        # "·ext" so the lines stay distinguishable.
        self._domain_curves = _extract_ext_curves(clk_data)
        prev_ext_visible = getattr(self, "_domain_curve_visible", None) or {}
        self._domain_curve_visible = {
            e["label"]: prev_ext_visible.get(e["label"], True)
            for e in self._domain_curves
        }
        # Report a grid-shift change once (not per auto-refresh tick).
        # getattr guards: tests build the tab via __new__ without app/attr.
        gpc_cd = curves.get("gpc")
        shift = gpc_cd.grid_shift_mv if gpc_cd is not None else 0.0
        last_log = getattr(self, "_last_grid_shift_log", None)
        app = getattr(self, "app", None)
        if (gpc_cd is not None and gpc_cd.current_voltages) or shift:
            if last_log is None or abs(shift - last_log) > 0.01:
                self._last_grid_shift_log = shift
                if app is not None:
                    app.console.append(
                        f"[GUI] GPC current curve on public grid "
                        f"({shift:+.1f} mV vs private default axis).\n"
                    )
        elif last_log is not None:
            self._last_grid_shift_log = None
        self._curve_visible = {cid: prev_visible.get(cid, True) for cid in curves}
        if (
            not self._curve_visible.get(self._active_curve)
            or self._active_curve not in curves
        ):
            self._active_curve = next(
                (cid for cid in curves if self._curve_visible.get(cid)), "gpc"
            )
        return True

    def _clear_curve_display(self, message: str = "No data"):
        """Drop every curve and redraw the empty chart.

        Called when the selected GPU changes or a query verdicts the current
        GPU as having no V/F-curve interface: the previous GPU's curve
        (voltages, point indices, lock state, P0 walls) is meaningless
        against another part and must not linger on the chart.
        """
        self._curves = {}
        self._curve_visible = {}
        self._active_curve = "gpc"
        self._domain_curves = []
        self._domain_curve_visible = {}
        self._voltages = []
        self._frequencies = []
        self._defaults = []
        self._bios_v_max = None
        self._sel_start = None
        self._sel_end = None
        self._drag_orig_freqs = None
        self._locked_points.clear()
        self._pending_live_point = None
        self._live_pending = (None, None)
        self._live_volt = None
        self._live_freq = None
        # P0 walls / effective line / pending wall drag are per-GPU state.
        self._clear_p0_bounds()
        self._hide_live_point()
        self._rebuild_selector()
        self._redraw(empty_message=message)

    def on_gpu_changed(self) -> None:
        """GPU switch: drop the previous GPU's curve and reload for the new one.

        Bumping the query epoch also invalidates any inflight worker for the
        previous GPU — its result must not repopulate the chart after the
        clear (the completion path drops mismatched epochs).
        """
        if self._cleaned_up:
            return
        self._curve_query_epoch += 1
        self._clear_curve_display()
        self._refresh_curve(force=True)

    def _current_grid(self) -> List[float]:
        """Voltage grid the ACTIVE curve's current series is plotted on.

        Normally the curve's base (private/default) grid; when a healthy
        public read rode a shifted grid (live gpc slot-1 volt offset), the
        current series carries its own public voltage axis. Falls back to
        ``_voltages`` whenever the per-curve grid is absent or its length
        no longer matches the frequency column (CSV import / legacy paths).
        """
        cd = self._curves.get(self._active_curve)
        if (
            cd is not None
            and cd.current_voltages
            and len(cd.current_voltages) == len(self._frequencies)
        ):
            return cd.current_voltages
        return self._voltages

    def _load_active_curve(self):
        """灌 active curve 数据进 _voltages/_frequencies/_defaults 并重绘。

        Keeps the legacy single-curve attributes as a live view of the active
        curve so all existing call sites (drag/keyboard/lock/dashboard/tests)
        keep working. Also rebuilds the per-curve selector row.
        """
        curve = self._curves.get(self._active_curve)
        if curve is None:
            return
        # Refresh only the active curve's data identity check (auto-refresh
        # short-circuit) before assigning.
        if (
            curve.voltages == self._voltages
            and curve.frequencies == self._frequencies
            and curve.defaults == self._defaults
            and not getattr(self, "_pending_lock_mv", None)
            and len(self._curves) <= 1
        ):
            # Single-curve no-op fast path (auto-refresh identity tick).
            pass
        self._voltages = curve.voltages
        self._frequencies = curve.frequencies
        self._defaults = curve.defaults
        self._drag_orig_freqs = None
        # Driver curve data replaces any adopted BIOS ladder arrays — a
        # stale _bios_v_max from a previous legacy GPU would desync the
        # band bounds on this curve (length/axis mismatch).
        self._bios_v_max = None
        # Sync the curve's mutated frequencies back (same list refs, no-op).
        self._rebuild_selector()
        self._apply_curve_data(curve.voltages, curve.frequencies, curve.defaults)

    # ────────────────────────────────────────────
    # P0 voltage-boundary lines (deep red walls + light red effective)
    # ────────────────────────────────────────────
    def ensure_p0_bounds(self, gpu: str, force: bool = False) -> None:
        """Query P0 voltage bounds once per GPU (walls were assumed static).

        Called the first time the VF curve loads for a given GPU. The full
        ``p0`` dict is cached and the effective-wall line seeded; subsequent
        refreshes short-circuit on the gpu key (no per-second NVAPI read).
        The overclock panel's post-apply path calls
        :meth:`update_p0_effective_wall` to move just the light-red line.

        ``force=True`` re-queries on the SAME gpu — required after a
        ceiling/floor bind write, because those payload slots MOVE the
        walls (the once-static assumption no longer holds).
        """
        if not force and self._p0_bounds_gpu == gpu and self._p0_bounds is not None:
            return
        # GPU changed (or first load): clear any stale line so the old GPU's
        # effective wall isn't briefly shown over the new curve.
        if self._p0_bounds_gpu != gpu:
            self._p0_bounds = None
            self._p0_rails = []
            self._p0_bounds_by_rail = {}
            self._p0_effective_by_rail = {}
            self._p0_effective_wall_mv = None
            self._pending_wall_mv = None
            self._pending_ceiling_mv = None
            self._pending_floor_mv = None
            self._volt_slots_by_rail = {}
            self._volt_walls_by_rail = {}
            # Stale crosshair rail voltage from the previous GPU.
            self._rail_volt_mv = None
        self._p0_bounds_gpu = gpu
        # vBIOS ladder is a Maxwell/Kepler-only affordance — Pascal and
        # later render the driver curve and must never parse the vBIOS.
        if self._is_legacy_gpu():
            self._ensure_bios_curve(gpu)

        def _worker():
            try:
                vr = self.app.backend.query_volt_rails(gpu)
            except Exception:
                vr = None
            self.app.after(0, lambda: self._on_p0_bounds_loaded(gpu, vr))

        self.app.run_background("vfcurve-p0-bounds", _worker)

    def _is_legacy_gpu(self) -> bool:
        """Maxwell/Kepler 或更旧（core ``is_legacy_voltage``，含 Unknown 的
        写路径保守归类）。

        Drives the legacy interaction downgrade: the BIOS ladder is the only
        curve representation, point drag + VFP locks + voltage targeting
        don't exist on these generations, and space cycles frequency lock
        directly.
        """
        try:
            idx = self.app.get_current_gpu_index()
            flags = self.app._gpu_flags_by_idx.get(idx) or {}
            return flags.get("is_legacy_voltage") is True
        except Exception:
            return False

    def _is_pascal_gpu(self) -> bool:
        """Pascal（GP10x）判定。

        Pascal's private ClockClient frequency terms read with a residual
        scale error even after the type-1 halving (live 1080: private
        default == current, ~1.7-2.6× the public curve, exact relation
        private ≈ 2×public − 50.5) — the private segment must NOT be the
        default-axis authority there; the public read is clean and is the
        original rendering source for these cards.
        """
        try:
            idx = self.app.get_current_gpu_index()
            flags = self.app._gpu_flags_by_idx.get(idx) or {}
            return str(flags.get("gpu_architecture", "")).strip().lower() == "pascal"
        except Exception:
            return False

    def _ensure_bios_curve(self, gpu: str) -> None:
        """Query the vBIOS VF ladder once per GPU (the ROM is immutable).

        Pure display — the ladder is never an edit target. Short-circuits on
        a cache hit so per-refresh calls never re-read the image.
        """
        if self._bios_curve_gpu == gpu and self._bios_curve is not None:
            return
        if self._bios_curve_gpu != gpu:
            self._bios_curve = None
        self._bios_curve_gpu = gpu
        if gpu is None:
            return

        def _worker():
            try:
                curve = self.app.backend.query_vbios_vf_curve(gpu)
            except Exception:
                curve = None
            self.app.after(0, lambda: self._on_bios_curve_loaded(gpu, curve))

        self.app.run_background("vfcurve-bios-ladder", _worker)

    def _on_bios_curve_loaded(self, gpu: str, curve: Optional[dict]) -> None:
        if self._bios_curve_gpu != gpu:
            return  # a newer GPU switch superseded this query
        self._bios_curve = curve if isinstance(curve, dict) else None
        # Adopt into the working arrays + redraw ONLY on a legacy GPU with a
        # ladder actually landed: Pascal+ render the driver curve, and
        # non-ladder generations must keep their unsupported-verdict message
        # instead of a bare "No data" placeholder.
        if (
            self._is_legacy_gpu()
            and self._bios_ladder_points()
            and self._adopt_bios_curve_arrays()
        ):
            self._redraw()

    def _bios_ladder_points(self) -> list:
        """The curve-window ladder points (marks-derived 5..74 on GM200),
        or [] when the GPU has no ladder table."""
        bios = self._bios_curve
        if not bios or not bios.get("available"):
            return []
        try:
            start = int(bios.get("curve_start_index", 0))
            end = int(bios.get("curve_end_index", 0))
        except (TypeError, ValueError):
            return []
        return [
            p
            for p in bios.get("points", [])
            if isinstance(p, dict) and start <= int(p.get("index", -1)) <= end
        ]

    def _adopt_bios_curve_arrays(self) -> bool:
        """Load the BIOS ladder into the chart's working arrays (READ-ONLY
        semantics — see _is_legacy_gpu for the interaction downgrade).

        Legacy GPUs have no driver VF curve, but the selection / range-drag /
        space-frequency-lock interactions all key off ``_voltages``; filling
        the arrays from the ladder makes them work unchanged. The chart then
        renders the ladder in the SAME two-line style as the gpc curve, with
        the bounds swapped per user preference (V_max on the default line,
        V_min on the current line, blue fill between). Some vBIOS nodes have
        an INVERTED range (min > max, e.g. GM200 idx74: 1337.5/1281.25) —
        normalized to lo/hi here so the band never folds. Returns True when
        the arrays were filled.
        """
        ladder_pts = self._bios_ladder_points()
        if not ladder_pts:
            return False

        def _clamped(p: dict) -> "tuple[float, float]":
            lo = float(p["v_min_mv"])
            hi = float(p["v_max_mv"])
            return (lo, hi) if lo <= hi else (hi, lo)

        pairs = [_clamped(p) for p in ladder_pts]
        self._voltages = [lo for lo, _ in pairs]
        self._bios_v_max = [hi for _, hi in pairs]
        self._frequencies = [float(p["freq_mhz"]) for p in ladder_pts]
        self._defaults = [float(p["freq_mhz"]) for p in ladder_pts]
        return True

    def _show_bios_fallback(self) -> None:
        """Maxwell/Kepler branch of "no driver VF interface": fetch the
        vBIOS ladder (once per GPU) and draw it read-only. Cache hit draws
        immediately; otherwise _on_bios_curve_loaded → _redraw lands the
        async result on the same chart. Pascal+ render the driver curve and
        never enter the legacy path."""
        if not self._is_legacy_gpu():
            return
        try:
            gpu = self.app.selected_gpu_target()
        except Exception:
            gpu = None
        if gpu is None:
            return
        self._ensure_bios_curve(gpu)
        if self._bios_ladder_points() and self._adopt_bios_curve_arrays():
            self._redraw()

    @staticmethod
    def _resolve_rail_bit(volt_rail: dict) -> int:
        """Pick the VoltRails rail bit for set_volt_rail_target.

        Mirrors the overclock panel's ``_resolve_volt_rail_bit``: first rail
        descriptor's ``rail_bit`` when exposed, else the lowest set bit of
        ``rail_mask``. Single-rail mobile GPUs (4060 Laptop, mask 0x1) → 0.
        """
        descs = volt_rail.get("rail_descriptors")
        if isinstance(descs, list) and descs:
            first = descs[0]
            if isinstance(first, dict) and first.get("rail_bit") is not None:
                try:
                    return int(first["rail_bit"])
                except (TypeError, ValueError):
                    pass
        mask = volt_rail.get("rail_mask")
        if isinstance(mask, str) and mask:
            try:
                value = int(mask, 16)
                return (value & -value).bit_length() - 1
            except ValueError:
                pass
        return 0

    def _on_p0_bounds_loaded(self, gpu: str, vr) -> None:
        if self._cleaned_up:
            return
        # A newer GPU switch may have superseded this query — drop it.
        if self._p0_bounds_gpu != gpu:
            return
        if not isinstance(vr, dict):
            self._clear_p0_bounds()
            self._redraw()
            return
        p0 = vr.get("p0") if isinstance(vr.get("p0"), dict) else None
        if not isinstance(p0, dict):
            self._clear_p0_bounds()
            self._redraw()
            return
        self._p0_bounds = p0
        self._p0_rail_bit = self._resolve_rail_bit(vr)
        # rail_bit → bounds map. Falls back to the primary p0 payload alone
        # (CLI backend / older pynvoc without the p0_rails list).
        rails = vr.get("p0_rails")
        self._p0_rails = rails if isinstance(rails, list) else []
        by_rail: Dict[int, dict] = {}
        for entry in self._p0_rails:
            if not isinstance(entry, dict):
                continue
            try:
                bit = int(entry.get("rail_bit"))
            except (TypeError, ValueError):
                continue
            by_rail[bit] = entry
        by_rail.setdefault(self._p0_rail_bit, p0)
        self._p0_bounds_by_rail = by_rail
        self._p0_effective_by_rail = {
            bit: (int(b.get("effective_wall_uV", 0) or 0) / 1000.0)
            if int(b.get("effective_wall_uV", 0) or 0) > 0
            else None
            for bit, b in by_rail.items()
        }
        # melonVolt payload slots for offset math (R610.74 marshal): control
        # offsets 1/2/3 = VBIOS wall / VRM wall / VMIN min-hold; status walls
        # 2/3/5 = the same walls' live values.
        new_slots: Dict[int, tuple] = {}
        new_walls: Dict[int, tuple] = {}
        for entry in vr.get("control", []) or []:
            if not isinstance(entry, dict):
                continue
            try:
                bit = int(entry.get("rail_bit"))
                vals = [int(v) for v in (entry.get("values_uV") or [])]
            except (TypeError, ValueError):
                continue
            if len(vals) >= 4:
                new_slots[bit] = (vals[1], vals[2], vals[3])
        for entry in vr.get("status", []) or []:
            if not isinstance(entry, dict):
                continue
            try:
                bit = int(entry.get("rail_bit"))
                vals = [int(v) for v in (entry.get("values_uV") or [])]
            except (TypeError, ValueError):
                continue
            if len(vals) >= 6:
                new_walls[bit] = (vals[2], vals[3], vals[5])
        # A backend that hides the payloads (older pynvoc / CLI path) yields
        # empty maps — keep the previous snapshot so the bind handles and
        # offset baselines survive the refresh instead of blinking out.
        if new_walls:
            self._volt_walls_by_rail = new_walls
        if new_slots:
            self._volt_slots_by_rail = new_slots
        self._sync_active_p0_view()
        self._redraw()

    def _clear_p0_bounds(self) -> None:
        self._p0_bounds = None
        self._p0_rails = []
        self._p0_bounds_by_rail = {}
        self._p0_effective_by_rail = {}
        self._p0_effective_wall_mv = None
        self._pending_wall_mv = None
        self._pending_ceiling_mv = None
        self._pending_floor_mv = None
        self._volt_slots_by_rail = {}
        self._volt_walls_by_rail = {}
        self._hide_bind_handles()

    # ── Active-curve rail resolution (gpc/msd → primary, xbar/mem → 2nd) ──

    def _active_p0_rail_bit(self) -> int:
        """The VoltRails rail that feeds the ACTIVE curve.

        Primary (lowest rail bit with bounds) for gpc/msd; the secondary rail
        for xbar/mem when the part exposes one (Pascal-HBM MEM rail, 50-series
        MSVDD). Single-rail parts resolve every curve to the primary rail.
        """
        bits = sorted(self._p0_bounds_by_rail)
        if not bits:
            return self._p0_rail_bit
        if self._active_curve in _SECONDARY_RAIL_CURVES and len(bits) > 1:
            return bits[1]
        return bits[0]

    def _wall_drag_disabled(self) -> bool:
        """True when the wall triangle must not be draggable.

        The wall drag always writes the rail ``_active_p0_rail_bit()`` resolves
        to. On single-rail parts every curve resolves to the primary (GPC)
        rail, so with XBAR/MSD/… selected the triangle would silently adjust
        the GPC voltage rail — disable it to make that explicit. Multi-rail
        parts give xbar/mem their own secondary rail, so dragging there stays
        meaningful and enabled. Maxwell/Kepler (legacy voltage) have no
        rail-target write path at all — the BIOS ladder is read-only.
        """
        if self._is_legacy_gpu():
            return True
        if self._active_curve == "gpc":
            return False
        return len(sorted(self._p0_bounds_by_rail)) <= 1

    def _active_p0_bounds(self) -> Optional[dict]:
        """The P0 bounds dict for the active curve's rail (primary fallback)."""
        bounds = self._p0_bounds_by_rail.get(self._active_p0_rail_bit())
        if bounds is not None:
            return bounds
        return self._p0_bounds

    def _active_p0_rail_tag(self) -> str:
        """Label suffix for the P0 lines when the active rail isn't the
        primary one (e.g. " (MEM)" on a Pascal-HBM card) — disambiguates the
        two rails' walls on multi-rail charts."""
        bits = sorted(self._p0_bounds_by_rail)
        if bits and self._active_p0_rail_bit() != bits[0]:
            return f" ({_curve_meta_for(self._active_curve)['label']})"
        return ""

    def _sync_active_p0_view(self) -> None:
        """Re-derive the active-rail view after a curve switch or a rails
        load: the scalar effective wall follows the active rail and a pending
        drag (clamped against the previous rail's walls) never survives the
        switch."""
        self._p0_effective_wall_mv = self._p0_effective_by_rail.get(
            self._active_p0_rail_bit()
        )
        self._pending_wall_mv = None
        self._dragging_wall = False

    def update_p0_effective_wall(
        self, effective_wall_uV: int, rail_bit: Optional[int] = None
    ) -> None:
        """Push a new effective wall (light-red line) after a Volt Limit apply.

        Hardware walls (floor/ceiling) are untouched — they don't move. Only
        the effective wall tracks a SET; the overclock panel calls this from
        its ``update_mobile_limits`` tail once the refreshed status lands.
        ``rail_bit`` selects which rail the SET targeted (default: the
        primary/core rail the overclock panel writes). A rail other than the
        active curve's rail updates only the per-rail map — the active view
        (and therefore the chart) is untouched, as is that curve's pending
        drag.
        """
        if self._cleaned_up:
            return
        bit = self._p0_rail_bit if rail_bit is None else int(rail_bit)
        eff = int(effective_wall_uV or 0)
        mv = (eff / 1000.0) if eff > 0 else None
        self._p0_effective_by_rail[bit] = mv
        if bit != self._active_p0_rail_bit():
            return
        if mv == self._p0_effective_wall_mv and self._pending_wall_mv is None:
            return
        self._p0_effective_wall_mv = mv
        self._pending_wall_mv = None
        self._redraw()

    def _switch_active_curve(self, curve_id: str):
        """Select which curve drag/keyboard/apply target — point on rect btn."""
        if curve_id not in self._curves or curve_id == self._active_curve:
            return
        if not self._curve_visible.get(curve_id):
            return  # activating a hidden curve makes no sense
        self._active_curve = curve_id
        curve = self._curves[curve_id]
        self._sel_start = None
        self._sel_end = None
        self._drag_orig_freqs = None
        self._voltages = curve.voltages
        self._frequencies = curve.frequencies
        self._defaults = curve.defaults
        # P0 walls follow the active curve's rail (mem → HBM rail, xbar →
        # MSVDD on 50-series); a pending drag on the previous rail is dropped.
        self._sync_active_p0_view()
        self._rebuild_selector()
        self._redraw()
        # Live-point handoff: when leaving GPC the dashboard-fed (volt,freq)
        # is stale; clear it and let the direct-read path repopulate for
        # xbar/host. When switching back to GPC, clear so the dashboard poll's
        # next tick refills it (don't show an xbar freq on the GPC curve).
        self._live_pending = (None, None)
        self._live_volt = None
        self._live_freq = None
        self._hide_live_point()
        if _curve_direct_readable(curve_id) and not self._direct_read_inflight:
            self._kick_direct_read(curve_id)
        self.app.console.append(
            f"[GUI] Active curve: {curve_id.upper()} "
            f"({curve.source}, {curve.write_mode}{curve.public_read_note()}).\n"
        )

    def _toggle_curve_visible(self, curve_id: str):
        """Toggle a curve's visibility (checkbox). Hidden curves are not drawn
        and not queried on refresh. Always keeps at least the active curve
        visible."""
        if curve_id not in self._curves:
            return
        if self._curve_visible.get(curve_id) and curve_id == self._active_curve:
            # Don't allow hiding the only visible / active curve.
            visible_count = sum(1 for v in self._curve_visible.values() if v)
            if visible_count <= 1:
                return
        self._curve_visible[curve_id] = not self._curve_visible.get(curve_id, True)
        # If the hidden curve was feeding the live point (GPC via dashboard, or
        # xbar/host via direct read), clear the crosshair so a hidden curve is
        # never polled/drawn — including GPC.
        if not self._curve_visible.get(curve_id):
            if curve_id == "gpc":
                # Stop accepting the dashboard feed until GPC is active again.
                self._live_pending = (None, None)
            if curve_id == self._active_curve:
                self._live_volt = None
                self._live_freq = None
                self._pending_live_point = None
        if not self._curve_visible.get(self._active_curve):
            self._active_curve = next(
                (c for c, v in self._curve_visible.items() if v), self._active_curve
            )
            curve = self._curves.get(self._active_curve)
            if curve is not None:
                self._voltages = curve.voltages
                self._frequencies = curve.frequencies
                self._defaults = curve.defaults
                self._sel_start = None
                self._sel_end = None
                self._drag_orig_freqs = None
            # The P0 walls follow the (re-assigned) active curve's rail.
            self._sync_active_p0_view()
            # New active curve's live point starts fresh; kick a direct read
            # immediately if it's xbar/host (GPC will be refed by dashboard).
            self._live_pending = (None, None)
            self._live_volt = None
            self._live_freq = None
            self._hide_live_point()
            if (
                _curve_direct_readable(self._active_curve)
                and not self._direct_read_inflight
            ):
                self._kick_direct_read(self._active_curve)
        self._rebuild_selector()
        self._redraw()

    def _rebuild_selector(self):
        """Rebuild the per-curve selector row (rect buttons + checkboxes).

        Only shown when more than one curve was discovered. Each curve gets a
        rectangular button: clicking the box toggles visibility, clicking the
        button body activates that curve for drag/keyboard/apply.
        """
        if getattr(self, "_chart_frame", None) is None or self._cleaned_up:
            return
        host = getattr(self, "_curve_selector_host", None)
        if host is None:
            return  # UI not built yet (selector host created in _build_chart)
        for child in host.winfo_children():
            child.destroy()
        self._curve_selector_btns = {}
        curves = list(self._curves.items())
        ext_curves = getattr(self, "_domain_curves", None) or []
        if len(curves) + len(ext_curves) <= 1:
            host.pack_forget()
            return
        host.pack(fill="x", padx=10, pady=(2, 6), after=self._chart_area)
        for cid, curve in curves:
            btn = tk.Frame(
                host,
                bg=_PANEL_BG,
                highlightthickness=2,
                highlightcolor=_curve_colors_for(cid)["current"],
                highlightbackground="#444444",
                bd=0,
            )
            btn.pack(side="left", padx=6)
            # Checkbox (left): toggles visibility. Stops propagation so the
            # outer button's <Button-1> (activate) doesn't also fire.
            var = tk.BooleanVar(value=self._curve_visible.get(cid, True))
            ckb = ctk.CTkCheckBox(
                btn,
                text="",
                variable=var,
                width=20,
                height=20,
                command=lambda c=cid, v=var: self._on_selector_checkbox(c, v),
            )
            ckb.pack(side="left", padx=(4, 2), pady=4)
            # Label (right): curve name + active indicator.
            colors = _curve_colors_for(cid)
            active = cid == self._active_curve
            label_text = self._curve_label(cid)
            lbl = tk.Label(
                btn,
                text=label_text,
                font=_FONT_BODY,
                bg=_PANEL_BG,
                fg=colors["current"],
            )
            lbl.pack(side="left", padx=(0, 6))
            if active:
                lbl.config(font=("Segoe UI", 11, "bold"))
                btn.config(highlightbackground=colors["current"])
            # Click anywhere on the button body (not the checkbox) activates.
            btn.bind("<Button-1>", lambda e, c=cid: self._switch_active_curve(c))
            lbl.bind("<Button-1>", lambda e, c=cid: self._switch_active_curve(c))
            self._curve_selector_btns[cid] = btn
        # EXT-slot overlays: visibility checkboxes only — there is no
        # activatable curve behind them (no writable points, no live
        # crosshair), so the chip has no activation binding.
        for ext in ext_curves:
            label = ext["label"]
            chip = tk.Frame(
                host,
                bg=_PANEL_BG,
                highlightthickness=2,
                highlightcolor=_EXT_CURVE_COLORS.get(label, "#B2E834"),
                highlightbackground="#444444",
                bd=0,
            )
            chip.pack(side="left", padx=6)
            var = tk.BooleanVar(value=self._domain_curve_visible.get(label, True))
            ckb = ctk.CTkCheckBox(
                chip,
                text="",
                variable=var,
                width=20,
                height=20,
                command=lambda name=label, v=var: self._on_ext_selector_checkbox(
                    name, v
                ),
            )
            ckb.pack(side="left", padx=(4, 2), pady=4)
            tk.Label(
                chip,
                text=f"{label}·ext",
                font=_FONT_BODY,
                bg=_PANEL_BG,
                fg=_EXT_CURVE_COLORS.get(label, "#B2E834"),
            ).pack(side="left", padx=(0, 6))

    def _on_selector_checkbox(self, curve_id: str, var: tk.BooleanVar):
        # The checkbox already toggled `var`. Route through the canonical
        # toggle path so the "can't hide the only visible curve" guard and
        # live-point clearing (no crosshair for hidden curves, incl. GPC) are
        # applied consistently. If the guard vetoes, restore the checkbox.
        before = self._curve_visible.get(curve_id, True)
        self._toggle_curve_visible(curve_id)
        if self._curve_visible.get(curve_id, True) == before:
            var.set(before)  # vetoed (only-visible guard) — snap checkbox back

    def _on_ext_selector_checkbox(self, label: str, var: tk.BooleanVar):
        """EXT-overlay visibility toggle — pure display state, no guards."""
        self._domain_curve_visible[label] = bool(var.get())
        self._redraw()

    @staticmethod
    def _write_vfp_points(path: str, points: List[dict]) -> None:
        write_vfp_points(path, points)

    @staticmethod
    def _load_vfp_deltas(
        path: str, reference_points: List[dict]
    ) -> List[Tuple[int, int]]:
        return load_vfp_deltas(path, reference_points)

    def _load_points(self, points: List[dict]):
        """Load VFP points (pynvoc dicts, µV/kHz) and redraw the chart.

        Legacy single-curve entry — used by tests and any caller that hands a
        flat public point list. Rebuilds a GPC-only curve set.
        """
        gpc = _CurveData("gpc")
        gpc.source = "public"
        public_writable: List[bool] = []
        for p in points:
            gpc.voltages.append(p["voltage_uv"] / 1000.0)
            freq_mhz = p["frequency_khz"] / 1000.0
            gpc.frequencies.append(freq_mhz)
            default_khz = p.get("default_frequency_khz")
            gpc.defaults.append(
                freq_mhz if default_khz is None else default_khz / 1000.0
            )
            public_writable.append(p.get("point_type") != "fixed")
        gpc.mark_public_read(public_writable)
        gpc.seg_end = len(points) - 1 if points else 0
        self._curves = {"gpc": gpc}
        self._curve_visible = {"gpc": True}
        self._active_curve = "gpc"
        self._voltages = gpc.voltages
        self._frequencies = gpc.frequencies
        self._defaults = gpc.defaults
        self._apply_curve_data(gpc.voltages, gpc.frequencies, gpc.defaults)

    def _load_csv(self, path: str):
        """Parse CSV (Import button) and redraw chart."""
        if not os.path.isfile(path):
            self.app.console.append(f"[GUI] CSV not found: {path}\n")
            return

        voltages = []
        frequencies = []
        defaults = []

        try:
            with open(path, newline="", encoding="utf-8-sig") as f:
                reader = csv.reader(f)
                for row in reader:
                    if not row or row[0].startswith("#"):
                        continue
                    # Detect header row
                    if row[0].strip().lower() == "voltage":
                        continue
                    try:
                        v = float(row[0])  # µV
                        freq = float(row[1])  # kHz
                        # delta in row[2]
                        default = float(row[3]) if len(row) > 3 else freq
                    except (ValueError, IndexError):
                        continue
                    # Convert: CSV values are in µV / kHz → display as mV / MHz
                    voltages.append(v / 1000.0)  # µV → mV
                    frequencies.append(freq / 1000.0)  # kHz → MHz
                    defaults.append(default / 1000.0)
        except Exception as e:
            self.app.console.append(f"[GUI] Error reading CSV: {e}\n")
            return

        if (
            voltages == self._voltages
            and frequencies == self._frequencies
            and defaults == self._defaults
            and getattr(self, "_pending_lock_mv", None) is None
        ):
            return

        self._apply_curve_data(voltages, frequencies, defaults)

    def _apply_curve_data(
        self,
        voltages: List[float],
        frequencies: List[float],
        defaults: List[float],
    ):
        """Store curve data (mV/MHz), resolve pending lock, and redraw."""
        previous_selection = (
            (self._sel_start, self._sel_end)
            if self._sel_start is not None and self._sel_end is not None
            else None
        )

        self._voltages = voltages
        self._frequencies = frequencies
        self._defaults = defaults
        self._sel_start = None
        self._sel_end = None
        self._drag_orig_freqs = None
        if previous_selection is not None and voltages:
            max_idx = len(voltages) - 1
            start, end = previous_selection
            self._sel_start = max(0, min(start, max_idx))
            self._sel_end = max(0, min(end, max_idx))
            self._sync_selection_to_adj()

        # Apply any pending lock set before data was loaded
        pending_mv = getattr(self, "_pending_lock_mv", None)
        if pending_mv is not None:
            self._pending_lock_mv = None
            idx = self._find_closest_voltage_idx(pending_mv)
            if idx is not None:
                self._locked_points.clear()
                self._locked_points.add(idx)
                self.app.console.append(
                    f"[GUI] Lock synced → point {idx} ({self._voltages[idx]:.1f} mV).\n"
                )

        # Check whether VF offsets are present and whether all points share one uniform offset.
        has_vfp_offset, uniform_core_offset_mhz = analyze_vfp_offsets(
            frequencies, defaults
        )
        apply_vfp_state = getattr(self.app, "_apply_vfp_offset_state", None)
        if callable(apply_vfp_state):
            apply_vfp_state(has_vfp_offset, uniform_core_offset_mhz)
        elif getattr(self.app, "tab_overclock", None):
            self.app.tab_overclock.set_vfp_state(
                has_vfp_offset, uniform_core_offset_mhz
            )

        self.app.console.append(f"[GUI] Loaded {len(voltages)} VF points.\n")
        self._redraw()

    def _redraw(self, empty_message: str = "No data"):
        """Redraw the chart with current data.

        ``empty_message`` replaces the placeholder text on an empty chart so
        the GPU-switch / unsupported-GPU paths can say WHY there is no curve
        (``_clear_curve_display``) instead of a bare "No data".
        """
        if self._is_resize_active:
            self._pending_full_redraw = True
            return
        if getattr(self, "ax", None) is None:
            # Chart not built yet — retry once it is (build flushes pending).
            self._pending_full_redraw = True
            return

        ax = self.ax
        ax.clear()
        self._style_axes()

        if not self._voltages:
            ladder_pts = self._bios_ladder_points()
            if ladder_pts and self._adopt_bios_curve_arrays():
                return self._redraw(empty_message)
            self._volt_unit_tick = None
            ax.text(
                0.5,
                0.5,
                empty_message,
                transform=ax.transAxes,
                ha="center",
                va="center",
                color="#888888",
                fontsize=self._fs(12),
            )
            self.canvas.draw_idle()
            return

        v = self._voltages
        f = self._frequencies
        d = self._defaults

        # ── Draw every visible curve ──
        # Non-active curves are static (baked into the cached background);
        # the active curve's current line is animated (animated=True) so the
        # drag/keyboard/wheel fast-edit path can blit just it.
        self._curve_lines = {}
        # ax.clear() above destroyed the static artists/patches; drop the
        # stale references so the _draw_*_handle calls below recreate them.
        self._pending_wall_line = None
        self._wall_handle = None
        self._ceiling_handle = None
        self._floor_handle = None
        active_colors = _curve_colors_for(self._active_curve)
        active_label = self._curve_label(self._active_curve)

        # Non-active visible curves first (lower zorder, static).
        for cid, curve in self._curves.items():
            if cid == self._active_curve:
                continue
            if not self._curve_visible.get(cid):
                continue
            colors = _curve_colors_for(cid)
            lbl = self._curve_label(cid)
            ax.plot(
                curve.voltages,
                curve.defaults,
                color=colors["default"],
                linestyle="--",
                linewidth=0.9,
                label=f"{lbl} Default",
                zorder=2,
            )
            (line_cur,) = ax.plot(
                curve.current_voltages or curve.voltages,
                curve.frequencies,
                color=colors["current"],
                linestyle="-",
                linewidth=1.1,
                marker="s",
                markersize=0.9,
                markerfacecolor=colors["current"],
                markeredgecolor=colors["current"],
                label=f"{lbl} Current",
                zorder=3,
            )
            self._curve_lines[cid] = {"current": line_cur, "default": None}
            eff = curve.effective
            if eff is not None and eff.applicable:
                # Effective series overlay: the base curve forward-shifted by
                # its own ClkDomains slot0/slot1 offsets (positive-slot1
                # display — the public read is broken there, the private
                # table only carries defaults). Static and display-only.
                ax.plot(
                    eff.voltages,
                    eff.freqs,
                    color="#80ff80",
                    linestyle=":",
                    linewidth=1.0,
                    label=f"{lbl} EFF",
                    zorder=3.5,
                )

        # Extended-section domain-current overlays (display-only dotted
        # lines — Turing gpc block: XBAR/SYS/MSD/HOST; Ampere/Ada xbar
        # block: SYS/MSD/HOST). A label colliding with a main curve keeps
        # drawing, tagged "·ext". Static: no crosshair, no editing.
        for ext in getattr(self, "_domain_curves", None) or []:
            if not self._domain_curve_visible.get(ext["label"], True):
                continue
            ax.plot(
                ext["volts"],
                ext["freqs"],
                color=_EXT_CURVE_COLORS.get(ext["label"], "#B2E834"),
                linestyle=":",
                linewidth=1.0,
                marker=".",
                markersize=1.2,
                label=f"{ext['label']}·ext",
                zorder=2.6,
            )

        # (BIOS ladder rendering: the active-curve block below draws it in
        # the normal two-line style — lower bound on the default line, upper
        # bound on the current line, blue fill between — when the working
        # arrays were adopted from the ladder. No separate overlay here.)

        # Active curve (default dashed on the base grid + current
        # solid+marker on the CURRENT grid — its own public axis when a
        # volt offset shifted it; animated). BIOS-ladder data (Maxwell/
        # Kepler) reuses the same two-line style with a bound swap: the
        # default line carries the ladder's V_min (lower bound), the
        # current line carries V_max (upper bound), blue fill between —
        # the vmap voltage RANGE per ladder point, drawn as a band.
        g = self._current_grid()
        bios = self._bios_v_max is not None and len(self._bios_v_max) == len(
            self._voltages
        )
        x_lo = v
        x_hi = self._bios_v_max if bios else g
        if bios:
            # User preference: the UPPER bound (V_max) rides the default
            # (dashed) style, the LOWER bound (V_min) the current style —
            # swapped from the driver-curve assignment.
            band_v = list(v) + list(reversed(self._bios_v_max))
            band_f = list(d) + list(reversed(f))
            ax.fill(
                band_v,
                band_f,
                color="#1a3a6b",
                alpha=0.55,
                linewidth=0,
                label="BIOS V range",
                zorder=1.5,
            )
        (self._line_default,) = ax.plot(
            x_hi if bios else x_lo,
            d,
            color=active_colors["default"],
            linestyle="--",
            linewidth=0.9,
            label=f"{active_label} Default",
            zorder=2,
        )
        (self._line_current,) = ax.plot(
            x_lo if bios else x_hi,
            f,
            color=active_colors["current"],
            linestyle="-",
            linewidth=1.1,
            marker="s",
            markersize=0.9,
            markerfacecolor=active_colors["current"],
            markeredgecolor=active_colors["current"],
            label=f"{active_label} Current",
            zorder=4,
            animated=True,
        )
        self._curve_lines[self._active_curve] = {
            "current": self._line_current,
            "default": self._line_default,
        }
        _active_cd = self._curves.get(self._active_curve)
        _active_eff = (
            _active_cd.effective
            if _active_cd is not None
            and _active_cd.effective is not None
            and _active_cd.effective.applicable
            else None
        )
        if _active_eff is not None:
            # Active curve's effective overlay (see the non-active loop above
            # for semantics). Static: offsets change on refresh, never during
            # a drag — the animated artists stay just the current line and
            # the selection span.
            ax.plot(
                _active_eff.voltages,
                _active_eff.freqs,
                color="#80ff80",
                linestyle=":",
                linewidth=1.0,
                label=f"{active_label} EFF",
                zorder=4.4,
            )

        # Selection highlight
        if self._sel_start is not None and self._sel_end is not None:
            s = min(self._sel_start, self._sel_end)
            e = max(self._sel_start, self._sel_end)
            sel_v = g[s : e + 1]
            sel_f = f[s : e + 1]

            # Shaded region — persistent animated artist so selection-range
            # drags can update just the span (voltage-axis only, independent
            # of the moving curve points) via _update_selection_span without
            # a full _redraw. Re-created here on each full redraw.
            self._sel_rect = ax.axvspan(
                g[s], g[e], alpha=0.15, color="#ffcc00", zorder=1, animated=True
            )

            # Highlighted points
            self._sel_points = ax.scatter(
                sel_v,
                sel_f,
                color="#ffcc00",
                s=14,
                zorder=5,
                edgecolors="#ff8800",
                linewidths=0.6,
                animated=True,
            )

            # ── Info popup (right side of axes) ──
            # BIOS mode: the point's voltage is the full vmap RANGE — show
            # V_min ~ V_max instead of the single base-grid x.
            if self._bios_v_max is not None:
                v_lo = v[s]
                v_hi = self._bios_v_max[s]
            else:
                v_lo = g[s]
                v_hi = g[e]
            if s == e:
                # Single point: show V / default F / current F / ΔF vs default
                cur_f = f[s]
                ref_f = d[s]
                delta = cur_f - ref_f
                sign = "+" if delta >= 0 else ""
                v_text = (
                    f"{v_lo:.1f} ~ {v_hi:.1f} mV"
                    if self._bios_v_max is not None
                    else f"{v_lo:.1f} mV"
                )
                info = (
                    f"  idx : {s}\n"
                    f"  V   : {v_text}\n"
                    f"  F   : {cur_f:.1f} MHz\n"
                    f"  dF  : {ref_f:.1f} MHz (default)\n"
                    f"  ΔF  : {sign}{delta:.1f} MHz  "
                )
            else:
                # Range: show idx range / V range / ΔF avg vs default
                deltas = [f[i] - d[i] for i in range(s, e + 1)]
                avg_delta = sum(deltas) / len(deltas)
                sign = "+" if avg_delta >= 0 else ""
                info = (
                    f"  idx : {s} – {e}  ({e - s + 1} pts)\n"
                    f"  V   : {v_lo:.1f} ~ {v_hi:.1f} mV\n"
                    f"  ΔF  : {sign}{avg_delta:.1f} MHz (avg vs default)  "
                )

            ax.text(
                0.99,
                0.03,
                info,
                transform=ax.transAxes,
                ha="right",
                va="bottom",
                fontsize=self._fs(6.5),
                fontfamily="monospace",
                color="#ffe066",
                zorder=10,
                bbox=dict(
                    boxstyle="round,pad=0.4",
                    facecolor="#1a1a1a",
                    edgecolor="#ffcc00",
                    alpha=0.88,
                    linewidth=0.8,
                ),
            )
        else:
            self._sel_points = None

        legend = ax.legend(
            loc="upper left",
            fontsize=self._fs(5),
            framealpha=0.5,
            facecolor="#2b2b2b",
            edgecolor="#555555",
            labelcolor="#cccccc",
        )
        # Thin the sample lines (they inherit the plotted curve's width).
        for handle in getattr(legend, "legend_handles", []) or legend.get_lines():
            try:
                handle.set_linewidth(0.75)
            except AttributeError:
                pass

        # Draw crosshairs for locked points
        for idx in self._locked_points:
            if 0 <= idx < len(v):
                lv = g[idx]
                lf = f[idx]
                crosshair_kw = dict(
                    color="#ff4444", linewidth=1.0, linestyle="--", alpha=0.85
                )
                ax.axvline(x=lv, zorder=6.5, **crosshair_kw)
                ax.axhline(y=lf, zorder=5.5, **crosshair_kw)
                # Center marker
                ax.plot(
                    lv,
                    lf,
                    marker="+",
                    markersize=8,
                    color="#ff4444",
                    markeredgewidth=1.2,
                    zorder=7.5,
                    linestyle="none",
                )
                # Label - Using ASCII [L] instead of emoji to avoid UserWarning/Glyph missing issues
                ax.annotate(
                    f"Locked: {idx}",
                    xy=(lv, lf),
                    xytext=(6, 6),
                    textcoords="offset points",
                    color="#ff8888",
                    fontsize=self._fs(5),
                    zorder=8,
                )

        # Axis range with some padding — span every visible curve so all fit.
        v_min, v_max = min(v), max(v)
        # The current grid (public, volt-offset-shifted) can extend past
        # the private base grid — its extrapolated top must stay in view.
        if g:
            v_min = min(v_min, min(g))
            v_max = max(v_max, max(g))
        f_vals = list(f) + list(d)
        if _active_eff is not None:
            # The active curve's effective series can extend past the base
            # grid (positive slot1 shifts voltage right, slot0 lifts freqs).
            v_min = min(v_min, min(_active_eff.voltages))
            v_max = max(v_max, max(_active_eff.voltages))
            f_vals += list(_active_eff.freqs)
        for cid, curve in self._curves.items():
            if cid == self._active_curve or not self._curve_visible.get(cid):
                continue
            _cv = curve.current_voltages or curve.voltages
            if _cv:
                v_min = min(v_min, min(_cv), min(curve.voltages))
                v_max = max(v_max, max(_cv), max(curve.voltages))
            f_vals += list(curve.frequencies) + list(curve.defaults)
            _eff = curve.effective
            if _eff is not None and _eff.applicable:
                v_min = min(v_min, min(_eff.voltages))
                v_max = max(v_max, max(_eff.voltages))
                f_vals += list(_eff.freqs)
        # EXT-slot overlays can sit outside the main curves' envelope —
        # keep them in frame too.
        for ext in getattr(self, "_domain_curves", None) or []:
            if not self._domain_curve_visible.get(ext["label"], True):
                continue
            if ext["volts"]:
                v_min = min(v_min, min(ext["volts"]))
                v_max = max(v_max, max(ext["volts"]))
            f_vals += list(ext["freqs"])
        f_min, f_max = min(f_vals), max(f_vals) if f_vals else (0, 1)

        # Adjust Y limits if freq lock is outside default range
        if self._freq_core_lock is not None:
            cmin, cmax = self._freq_core_lock
            f_min = min(f_min, cmin)
            f_max = max(f_max, cmax)

        f_pad = max(150, (f_max - f_min) * 0.18)
        ax.set_xlim(v_min - 1, v_max + 1)
        ax.set_ylim(f_min - f_pad, f_max + f_pad)
        # the LAST VISIBLE voltage tick number gives its slot to the unit
        # caption — the raw tick list can end beyond xlim (e.g. a 1.3 tick
        # past a 1.24 V max), so pick the last tick inside the view. Only
        # stash the tick VALUE here: the formatter (see _style_axes) turns
        # it into "Volt/V" at draw time; set_text would be overwritten.
        self._volt_unit_tick = None
        xlim = ax.get_xlim()
        for tick in reversed(ax.get_xticks()):
            if xlim[0] <= tick <= xlim[1]:
                self._volt_unit_tick = tick
                for label in ax.get_xticklabels():
                    if label.get_position()[0] == tick:
                        # match the f/GHz caption: orange, one size up from
                        # the plain tick digits (survives formatter redraws
                        # — only the TEXT is regenerated, not style)
                        label.set_color("#e08020")
                        label.set_fontsize(self._fs(7))
                break

        # Draw frequency lock visualization (after limits are known)
        if self._freq_core_lock is not None:
            cmin, cmax = self._freq_core_lock
            if cmin == cmax:
                ax.axhline(
                    y=cmin,
                    color="#ffff00",
                    linewidth=1.5,
                    linestyle="-",
                    alpha=0.6,
                    zorder=4.5,
                )
                ax.text(
                    v_min,
                    cmin + (f_max - f_min) * 0.015,
                    f" Freq Lock: {cmin} MHz",
                    color="#ffff00",
                    fontsize=self._fs(7),
                    alpha=0.8,
                    zorder=5,
                )
            else:
                ax.axhspan(cmin, cmax, color="#ffff00", alpha=0.15, zorder=1.5)
                ax.axhline(
                    y=cmin,
                    color="#ffff00",
                    linewidth=1.0,
                    linestyle="--",
                    alpha=0.5,
                    zorder=4.5,
                )
                ax.axhline(
                    y=cmax,
                    color="#ffff00",
                    linewidth=1.0,
                    linestyle="--",
                    alpha=0.5,
                    zorder=4.5,
                )
                ax.text(
                    v_min,
                    cmax + (f_max - f_min) * 0.015,
                    f" Freq Lock: {cmin}-{cmax} MHz",
                    color="#ffff00",
                    fontsize=self._fs(7),
                    alpha=0.8,
                    zorder=5,
                )

        # ── P0 voltage-boundary vertical lines ──
        # Deep red (solid): hardware floor (min_hold) + ceiling
        # min(vbios_wall, vrm_max_wall) — immutable per-GPU, cached once.
        # Light red (solid): effective wall — live, pushed by the overclock
        # panel after a Volt Limit apply. All three track the ACTIVE curve's
        # volt rail (gpc/msd → primary, xbar/mem → the secondary HBM/MSVDD
        # rail) and fall inside the curve's voltage range by design, so no
        # axis adjustment is needed. Labels are rotated 90° to survive narrow
        # charts; zorder sits above the curves (2-4) but below the locked
        # crosshair (5.5-7.5).
        p0 = self._active_p0_bounds()
        rail_tag = self._active_p0_rail_tag()
        if isinstance(p0, dict):
            floor_uv = int(p0.get("min_hold_uV", 0) or 0)
            _vbios_uv = int(p0.get("vbios_wall_uV", 0) or 0)
            _vrm_uv = int(p0.get("vrm_max_wall_uV", 0) or 0)
            _walls = [w for w in (_vbios_uv, _vrm_uv) if w > 0]
            # Workable-region shading: slightly darken the band between the
            # hardware floor and ceiling so the actually-operable voltage
            # range reads as a distinct region. Static like the walls
            # themselves (one artist, redrawn only with the curve); zorder
            # keeps it above the grid but below the curves (2-4).
            if floor_uv > 0 and _walls and min(_walls) > floor_uv:
                ax.axvspan(
                    floor_uv / 1000.0,
                    min(_walls) / 1000.0,
                    color="black",
                    alpha=0.15,
                    lw=0,
                    zorder=1.5,
                )
            self._p0_floor_vline = None
            self._p0_ceiling_vline = None
            if floor_uv > 0:
                floor_mv = floor_uv / 1000.0
                self._p0_floor_vline = ax.axvline(
                    x=floor_mv,
                    color="#8b0000",
                    linewidth=1.2,
                    linestyle="-",
                    alpha=0.8,
                    zorder=4.2,
                )
                ax.text(
                    floor_mv,
                    f_max - (f_max - f_min) * 0.02,
                    f" P0 floor{rail_tag}",
                    color="#d96666",
                    fontsize=self._fs(6),
                    alpha=0.85,
                    ha="left",
                    va="top",
                    zorder=5,
                    rotation=90,
                )
            vbios_uv = int(p0.get("vbios_wall_uV", 0) or 0)
            vrm_uv = int(p0.get("vrm_max_wall_uV", 0) or 0)
            walls = [w for w in (vbios_uv, vrm_uv) if w > 0]
            if walls:
                ceil_mv = min(walls) / 1000.0
                self._p0_ceiling_vline = ax.axvline(
                    x=ceil_mv,
                    color="#8b0000",
                    linewidth=1.2,
                    linestyle="-",
                    alpha=0.8,
                    zorder=4.2,
                )
                ax.text(
                    ceil_mv,
                    f_max - (f_max - f_min) * 0.02,
                    f" P0 ceiling{rail_tag} ",
                    color="#d96666",
                    fontsize=self._fs(6),
                    alpha=0.85,
                    ha="right",
                    va="top",
                    zorder=5,
                    rotation=90,
                )
        if self._p0_effective_wall_mv is not None:
            eff_mv = self._p0_effective_wall_mv
            ax.axvline(
                x=eff_mv,
                color="#ff6b6b",
                linewidth=1.0,
                linestyle="-",
                alpha=0.75,
                zorder=4.1,
            )
            ax.text(
                eff_mv,
                f_min + (f_max - f_min) * 0.02,
                f" P0 eff volt lim{rail_tag} ",
                color="#ff9999",
                fontsize=self._fs(6),
                alpha=0.8,
                ha="right",
                va="bottom",
                zorder=5,
                rotation=90,
            )

        # Keep margins in sync with _create_chart (see the note there) —
        # re-applying the old 0.13 here would re-create the left gutter
        self.fig.subplots_adjust(left=0.062, right=0.995, top=0.92, bottom=0.12)

        self._live_elements.clear()
        self._live_hline = None
        self._live_vline = None
        self._live_marker = None
        self._live_text = None
        self._draw_live_point(call_draw_idle=False)
        self._draw_pending_wall(call_draw_idle=False)
        self._draw_wall_handle(call_draw_idle=False)
        self._draw_bind_handles(call_draw_idle=False)
        self.canvas.draw_idle()

    # ── P0 bind handles (ceiling = slots 1+2, floor = slot 3) ──

    def _bind_walls_mv(self) -> tuple:
        """(ceiling_mv, floor_mv) currently applied on the ACTIVE rail.

        Ceiling = min(VBIOS wall, VRM wall>0); floor = min hold. Falls back
        to the p0 payload when the raw slot snapshot is missing.
        """
        bit = self._active_p0_rail_bit()
        walls = self._volt_walls_by_rail.get(bit)
        if walls is None or walls == (0, 0, 0):
            # Fresh snapshot not landed yet (post-apply ensure_p0_bounds is
            # async) — fall back to the p0 payload the indicators were drawn
            # from so the handles never blink out.
            p0 = self._active_p0_bounds()
            if not isinstance(p0, dict):
                return None, None
            vbios = int(p0.get("vbios_wall_uV", 0) or 0)
            vrm = int(p0.get("vrm_max_wall_uV", 0) or 0)
            mh = int(p0.get("min_hold_uV", 0) or 0)
            walls = (vbios, vrm, mh)
        vbios_uv, vrm_uv, mh_uv = walls
        upper = [w for w in (vbios_uv, vrm_uv) if w > 0]
        ceiling_mv = (min(upper) / 1000.0) if upper else None
        floor_mv = (mh_uv / 1000.0) if mh_uv > 0 else None
        return ceiling_mv, floor_mv

    def _bind_current_mv(self) -> tuple:
        """(ceiling_mv, floor_mv) including pending drags."""
        ceiling, floor = self._bind_walls_mv()
        if self._pending_ceiling_mv is not None:
            ceiling = self._pending_ceiling_mv
        if self._pending_floor_mv is not None:
            floor = self._pending_floor_mv
        return ceiling, floor

    def _hide_bind_handles(self) -> None:
        for patch in (self._ceiling_handle, self._floor_handle):
            if patch is not None:
                try:
                    patch.set_visible(False)
                except Exception:
                    pass

    def _draw_bind_handles(self, call_draw_idle: bool = True):
        """Draw the ceiling/floor bind triangles.

        Ceiling and floor triangles BOTH hang below the voltage axis
        (apex just under the bottom spine, tip pointing UP at the wall —
        opposite of the top-margin effective-wall handle). Both track
        pending drags when active, else the applied walls.
        """
        if self.ax is None or self.fig is None:
            return
        import matplotlib.patches as mpatches
        from matplotlib.transforms import blended_transform_factory

        pos = self.ax.get_position()
        y_bot = pos.y0
        if self._voltages and len(self._voltages) >= 2:
            span = self._voltages[-1] - self._voltages[0]
            hw = max(4.0, span * 0.006)
        else:
            hw = 8.0

        ceiling_mv, floor_mv = self._bind_current_mv()
        trans = blended_transform_factory(self.ax.transData, self.fig.transFigure)

        def _triangle(verts, face, alpha, existing):
            if existing is not None:
                existing.set_xy(verts)
                existing.set_facecolor(face)
                existing.set_alpha(alpha)
                existing.set_visible(True)
                return existing
            patch = mpatches.Polygon(
                verts,
                closed=True,
                transform=trans,
                facecolor=face,
                edgecolor="white",
                linewidth=0.8,
                alpha=alpha,
                zorder=15,
            )
            patch.set_clip_on(False)
            self.ax.add_patch(patch)
            return patch

        # Both bind triangles live BELOW the voltage axis, tip UP (opposite
        # of the top-margin effective-wall handle): apex just under the
        # bottom spine pointing at the wall, base below the tick labels.
        if ceiling_mv is None and floor_mv is None:
            self._hide_bind_handles()
        else:
            if ceiling_mv is not None:
                face = "#cc0000" if self._pending_ceiling_mv is None else "#ff2200"
                self._ceiling_handle = _triangle(
                    [
                        (ceiling_mv, y_bot - 0.006),
                        (ceiling_mv - hw, y_bot - 0.075),
                        (ceiling_mv + hw, y_bot - 0.075),
                    ],
                    face,
                    0.92,
                    self._ceiling_handle,
                )
            elif self._ceiling_handle is not None:
                self._ceiling_handle.set_visible(False)
            if floor_mv is not None:
                face = "#cc0000" if self._pending_floor_mv is None else "#ff2200"
                self._floor_handle = _triangle(
                    [
                        (floor_mv, y_bot - 0.006),
                        (floor_mv - hw, y_bot - 0.075),
                        (floor_mv + hw, y_bot - 0.075),
                    ],
                    face,
                    0.92,
                    self._floor_handle,
                )
            elif self._floor_handle is not None:
                self._floor_handle.set_visible(False)
        if call_draw_idle:
            self.canvas.draw_idle()

    def _hit_bind_handle(self, event) -> Optional[str]:
        """'ceiling' / 'floor' when a click lands on a bind triangle."""
        if event.x is None or event.y is None:
            return None
        for kind, patch in (
            ("ceiling", self._ceiling_handle),
            ("floor", self._floor_handle),
        ):
            if patch is None:
                continue
            try:
                bbox = patch.get_window_extent()
            except Exception:
                continue
            if bbox is not None and bbox.width > 0 and bbox.contains(event.x, event.y):
                return kind
        return None

    def _draw_pending_wall(self, call_draw_idle: bool = True):
        """Draw (or hide) the pending wall — the dashed light-red vline a
        drag moves before "Apply to GPU" writes it. It lives in the blit
        overlay (animated) so a drag can move it without a full _redraw,
        mirroring the live-point crosshair pattern.
        """
        if self._pending_wall_mv is None:
            self._hide_pending_wall()
            if call_draw_idle:
                self._blit_animated()
            return
        mv = self._pending_wall_mv
        if self._pending_wall_line is not None:
            self._pending_wall_line.set_xdata([mv, mv])
            self._pending_wall_line.set_visible(True)
        else:
            self._pending_wall_line = self.ax.axvline(
                x=mv,
                color="#ff6b6b",
                linewidth=1.2,
                linestyle="--",
                alpha=0.85,
                zorder=4.15,
                animated=True,
            )
        if call_draw_idle:
            self._blit_animated()

    def _hide_pending_wall(self) -> None:
        if self._pending_wall_line is not None:
            try:
                self._pending_wall_line.set_visible(False)
            except Exception:
                # Artist may be stale/removed during redraw churn.
                pass

    def _draw_wall_handle(self, call_draw_idle: bool = True):
        """Position the wall-drag triangle in the top figure margin.

        A downward-pointing triangle sits just above the axes top spine, its
        tip at the wall's x. Clicks on it land outside the axes (inaxes=None),
        so they never enter the point-select logic — the triangle is the sole
        drag affordance for the light-red wall. Tracks ``_pending_wall_mv``
        when a drag is in progress, else the applied effective wall.

        NOT animated: it lives in the figure margin above the axes, outside
        ``ax.bbox``, so the blit overlay (which only repaints ax.bbox) cannot
        reach it. It is a static artist repainted on each full ``_redraw``,
        which is fine — it only moves when the wall moves, and a wall move
        already triggers a redraw.
        """
        mv = self._pending_wall_mv
        if mv is None:
            mv = self._p0_effective_wall_mv
        if mv is None or self.ax is None or self.fig is None:
            self._hide_wall_handle()
            if call_draw_idle:
                self._blit_animated()
            return
        import matplotlib.patches as mpatches
        from matplotlib.transforms import blended_transform_factory

        trans = blended_transform_factory(self.ax.transData, self.fig.transFigure)
        # Half-width in DATA mV so the triangle keeps a stable visual width
        # as the x-axis zooms (~6‰ of the curve's voltage span, ≥4 mV).
        if self._voltages and len(self._voltages) >= 2:
            span = self._voltages[-1] - self._voltages[0]
            hw = max(4.0, span * 0.006)
        else:
            hw = 8.0
        # Tip down at the axes top (fig fraction 0.925); base at the figure
        # top margin (0.995). The triangle straddles the axes top spine.
        verts = [(mv, 0.925), (mv - hw, 0.995), (mv + hw, 0.995)]
        # Gray + translucent when the drag is disabled (single-rail part with
        # a non-GPC curve active — the handle would adjust the GPC rail).
        disabled = self._wall_drag_disabled()
        face = "#8a8a8a" if disabled else "#ff6b6b"
        alpha = 0.4 if disabled else 0.9
        if self._wall_handle is not None:
            self._wall_handle.set_xy(verts)
            self._wall_handle.set_facecolor(face)
            self._wall_handle.set_alpha(alpha)
            self._wall_handle.set_visible(True)
        else:
            self._wall_handle = mpatches.Polygon(
                verts,
                closed=True,
                transform=trans,
                facecolor=face,
                edgecolor="white",
                linewidth=0.8,
                alpha=alpha,
                zorder=15,
            )
            # The triangle lives in the figure margin ABOVE the axes bbox;
            # the default axes clip would erase it. Disable clipping so it
            # renders outside the axes.
            self._wall_handle.set_clip_on(False)
            self.ax.add_patch(self._wall_handle)
        # Static artist: a full _redraw already calls canvas.draw_idle() which
        # repaints it into the figure buffer. No blit needed here.
        if call_draw_idle:
            self.canvas.draw_idle()

    def _hide_wall_handle(self) -> None:
        if self._wall_handle is not None:
            try:
                self._wall_handle.set_visible(False)
            except Exception:
                # Artist may be stale/removed during redraw churn.
                pass

    # ────────────────────────────────────────────
    # Mouse interaction
    # ────────────────────────────────────────────
    def _find_nearest_index(self, x_data: float) -> Optional[int]:
        """Find the index of the VF point closest to x_data (mV).

        Searches the CURRENT series' displayed grid — under a volt offset
        the visible current line rides the shifted public grid, so clicks
        on it must resolve against that grid, not the base/default one.
        """
        grid = self._current_grid()
        if not grid:
            return None
        arr = self._np().array(grid)
        idx = int(self._np().argmin(self._np().abs(arr - x_data)))
        return idx

    def _hit_wall_handle(self, event) -> bool:
        """True when a click lands on the wall-drag triangle (the handle in
        the top figure margin). The handle lives outside the axes, so its
        clicks have ``inaxes=None`` and never reach the point-select logic —
        this is the sole entry point for a wall drag. Uses the handle's
        display bbox, so the hit area tracks the triangle exactly.
        """
        if self._wall_handle is None or event.x is None or event.y is None:
            return False
        try:
            bbox = self._wall_handle.get_window_extent()
        except Exception:
            return False
        if bbox is None or bbox.width <= 0 or bbox.height <= 0:
            return False
        return bbox.x0 <= event.x <= bbox.x1 and bbox.y0 <= event.y <= bbox.y1

    def _wall_clamp_bounds(self) -> Tuple[Optional[float], Optional[float]]:
        """(lo_mV, hi_mV) the pending wall drag is clamped to.

        The effective wall may be dragged BELOW the P0 min_hold floor (the
        driver allows undervolting below it), so the lower bound is the plot's
        left x-edge (or a hard 450 mV floor as a safety backstop), NOT the P0
        floor. The upper bound stays the hardware ceiling
        ``min(vbios_wall, vrm_max_wall)`` — the driver would clamp a SET
        above it anyway. Bounds come from the ACTIVE curve's rail (mem → the
        HBM rail, xbar → MSVDD). Returns (None, None) when no p0 bounds are
        cached (best-effort unclamped; the driver clamps on SET).
        """
        p0 = self._active_p0_bounds()
        if not isinstance(p0, dict):
            return None, None
        # Lower bound: the plot's left x-edge, but never below 450 mV.
        lo = 450.0
        try:
            xlim_lo = self.ax.get_xlim()[0]
            if xlim_lo is not None:
                lo = max(450.0, float(xlim_lo))
        except Exception:
            pass
        vbios_uv = int(p0.get("vbios_wall_uV", 0) or 0)
        vrm_uv = int(p0.get("vrm_max_wall_uV", 0) or 0)
        walls = [w for w in (vbios_uv, vrm_uv) if w > 0]
        hi = (min(walls) / 1000.0) if walls else None
        return lo, hi

    def _on_mouse_press(self, event):
        # Bind handles (ceiling/floor) hit-tested before the wall handle.
        if event.button == 1:
            bind = self._hit_bind_handle(event)
            if bind is not None:
                if self._wall_drag_disabled():
                    label = self._curve_label(self._active_curve)
                    self.app.console.append(
                        f"[GUI] {bind.capitalize()} handle disabled on {label}: "
                        f"this part has a single (GPC) voltage rail — switch to "
                        f"GPC to drag it.\n"
                    )
                    return
                if bind == "ceiling":
                    self._dragging_ceiling = True
                    if self._pending_ceiling_mv is None:
                        ceiling, _ = self._bind_current_mv()
                        self._pending_ceiling_mv = ceiling
                else:
                    self._dragging_floor = True
                    if self._pending_floor_mv is None:
                        _, floor = self._bind_current_mv()
                        self._pending_floor_mv = floor
                self._draw_bind_handles()
                return
        # Wall-drag handle lives ABOVE the axes (in the top figure margin),
        # so a click on it has inaxes=None. Handle it before the inaxes guard
        # below so the point-select logic is never entered for a handle grab.
        if event.button == 1 and self._hit_wall_handle(event):
            if self._wall_drag_disabled():
                # Single-rail part with a non-GPC curve active: the wall drag
                # writes the GPC (primary) rail regardless of the selected
                # curve — refuse the grab so the grayed handle means what it
                # shows.
                label = self._curve_label(self._active_curve)
                self.app.console.append(
                    f"[GUI] Volt Limit handle disabled on {label}: this part has a "
                    f"single (GPC) voltage rail — switch to GPC to drag it.\n"
                )
                return
            self._mouse_pressed = True
            self._dragging_wall = True
            wall_mv = self._pending_wall_mv
            if wall_mv is None:
                wall_mv = self._p0_effective_wall_mv
            if wall_mv is not None:
                self._pending_wall_mv = wall_mv
                self._draw_pending_wall()
            return

        if event.inaxes != self.ax or not self._voltages:
            return

        if event.button == 1:  # Left click = start selection / drag
            self._mouse_pressed = True
            idx = self._find_nearest_index(event.xdata)
            if idx is None:
                return

            # Legacy (Maxwell/Kepler): drag never edits — a click selects a
            # SINGLE point; holding and moving extends the range via the
            # existing selection-drag branch below.
            if self._is_legacy_gpu():
                self._sel_start = idx
                self._sel_end = idx
                self._redraw()
                return

            # If click inside existing selection → start drag
            if self._sel_start is not None and self._sel_end is not None:
                s = min(self._sel_start, self._sel_end)
                e = max(self._sel_start, self._sel_end)
                if s <= idx <= e:
                    self._dragging = True
                    self._drag_start_y = event.ydata
                    self._drag_orig_freqs = self._np().array(
                        self._frequencies, dtype=float
                    )
                    return

            # Otherwise start new selection
            self._sel_start = idx
            self._sel_end = idx
            self._dragging = False
            self._redraw()

        elif event.button == 3:  # Right click = clear selection
            self._clear_selection()

    def _on_mouse_release(self, event):
        if event.button == 1:
            if self._dragging_ceiling or self._dragging_floor:
                self._dragging_ceiling = False
                self._dragging_floor = False
                self._draw_bind_handles()
                return
            if self._mouse_pressed:
                self._mouse_pressed = False
                # Apply any live-point update deferred during the interaction
                # (the dashboard poll's crosshair blit would otherwise contend
                # with the drag's blit over the cached background).
                self._flush_pending_live_point()
            if self._dragging_wall:
                self._dragging_wall = False
                # Keep _pending_wall_mv — it stays as a dashed line until the
                # user clicks "Apply to GPU", which writes it via
                # set_volt_rail_target and clears the pending state.
                if self._pending_wall_mv is not None:
                    self.app.console.append(
                        f"[GUI] P0 wall pending: {self._pending_wall_mv:.1f} mV "
                        f"(press Apply to GPU to write).\n"
                    )
                return
            if self._dragging:
                self._dragging = False
                self._drag_start_y = None
                # Keep drag_orig_freqs for undo
                self._redraw()
                self._sync_selection_to_adj()
                return

            if event.inaxes != self.ax or not self._voltages:
                return

            idx = self._find_nearest_index(event.xdata)
            if idx is not None and self._sel_start is not None:
                self._sel_end = idx
                self._redraw()
                self._sync_selection_to_adj()

    def _on_mouse_move(self, event):
        if not self._voltages:
            return

        if (self._dragging_ceiling or self._dragging_floor) and event.x is not None:
            try:
                mv = float(self.ax.transData.inverted().transform((event.x, 0.0))[0])
            except Exception:
                return
            mv = self._snap_wall_mv(mv)
            ceiling, floor = self._bind_current_mv()
            # Cross-clamps: the floor never crosses the ceiling and never
            # dips below 450 mV (same hard floor as the max side); the
            # ceiling never crosses the floor either.
            if self._dragging_ceiling:
                lo = max(450.0, (floor + self._WALL_STEP_MV) if floor else 450.0)
                ceiling = max(lo, mv)
                self._pending_ceiling_mv = ceiling
                if self._p0_ceiling_vline is not None:
                    self._p0_ceiling_vline.set_xdata([ceiling, ceiling])
            else:
                hi = (ceiling - self._WALL_STEP_MV) if ceiling else mv
                floor = min(450.0 if hi < 450.0 else hi, max(450.0, mv))
                floor = min(floor, hi)
                self._pending_floor_mv = max(450.0, floor)
                if self._p0_floor_vline is not None:
                    self._p0_floor_vline.set_xdata([floor, floor])
            self._draw_bind_handles()
            self.canvas.draw_idle()
            return

        if self._dragging_wall and event.x is not None:
            # The drag handle is above the axes (inaxes=None during the drag),
            # so recover the data-x from the display pixel rather than using
            # event.xdata (which is None outside the axes).
            try:
                mv = float(self.ax.transData.inverted().transform((event.x, 0.0))[0])
            except Exception:
                return
            lo, hi = self._wall_clamp_bounds()
            if lo is not None:
                mv = max(lo, min(hi, mv))
            if mv != self._pending_wall_mv:
                self._pending_wall_mv = mv
                self._draw_pending_wall()
                self._draw_wall_handle()
            return

        if (
            self._dragging
            and event.inaxes == self.ax
            and self._drag_start_y is not None
        ):
            # Drag selected points up/down
            dy = event.ydata - self._drag_start_y  # MHz
            s = min(self._sel_start, self._sel_end)
            e = max(self._sel_start, self._sel_end)

            for i in range(s, e + 1):
                self._frequencies[i] = float(self._drag_orig_freqs[i]) + dy

            # Update only the line data for performance
            if self._line_current is not None:
                self._line_current.set_ydata(self._frequencies)
            if self._sel_points is not None:
                sel_f = self._frequencies[s : e + 1]
                offsets = self._np().column_stack([
                    self._current_grid()[s : e + 1],
                    sel_f,
                ])
                self._sel_points.set_offsets(offsets)
            self._blit_animated()
            return

        # Selection drag (extending selection while mouse button held). The
        # range is voltage-axis only, so update just the span overlay + blit —
        # no full _redraw, keeping the selection smooth and immune to the
        # per-second live-point blit. Point markers update on release.
        if (
            event.button == 1
            and event.inaxes == self.ax
            and self._sel_start is not None
            and not self._dragging
        ):
            idx = self._find_nearest_index(event.xdata)
            if idx is not None and idx != self._sel_end:
                self._sel_end = idx
                self._update_selection_span()

    def sync_lock_from_voltage(self, voltage_mv: Optional[float]):
        """Called at startup: sync VFP lock state from CLI into _locked_points.

        Args:
            voltage_mv: locked voltage in mV, or None if not locked.
        """
        self._locked_points.clear()
        self._pending_lock_mv: Optional[float] = None

        if voltage_mv is None:
            return

        if self._voltages:
            # Data already loaded — find closest point immediately
            idx = self._find_closest_voltage_idx(voltage_mv)
            if idx is not None:
                self._locked_points.add(idx)
                self.app.console.append(
                    f"[GUI] Lock synced → point {idx} ({self._voltages[idx]:.1f} mV).\n"
                )
                self._redraw()
        else:
            # Data not yet loaded — store pending voltage, applied in _load_csv
            self._pending_lock_mv = voltage_mv

    def sync_freq_locks_from_cache(self, limits: Optional[dict]):
        """Sync frequency core/memory lock values from the app cache into UI controls."""
        limits = limits or {}

        def _to_int(value: object) -> Optional[int]:
            try:
                return int(str(value).strip())
            except (TypeError, ValueError):
                return None

        core_min = _to_int(limits.get("vfp_lock_gpu_core_lowerbound_mhz"))
        core_max = _to_int(limits.get("vfp_lock_gpu_core_upperbound_mhz"))
        mem_min = _to_int(limits.get("vfp_lock_memory_lowerbound_mhz"))
        mem_max = _to_int(limits.get("vfp_lock_memory_upperbound_mhz"))

        if core_min is not None and core_max is not None and core_min > core_max:
            core_min, core_max = core_max, core_min
        if mem_min is not None and mem_max is not None and mem_min > mem_max:
            mem_min, mem_max = mem_max, mem_min

        new_core_lock = (
            (core_min, core_max)
            if core_min is not None and core_max is not None
            else None
        )
        new_mem_lock = (
            (mem_min, mem_max) if mem_min is not None and mem_max is not None else None
        )
        new_core_backend = "nvapi" if new_core_lock is not None else None
        new_mem_backend = "nvapi" if new_mem_lock is not None else None
        changed = (
            new_core_lock != self._freq_core_lock
            or new_core_backend != self._freq_core_lock_backend
            or new_mem_lock != self._freq_mem_lock
            or new_mem_backend != self._freq_mem_lock_backend
        )

        self._freq_core_lock = new_core_lock
        self._freq_mem_lock = new_mem_lock
        self._freq_core_lock_backend = new_core_backend
        self._freq_mem_lock_backend = new_mem_backend
        self.app._dashboard_gpu_lock_active = new_core_lock is not None
        self.app._dashboard_mem_lock_active = new_mem_lock is not None
        self.core_lock_min_var.set(str(core_min if core_min is not None else 0))
        self.core_lock_max_var.set(str(core_max if core_max is not None else 0))
        self.mem_lock_min_var.set(str(mem_min if mem_min is not None else 0))
        self.mem_lock_max_var.set(str(mem_max if mem_max is not None else 0))

        if changed and hasattr(self, "ax") and hasattr(self, "canvas"):
            self._redraw()

    def _find_closest_voltage_idx(self, voltage_mv: float) -> Optional[int]:
        """Return the index of the VF point closest to the given voltage (mV)."""
        if not self._voltages:
            return None
        best_idx = 0
        best_dist = abs(self._voltages[0] - voltage_mv)
        for i, v in enumerate(self._voltages):
            d = abs(v - voltage_mv)
            if d < best_dist:
                best_dist = d
                best_idx = i
        return best_idx

    def _resolve_vfp_lock_idx_from_input(self) -> Optional[int]:
        """Resolve the lock panel input to a point index for UI updates."""
        raw_value = self.lock_point_var.get().strip()
        if not raw_value:
            self.app.console.append("[GUI] No lock point specified.\n")
            return None

        try:
            if self.lock_voltage_var.get():
                voltage_mv = float(raw_value)
                idx = self._find_closest_voltage_idx(voltage_mv)
                if idx is None:
                    self.app.console.append(
                        "[GUI] No VF points loaded to resolve lock voltage.\n"
                    )
                    return None
                return idx

            idx = int(raw_value)
        except ValueError:
            mode = "voltage" if self.lock_voltage_var.get() else "index"
            self.app.console.append(f"[GUI] Invalid lock {mode} value: {raw_value}\n")
            return None

        if not self._voltages:
            return idx
        if 0 <= idx < len(self._voltages):
            return idx

        self.app.console.append(f"[GUI] Lock point index out of range: {idx}\n")
        return None

    def _apply_vfp_lock_ui(self, idx: Optional[int]):
        """Update UI state after a successful VFP point lock."""
        self._clear_core_freq_lock_ui()
        self._locked_points.clear()
        if idx is not None:
            self._locked_points.add(idx)
        self._redraw()

    def _apply_vfp_unlock_ui(self):
        """Update UI state after a successful VFP unlock."""
        self._locked_points.clear()
        self._redraw()

    def update_live_point(self, volt_mv: Optional[float], freq_mhz: Optional[float]):
        """Update the real-time crosshair overlay for the current operating point."""
        if self._cleaned_up:
            return
        self._live_volt = volt_mv
        self._live_freq = freq_mhz
        if (
            self._is_resize_active
            or self._mouse_pressed
            or not self._chart_should_draw()
        ):
            self._pending_live_point = (volt_mv, freq_mhz)
            return
        self._draw_live_point()

    def _flush_pending_live_point(self):
        """Apply a deferred live-point update after resize/interaction ends."""
        if self._pending_live_point is None:
            return
        self._live_volt, self._live_freq = self._pending_live_point
        self._pending_live_point = None
        if self._chart_should_draw():
            self._draw_live_point()

    # ── Live crosshair poller (independent of the dashboard poll) ──
    _LIVE_POLL_MS = 1000

    def set_live_pending(
        self, volt_mv: Optional[float], freq_mhz: Optional[float]
    ) -> None:
        """Thread-safe sink for volt/freq from a background poll worker.

        The dashboard poll feeds the crosshair through this instead of
        scheduling an after(0) blit, so its completion cannot interpose a
        blit ahead of a mouse-press in the Tcl event queue (which delayed
        the first click on the curve). The live timer below drains it.

        This feed is GPC-only (the dashboard polls gpu_clock / voltage for the
        graphics domain). Accept it only when GPC is the active AND visible
        curve — otherwise it would pollute the live point with GPC freq while
        the user is looking at an XBAR/MSD curve (whose freq comes from the
        direct-read path), and it would keep "polling" a GPC crosshair the user
        has unchecked. XBAR/MSD live data is pushed here by the direct-read
        completion callback instead.
        """
        # BIOS-only mode (no driver curves): _curve_visible is empty but the
        # GPC dashboard feed must keep flowing — the crosshair rides the
        # BIOS ladder there.
        if self._curves and (
            self._active_curve != "gpc" or not self._curve_visible.get("gpc")
        ):
            return
        self._live_pending = (volt_mv, freq_mhz)

    def start_live_poll(self) -> None:
        """Begin the low-cadence crosshair refresh (VF Curve tab active)."""
        if self._live_poll_job is None:
            self._live_poll_job = self.app.after(
                self._LIVE_POLL_MS, self._live_poll_tick
            )

    def stop_live_poll(self) -> None:
        if self._live_poll_job is not None:
            try:
                self.app.after_cancel(self._live_poll_job)
            except Exception:
                pass
            self._live_poll_job = None

    def _live_poll_tick(self) -> None:
        self._live_poll_job = None
        if self._cleaned_up:
            return
        # Only the active+visible curve gets a live-point crosshair. A curve
        # that's unchecked (not visible) is never polled — including GPC, whose
        # dashboard feed is gated in set_live_pending. The active curve is
        # always visible by construction, but guard anyway. BIOS-only mode
        # (no driver curves) polls unconditionally: the crosshair rides the
        # BIOS ladder.
        if self._curves and not self._curve_visible.get(self._active_curve):
            self._live_volt = None
            self._live_freq = None
            self._hide_live_point()
            self._live_poll_job = self.app.after(
                self._LIVE_POLL_MS, self._live_poll_tick
            )
            return

        # When the active curve is XBAR/MSD, the operating point's frequency
        # comes from the green-curve direct read (0x527FC458), not the GPC
        # gpu_clock the dashboard poll feeds. Kick an async direct read each
        # tick; the result lands in _live_pending and is drawn next tick (or
        # immediately if idle and the read already completed).
        curve = self._curves.get(self._active_curve)
        if (
            curve is not None
            and _curve_direct_readable(self._active_curve)
            and not self._direct_read_inflight
        ):
            self._kick_direct_read(self._active_curve)

        # Drain the latest volt/freq pushed by the background poll worker and
        # blit — but only when idle. During a drag/press the value is held and
        # flushed on release via _flush_pending_live_point. The VOLTAGE drawn
        # is the rail current (self._rail_volt_mv, refreshed once per tick
        # below), not the status setpoint the poll worker pushes: the public
        # status voltage is a quantized setpoint (pinned 900 mV under load
        # live-observed) while the private VoltRails current is live-sensed
        # (910-920 mV the same moment) — one true source for every curve, no
        # 5-20 mV split between GPC and the fabric curves.
        volt, freq = self._live_pending
        if self._rail_volt_mv is not None:
            volt = self._rail_volt_mv
        self._live_volt = volt
        self._live_freq = freq
        if (
            not (self._is_resize_active or self._mouse_pressed)
            and self._chart_should_draw()
        ):
            self._draw_live_point()
        elif self._mouse_pressed or self._is_resize_active:
            # hold for the release/resize-end flush
            self._pending_live_point = (volt, freq)
        self._kick_rail_volt_poll()
        self._live_poll_job = self.app.after(self._LIVE_POLL_MS, self._live_poll_tick)

    def _kick_rail_volt_poll(self) -> None:
        """Refresh the crosshair rail voltage in the background, once per
        live tick. The result lands in ``_rail_volt_mv`` and is drawn by the
        NEXT tick (one-tick staleness at a 1 s cadence — the same freshness
        the status feed itself has). Failure keeps the previous value; the
        crosshair then silently falls back to the status voltage."""
        if self._rail_volt_inflight or self._cleaned_up:
            return
        gpu = self.app.selected_gpu_target()
        if gpu is None:
            return
        self._rail_volt_inflight = True

        def _worker():
            try:
                rail_mv = self._poll_rail_current_mv(gpu)
            except Exception:
                rail_mv = None
            self.app.after(
                0,
                lambda: self._on_rail_volt_polled(rail_mv),
            )

        self.app.run_background("vfcurve-rail-volt", _worker)

    def _on_rail_volt_polled(self, rail_mv: Optional[float]) -> None:
        self._rail_volt_inflight = False
        if rail_mv is not None:
            self._rail_volt_mv = rail_mv

    def _kick_direct_read(self, curve_id: str) -> None:
        """Async direct-read of the active xbar/host domain's physical clock.

        On completion the worker pushes (volt, freq_mhz) into
        ``_live_pending`` for the next tick to blit. Direct read only gives
        frequency; the voltage comes from the curve's own RAIL current
        (polled alongside — see ``_poll_rail_current_mv``), falling back to
        a reverse lookup on the curve when the rail reading is unavailable.
        """
        gpu = self.app.selected_gpu_target()
        if gpu is None:
            return
        domain_bit = _curve_meta_for(curve_id)["domain_bit"]
        if domain_bit is None:
            return  # unknownN curves have no measurable domain bit
        curve = self._curves.get(curve_id)
        if curve is None or not curve.voltages:
            return
        # Snapshot the curve points for the main-thread callback (the dict may
        # be replaced by a refresh between submit and completion).
        volts = list(curve.voltages)
        freqs = list(curve.frequencies)
        self._direct_read_inflight = True

        def _worker():
            result = self.app.backend.query_private_freq_domain_status(gpu, domain_bit)
            rail_mv = self._poll_rail_current_mv(gpu)
            self.app.after(
                0,
                lambda: self._on_direct_read_done(
                    result, curve_id, volts, freqs, rail_mv
                ),
            )

        self.app.run_background("vfcurve-direct-read", _worker)

    def _poll_rail_current_mv(self, gpu) -> Optional[float]:
        """Live voltage of the ACTIVE curve's rail, for the crosshair.

        Multi-rail parts get a real per-rail reading (50-series MSVDD for
        xbar, Pascal-HBM for mem) — a physically separate rail the status
        feed's core voltage says nothing about. Single-rail parts read the
        primary rail's live ``current_uV``. The status voltage (public,
        quantized setpoint — pinned 900 mV under load live-observed, while
        the private VoltRails current reads 910-920 mV the same moment) is
        a DIFFERENT quantity and is only used as the fallback when the
        rail read fails — every curve's crosshair draws the rail current.
        Returns None on any failure → the caller falls back to a reverse
        curve lookup / the status feed.
        """
        try:
            vr = self.app.backend.query_volt_rails(gpu)
        except Exception:
            return None
        if not isinstance(vr, dict):
            return None
        rails = vr.get("p0_rails")
        entries = (
            [e for e in rails if isinstance(e, dict)] if isinstance(rails, list) else []
        )
        bit = self._active_p0_rail_bit()
        for e in entries:
            try:
                if int(e.get("rail_bit")) == bit:
                    cur = e.get("current_uV")
                    if isinstance(cur, (int, float)) and cur > 0:
                        return float(cur) / 1000.0
            except (TypeError, ValueError):
                continue
        return None

    def _on_direct_read_done(self, result, curve_id, volts, freqs, rail_mv=None):
        self._direct_read_inflight = False
        if self._cleaned_up:
            return
        # Stale result for a different active curve than we're now showing,
        # or the curve got unchecked (hidden) while the read was in flight —
        # a hidden curve gets no crosshair, so drop the result.
        if curve_id != self._active_curve or not self._curve_visible.get(curve_id):
            return
        if not isinstance(result, dict):
            return
        if result.get("supported") is False:
            # Family absent — no live point for this domain.
            self._live_pending = (None, None)
            return
        freq_khz = result.get("freq_khz")
        if not freq_khz:
            # 0 ⇒ driver refused / not measurable through this interface.
            return
        freq_mhz = freq_khz / 1000.0
        # Voltage preference: the curve's own RAIL current (freshly polled —
        # multi-rail parts get a real per-rail reading: 50-series MSVDD for
        # xbar, Pascal-HBM for mem; single-rail parts' primary rail IS the
        # GPC voltage every domain shares). Reverse curve lookup is only the
        # fallback when the rail reading is unavailable.
        volt = (
            float(rail_mv)
            if isinstance(rail_mv, (int, float)) and rail_mv > 0
            else self._reverse_lookup_voltage(volts, freqs, freq_mhz)
        )
        if volt is None:
            return
        self._live_pending = (volt, freq_mhz)
        # If idle, blit immediately rather than waiting for the next tick.
        if (
            not (self._is_resize_active or self._mouse_pressed)
            and self._chart_should_draw()
        ):
            self._live_volt = volt
            self._live_freq = freq_mhz
            self._draw_live_point()

    @staticmethod
    def _reverse_lookup_voltage(
        volts: List[float], freqs: List[float], target_freq: float
    ) -> Optional[float]:
        """Find the voltage on the curve whose frequency is closest to
        ``target_freq``, linearly interpolating between the two nearest points.

        xbar/host curves are monotonic in frequency vs voltage (no pstate
        off-curve excursion), so the reverse lookup is single-valued. Returns
        ``None`` when the curve is empty.
        """
        n = len(freqs)
        if n == 0:
            return None
        if n == 1:
            return volts[0]
        # Find the segment [i, i+1] whose freq span contains target_freq, or
        # the nearest end if target is outside the range (clamp to the closer
        # end so the crosshair still marks the working point at the edge).
        # Curve should be freq-ascending with voltage; handle either direction.
        ascending = freqs[-1] >= freqs[0]
        sfreqs = freqs
        svolts = volts
        if not ascending:
            sfreqs = list(reversed(freqs))
            svolts = list(reversed(volts))
        if target_freq <= sfreqs[0]:
            return svolts[0]
        if target_freq >= sfreqs[-1]:
            return svolts[-1]
        for i in range(n - 1):
            f0, f1 = sfreqs[i], sfreqs[i + 1]
            if f0 <= target_freq <= f1:
                v0, v1 = svolts[i], svolts[i + 1]
                if f1 == f0:
                    return v0
                t = (target_freq - f0) / (f1 - f0)
                return v0 + (v1 - v0) * t
        return svolts[-1]

    @property
    def is_interacting(self) -> bool:
        """True while the user is actively dragging points or extending a
        selection on the curve. The dashboard poll pauses during interaction
        so its per-second NVAPI sweep + main-thread completion callback
        (parse/rows/snapshot/live-point) cannot interrupt the drag."""
        return bool(self._mouse_pressed or self._dragging)

    def _chart_should_draw(self) -> bool:
        if not hasattr(self, "canvas") or not hasattr(self, "_chart_frame"):
            return False
        try:
            if not self._chart_frame.winfo_ismapped():
                return False
            return str(self.app.tabview.get()).endswith("VF Curve")
        except Exception:
            return False

    def on_resize_state_changed(self, resizing: bool, force_flush: bool = False):
        self._is_resize_active = resizing
        if resizing:
            return

        # Window resize ended: apply the last canvas size the coalesced
        # handler recorded (the debounced apply was suppressed while
        # _is_resize_active).
        self._apply_canvas_size()

        if self._pending_full_redraw:
            self._pending_full_redraw = False
            self._redraw()

        self._flush_pending_live_point()

    def _draw_live_point(self, call_draw_idle: bool = True):
        if self._live_volt is None or self._live_freq is None or not self._voltages:
            self._hide_live_point()
            if call_draw_idle:
                self._blit_animated()
            return

        lv = self._live_volt
        lf = self._live_freq
        ax = self.ax

        if self._live_hline is not None:
            self._live_hline.set_ydata([lf, lf])
            self._live_vline.set_xdata([lv, lv])
            self._live_marker.set_data([lv], [lf])
            self._live_text.xy = (lv, lf)
            self._live_text.set_text(f"Live: {lv:.1f} mV, {lf:.0f} MHz")
            self._set_live_point_visible(True)
            if call_draw_idle:
                self._blit_animated()
            return

        crosshair_kw = dict(
            color="#22cc44", linewidth=1.0, linestyle="--", alpha=0.85, animated=True
        )
        hline = ax.axhline(y=lf, zorder=6.0, **crosshair_kw)
        vline = ax.axvline(x=lv, zorder=5.0, **crosshair_kw)

        # Center marker
        (marker,) = ax.plot(
            lv,
            lf,
            marker="+",
            markersize=8,
            color="#22cc44",
            markeredgewidth=1.2,
            zorder=7.0,
            linestyle="none",
            animated=True,
        )

        # Label (placed slightly below to avoid overlapping with default lock markers)
        # Using [Live] instead of emoji to avoid UserWarning/Glyph missing issues
        text = ax.annotate(
            f"Live: {lv:.1f} mV, {lf:.0f} MHz",
            xy=(lv, lf),
            xytext=(-70, 3),
            textcoords="offset points",
            color="#88ffaa",
            fontsize=self._fs(5),
            zorder=8,
            animated=True,
        )

        self._live_elements.extend([hline, vline, marker, text])
        self._live_hline = hline
        self._live_vline = vline
        self._live_marker = marker
        self._live_text = text

        if call_draw_idle:
            self._blit_animated()

    def _hide_live_point(self) -> None:
        self._set_live_point_visible(False)

    def _update_selection_span(self) -> None:
        """Lightweight selection-range repaint (no full _redraw).

        The selection span (yellow band) is purely a voltage-axis range — it
        does not depend on the curve points' frequencies, which only move
        during a point drag, not a selection drag. So a selection-range drag
        can rebuild just the span + the selected-point markers and blit,
        instead of clearing the axes and rebuilding every artist. This keeps
        the selection visual perfectly smooth and immune to the per-second
        live-point blit (which restores the static background that no longer
        contains the span or the markers — both are animated overlays now).

        axvspan's Polygon uses a blended transform (x in data coords, y in
        axes coords), so in-place set_xy can't be used; remove+recreate is
        cheap and correct. The selected-point scatter's offsets are updated
        in place from the current frequencies so the markers track the band.
        """
        if self.ax is None or self._cleaned_up:
            return
        if not self._voltages:
            return
        if self._sel_start is None or self._sel_end is None:
            # Clear the span + markers if they exist.
            changed = False
            if self._sel_rect is not None:
                self._sel_rect.set_visible(False)
                changed = True
            if self._sel_points is not None:
                self._sel_points.set_visible(False)
                changed = True
            if changed:
                self._blit_animated()
            return
        s = min(self._sel_start, self._sel_end)
        e = max(self._sel_start, self._sel_end)
        v = self._current_grid()
        f = self._frequencies
        x0, x1 = v[s], v[e]

        # Recreate the span (blended transform makes set_xy unsafe).
        if self._sel_rect is not None:
            try:
                self._sel_rect.remove()
            except Exception:
                pass
        self._sel_rect = self.ax.axvspan(
            x0, x1, alpha=0.15, color="#ffcc00", zorder=1, animated=True
        )

        # Update selected-point markers in place to track the band.
        import numpy as _np

        sel_v = v[s : e + 1]
        sel_f = f[s : e + 1]
        if self._sel_points is None:
            self._sel_points = self.ax.scatter(
                sel_v,
                sel_f,
                color="#ffcc00",
                s=14,
                zorder=5,
                edgecolors="#ff8800",
                linewidths=0.6,
                animated=True,
            )
        else:
            self._sel_points.set_offsets(_np.column_stack([sel_v, sel_f]))
            self._sel_points.set_visible(True)

        self._blit_animated()

    def _set_live_point_visible(self, visible: bool) -> None:
        for el in self._live_elements:
            try:
                el.set_visible(visible)
            except Exception:
                # Matplotlib artists can be stale or removed during redraw churn.
                pass

    # ────────────────────────────────────────────
    # Keyboard navigation
    # ────────────────────────────────────────────

    # How many MHz one Up/Down key press shifts the selected point(s)
    _KEY_FREQ_STEP_MHZ = 2.5  # one step ≈ 2.5 MHz (1 VF table row in kHz × 2.5)

    def _is_single_point_sel(self) -> bool:
        return (
            self._sel_start is not None
            and self._sel_end is not None
            and self._sel_start == self._sel_end
        )

    def _is_range_sel(self) -> bool:
        return (
            self._sel_start is not None
            and self._sel_end is not None
            and self._sel_start != self._sel_end
        )

    def _selected_freq_lock_backend(self) -> str:
        selected = self.freq_lock_api_var.get().strip().upper()
        return "nvapi" if selected == "NVAPI" else "nvml"

    def _selected_freq_lock_backend_label(self) -> str:
        return self._selected_freq_lock_backend().upper()

    def _backend_label(self, backend: str) -> str:
        return backend.upper()

    def _set_core_freq_lock_ui(self, min_mhz: int, max_mhz: int, backend: str) -> None:
        self._freq_core_lock = (min_mhz, max_mhz)
        self._freq_core_lock_backend = backend
        self.core_lock_min_var.set(str(min_mhz))
        self.core_lock_max_var.set(str(max_mhz))

    def _clear_core_freq_lock_ui(self) -> None:
        self._freq_core_lock = None
        self._freq_core_lock_backend = None
        self.core_lock_min_var.set("0")
        self.core_lock_max_var.set("0")

    def _set_mem_freq_lock_ui(self, min_mhz: int, max_mhz: int, backend: str) -> None:
        self._freq_mem_lock = (min_mhz, max_mhz)
        self._freq_mem_lock_backend = backend
        self.mem_lock_min_var.set(str(min_mhz))
        self.mem_lock_max_var.set(str(max_mhz))

    def _clear_mem_freq_lock_ui(self) -> None:
        self._freq_mem_lock = None
        self._freq_mem_lock_backend = None
        self.mem_lock_min_var.set("0")
        self.mem_lock_max_var.set("0")

    def _core_reset_backend(self, default_backend: str) -> str:
        if self._freq_core_lock is not None and self._freq_core_lock_backend:
            return self._freq_core_lock_backend
        return default_backend

    def _mem_reset_backend(self, default_backend: str) -> str:
        if self._freq_mem_lock is not None and self._freq_mem_lock_backend:
            return self._freq_mem_lock_backend
        return default_backend

    def _lock_core_native(
        self, native, gpu: str, backend: str, min_mhz: int, max_mhz: int
    ) -> None:
        if backend == "nvapi":
            native.set_vfp_frequency_lock(gpu, "core", max_mhz * 1000, min_mhz * 1000)
        else:
            native.set_locked_clocks(gpu, backend, "core", min_mhz, max_mhz)

    def _reset_core_native(self, native, gpu: str, backend: str) -> None:
        if backend == "nvapi":
            native.reset_vfp_frequency_lock(gpu, "core")
        else:
            native.reset_core_clocks(gpu, backend)

    def _lock_mem_native(
        self, native, gpu: str, backend: str, min_mhz: int, max_mhz: int
    ) -> None:
        if backend == "nvapi":
            native.set_vfp_frequency_lock(gpu, "memory", max_mhz * 1000, min_mhz * 1000)
        else:
            native.set_locked_clocks(gpu, backend, "memory", min_mhz, max_mhz)

    def _reset_mem_native(self, native, gpu: str, backend: str) -> None:
        if backend == "nvapi":
            native.reset_vfp_frequency_lock(gpu, "memory")
        else:
            native.reset_mem_clocks(gpu, backend)

    # ── Left / Shift-Tab : move selection left (lower index) ──
    def _on_key_left(self, event=None):
        if not self._voltages or self._sel_start is None:
            return "break"
        _n = len(self._voltages)
        if self._is_single_point_sel():
            new = max(0, self._sel_start - 1)
            self._sel_start = self._sel_end = new
        else:
            # shift range left by 1, clamp at 0
            s = min(self._sel_start, self._sel_end)
            e = max(self._sel_start, self._sel_end)
            span = e - s
            new_s = max(0, s - 1)
            self._sel_start = new_s
            self._sel_end = new_s + span
        self._sync_selection_to_adj()
        self._redraw()
        return "break"

    def _on_key_shift_tab(self, event=None):
        return self._on_key_left(event)

    # ── Right / Tab : move selection right (higher index) ──
    def _on_key_right(self, event=None):
        if not self._voltages or self._sel_start is None:
            return "break"
        n = len(self._voltages)
        if self._is_single_point_sel():
            new = min(n - 1, self._sel_start + 1)
            self._sel_start = self._sel_end = new
        else:
            s = min(self._sel_start, self._sel_end)
            e = max(self._sel_start, self._sel_end)
            span = e - s
            new_e = min(n - 1, e + 1)
            self._sel_end = new_e
            self._sel_start = new_e - span
        self._sync_selection_to_adj()
        self._redraw()
        return "break"

    def _on_key_tab(self, event=None):
        return self._on_key_right(event)

    # ── Up : increase frequency of selected point(s) ──
    def _on_key_up(self, event=None):
        if not self._voltages or self._sel_start is None:
            return "break"
        self._key_shift_freq(+self._KEY_FREQ_STEP_MHZ)
        return "break"

    # ── Down : decrease frequency of selected point(s) ──
    def _on_key_down(self, event=None):
        if not self._voltages or self._sel_start is None:
            return "break"
        self._key_shift_freq(-self._KEY_FREQ_STEP_MHZ)
        return "break"

    # ── Mouse wheel : equivalent to Up / Down key ──
    def _on_mousewheel(self, event):
        """Handle mouse wheel to adjust frequency of selected point(s)."""
        if not self._voltages or self._sel_start is None:
            return "break"

        event_num = getattr(event, "num", None)
        if event_num == 4:
            delta_mhz = +self._KEY_FREQ_STEP_MHZ  # Linux scroll up = increase freq
        elif event_num == 5:
            delta_mhz = -self._KEY_FREQ_STEP_MHZ  # Linux scroll down = decrease freq
        else:
            delta = int(getattr(event, "delta", 0) or 0)
            if delta == 0:
                return "break"
            # Windows: positive delta = scroll up = increase, negative = scroll down = decrease
            delta_mhz = (
                self._KEY_FREQ_STEP_MHZ if delta > 0 else -self._KEY_FREQ_STEP_MHZ
            )

        self._key_shift_freq(delta_mhz)
        return "break"

    def _key_shift_freq(self, delta_mhz: float):
        """Shift the frequency of the currently selected point(s) by delta_mhz."""
        if self._sel_start is None or self._sel_end is None:
            return
        # Legacy (Maxwell/Kepler): the BIOS ladder is read-only — arrow keys
        # and the mouse wheel must not move points any more than drag does
        # (the mouse drag path is already gated in the press handler).
        if self._is_legacy_gpu():
            return
        s = min(self._sel_start, self._sel_end)
        e = max(self._sel_start, self._sel_end)

        # Save undo snapshot before first edit in a batch
        if self._drag_orig_freqs is None:
            self._drag_orig_freqs = self._np().array(self._frequencies, dtype=float)

        for i in range(s, e + 1):
            self._frequencies[i] = round(self._frequencies[i] + delta_mhz, 3)

        self._sync_selection_to_adj()
        # Fast in-place update per event (drag path pattern); the full
        # redraw (axes/limits/info text) is deferred until events settle.
        self._fast_update_current_curve()
        if self._key_redraw_after_id is not None:
            self.app.after_cancel(self._key_redraw_after_id)
        self._key_redraw_after_id = self.app.after(150, self._deferred_key_redraw)

    def _deferred_key_redraw(self):
        self._key_redraw_after_id = None
        self._redraw()

    def _fast_update_current_curve(self):
        """Update the current-curve artist in place (no figure rebuild)."""
        line = getattr(self, "_line_current", None)
        if line is None or self.ax is None:
            return
        line.set_ydata(self._frequencies)
        self._blit_animated()

    def _on_space_key(self, event=None):
        """Toggle lock state based on selection.
        - Single point: Cycle Unlock -> VFP Lock -> Freq Lock -> Unlock.
        - Range: Toggle Unlock <-> Freq Range Lock.
        """
        if getattr(self, "_is_toggling_lock", False):
            self.app.console.append("[GUI] Operation in progress. Please wait...\n")
            return "break"

        if not self._voltages:
            return "break"
        if self._sel_start is None or self._sel_end is None:
            return "break"

        s = min(self._sel_start, self._sel_end)
        e = max(self._sel_start, self._sel_end)
        gpu = self.app.selected_gpu_target()
        lock_backend = self._selected_freq_lock_backend()
        lock_backend_label = self._selected_freq_lock_backend_label()

        self._is_toggling_lock = True

        # Capture current variables to pass into thread
        idx = s
        cur_f = int(round(self._frequencies[idx]))
        min_f = int(round(min(self._frequencies[s : e + 1])))
        max_f = int(round(max(self._frequencies[s : e + 1])))
        vol = self._voltages[idx]

        is_vfp_locked = idx in self._locked_points
        is_freq_locked_single = (
            self._freq_core_lock is not None and self._freq_core_lock == (cur_f, cur_f)
        )
        is_freq_locked_range = (
            self._freq_core_lock is not None and self._freq_core_lock == (min_f, max_f)
        )
        has_vfp_locks = len(self._locked_points) > 0
        active_freq_backend = self._core_reset_backend(lock_backend)
        active_freq_backend_label = self._backend_label(active_freq_backend)

        if s == e and is_vfp_locked:
            description = "convert VFP lock to frequency lock"

            def action(native) -> str:
                native.reset_vfp_lock(gpu)
                self._lock_core_native(native, gpu, lock_backend, cur_f, cur_f)
                return (
                    f"Successfully applied {lock_backend_label} lock for point {idx}."
                )

            def done(rc: int, local_f=cur_f, backend=lock_backend) -> None:
                self._locked_points.clear()
                if rc == 0:
                    self._set_core_freq_lock_ui(local_f, local_f, backend)
                self._redraw()
                self.canvas.draw()
                self._is_toggling_lock = False

        elif s == e and is_freq_locked_single:
            description = "reset frequency lock"

            def action(native) -> str:
                self._reset_core_native(native, gpu, active_freq_backend)
                return f"Successfully reset {active_freq_backend_label} lock."

            def done(rc: int) -> None:
                if rc == 0:
                    self._clear_core_freq_lock_ui()
                self._redraw()
                self.canvas.draw()
                self._is_toggling_lock = False

        elif s == e and lock_backend == "nvml":
            description = "lock NVML frequency point"

            def action(native) -> str:
                if has_vfp_locks:
                    native.reset_vfp_lock(gpu)
                self._lock_core_native(native, gpu, lock_backend, cur_f, cur_f)
                return (
                    f"Successfully applied {lock_backend_label} lock for point {idx}."
                )

            def done(rc: int, local_f=cur_f, backend=lock_backend) -> None:
                self._locked_points.clear()
                if rc == 0:
                    self._set_core_freq_lock_ui(local_f, local_f, backend)
                self._redraw()
                self.canvas.draw()
                self._is_toggling_lock = False

        elif s == e and self._is_legacy_gpu():
            # Maxwell/Kepler: no VFP point locks (the public VFP family is
            # Pascal+) — space cycles Unlock <-> Frequency Lock directly,
            # skipping the VFP stage of the modern-GPU cycle.
            description = "apply frequency lock"

            def action(native) -> str:
                self._lock_core_native(native, gpu, lock_backend, cur_f, cur_f)
                return f"Successfully applied {lock_backend_label} lock at {cur_f} MHz."

            def done(rc: int, local_f=cur_f, backend=lock_backend) -> None:
                self._locked_points.clear()
                if rc == 0:
                    self._set_core_freq_lock_ui(local_f, local_f, backend)
                self._redraw()
                self.canvas.draw()
                self._is_toggling_lock = False

        elif s == e:
            description = "lock VFP point"

            def action(native) -> str:
                self._reset_core_native(native, gpu, lock_backend)
                native.set_vfp_voltage_lock(gpu, idx, None, False)
                return f"Locked VFP point {idx}."

            def done(rc: int, local_idx=idx) -> None:
                self._clear_core_freq_lock_ui()
                if rc == 0:
                    self._locked_points.clear()
                    self._locked_points.add(local_idx)
                    self.app.console.append(
                        f"[GUI] VFP Lock applied ({vol:.1f} mV / {cur_f} MHz).\n"
                    )
                self._redraw()
                self.canvas.draw()
                self._is_toggling_lock = False

        elif is_freq_locked_range:
            description = "reset frequency range lock"

            def action(native) -> str:
                self._reset_core_native(native, gpu, active_freq_backend)
                return f"Successfully reset {active_freq_backend_label} range lock."

            def done(rc: int) -> None:
                if rc == 0:
                    self._clear_core_freq_lock_ui()
                self._redraw()
                self.canvas.draw()
                self._is_toggling_lock = False

        else:
            description = "apply frequency range lock"

            def action(native) -> str:
                if has_vfp_locks:
                    native.reset_vfp_lock(gpu)
                self._lock_core_native(native, gpu, lock_backend, min_f, max_f)
                return (
                    f"Successfully applied {lock_backend_label} lock for range {s}-{e} "
                    f"({min_f}-{max_f} MHz)."
                )

            def done(rc: int, lf_min=min_f, lf_max=max_f, backend=lock_backend) -> None:
                self._locked_points.clear()
                if rc == 0:
                    self._set_core_freq_lock_ui(lf_min, lf_max, backend)
                self._redraw()
                self.canvas.draw()
                self._is_toggling_lock = False

        self.app.run_native_action(description, action, on_finished=done)
        return "break"

    def _clear_selection(self):
        self._sel_start = None
        self._sel_end = None
        self.adj_start_var.set("0")
        self.adj_end_var.set("0")
        self._redraw()

    def _undo_drag(self):
        """Undo the last drag edit by restoring original frequencies."""
        if self._drag_orig_freqs is not None and len(self._drag_orig_freqs) == len(
            self._frequencies
        ):
            self._frequencies = self._drag_orig_freqs.tolist()
            self._drag_orig_freqs = None
            self._redraw()
            self.app.console.append("[GUI] Drag edit undone.\n")
        else:
            self.app.console.append("[GUI] Nothing to undo.\n")

    def _sync_selection_to_adj(self):
        """Sync chart selection range (and current avg delta) to the adjustment fields."""
        if self._sel_start is None or self._sel_end is None:
            return
        s = min(self._sel_start, self._sel_end)
        e = max(self._sel_start, self._sel_end)
        self.adj_start_var.set(str(s))
        self.adj_end_var.set(str(e))
        # Show avg delta vs default in the delta field (for reference only)
        if self._frequencies and self._defaults:
            deltas = [
                self._frequencies[i] - self._defaults[i]
                for i in range(s, min(e + 1, len(self._frequencies)))
            ]
            if deltas:
                avg = sum(deltas) / len(deltas)
                self.adj_delta_var.set(f"{avg:+.1f}")

    # ────────────────────────────────────────────
    # Actions (native pynvoc calls)
    # ────────────────────────────────────────────
    def _export_vfp(self):
        gpu = self.app.selected_gpu_target()

        path = filedialog.asksaveasfilename(
            title="Export VF Curve",
            defaultextension=".csv",
            filetypes=[("CSV Files", "*.csv"), ("All Files", "*.*")],
        )
        if not path:
            return

        def export(native, gpu=gpu, path=path) -> str:
            points = native.query_public_vftable(gpu, "graphics", True)
            self._write_vfp_points(path, points)
            return f"Exported {len(points)} VFP point(s) to {path}."

        self.app.run_native_action("export VFP curve", export)

    def _import_vfp(self):
        gpu = self.app.selected_gpu_target()

        path = filedialog.askopenfilename(
            title="Import VF Curve",
            defaultextension=".csv",
            filetypes=[("CSV Files", "*.csv"), ("All Files", "*.*")],
        )
        if not path:
            return

        def import_curve(native, gpu=gpu, path=path) -> str:
            points = native.query_public_vftable(gpu, "graphics", True)
            deltas = self._load_vfp_deltas(path, points)
            native.set_domain_vfp_deltas(gpu, "graphics", deltas)
            return f"Imported {len(deltas)} VFP point delta(s) from {path}."

        self.app.run_native_action(
            "import VFP curve",
            import_curve,
            on_finished=lambda _rc: self.app.after(0, self._refresh_curve),
        )

    def _on_core_lock_done(
        self, rc: int, min_clk: int, max_clk: int, backend: str, backend_label: str
    ):
        def _update_ui():
            if rc == 0:
                self._set_core_freq_lock_ui(min_clk, max_clk, backend)
                self.app.console.append(
                    f"[GUI] {backend_label} core clock locked successfully.\n"
                )
            else:
                self.app.console.append(
                    f"[GUI] {backend_label} core clock lock failed.\n"
                )
            self._redraw()
            self._is_toggling_lock = False

        self.app.after(0, _update_ui)

    def _on_core_reset_done(self, rc: int, backend_label: str):
        def _update_ui():
            if rc == 0:
                self._clear_core_freq_lock_ui()
                self.app.console.append(
                    f"[GUI] {backend_label} core clock reset successfully.\n"
                )
            else:
                self.app.console.append(
                    f"[GUI] {backend_label} core clock reset failed.\n"
                )
            self._redraw()
            self._is_toggling_lock = False

        self.app.after(0, _update_ui)

    def _on_mem_lock_done(
        self, rc: int, min_clk: int, max_clk: int, backend: str, backend_label: str
    ):
        def _update_ui():
            if rc == 0:
                self._set_mem_freq_lock_ui(min_clk, max_clk, backend)
                self.app.console.append(
                    f"[GUI] {backend_label} memory clock locked successfully.\n"
                )
            else:
                self.app.console.append(
                    f"[GUI] {backend_label} memory clock lock failed.\n"
                )
            self._redraw()

        self.app.after(0, _update_ui)

    def _on_mem_reset_done(self, rc: int, backend_label: str):
        def _update_ui():
            if rc == 0:
                self._clear_mem_freq_lock_ui()
                self.app.console.append(
                    f"[GUI] {backend_label} memory clock reset successfully.\n"
                )
            else:
                self.app.console.append(
                    f"[GUI] {backend_label} memory clock reset failed.\n"
                )
            self._redraw()

        self.app.after(0, _update_ui)

    def _apply_adj(self):
        """Apply the current frequency edits for the selected range to the GPU.

        Routes PER POINT (``route_for_index``): a point the public table can
        move goes public, a point whose public ``point_type`` reads Fixed goes
        private — for that point alone. The selection is split into contiguous
        runs, each written by its own path:

        * ``public``  — open VFP ``set_vfp_range_delta``, grouped by equal
          delta.
        * ``private`` — private mode-0 (kHz offset) per point; on
          ArgumentRange (mode-0 rejected, e.g. CMP170HX / Fixed points) fall
          back to raw-converted mode-1 via ``clk_vf_delta_for_target`` +
          ``set_vfp_range_per_point_private``. Console-logs which path ran.

        An all-prog consumer card (Ada) therefore never touches the private
        table, whose offsets STACK on the public ones; only a genuinely Fixed
        point does, and only itself.
        """
        gpu = self.app.selected_gpu_target()
        try:
            start = int(self.adj_start_var.get())
            end = int(self.adj_end_var.get())
        except ValueError:
            self.app.console.append("[GUI] Invalid start/end point values.\n")
            return

        if start > end:
            start, end = end, start

        if not self._frequencies or not self._defaults:
            self.app.console.append("[GUI] No VF data loaded.\n")
            return

        try:
            target_delta_mhz = float(self.adj_delta_var.get().strip())
        except ValueError:
            self.app.console.append("[GUI] Invalid Delta (MHz) value.\n")
            return

        # Consume a pending wall drag (if any). A wall apply shares the
        # "Apply to GPU" button with VFP point deltas: when there is no VFP
        # edit (delta == 0), the wall is applied alone; otherwise it is
        # prepended to the VFP apply lambda so both write in one action.
        pending_wall = self._pending_wall_mv
        self._pending_wall_mv = None
        pending_ceiling = self._pending_ceiling_mv
        self._pending_ceiling_mv = None
        pending_floor = self._pending_floor_mv
        self._pending_floor_mv = None
        any_pending = any(
            v is not None for v in (pending_wall, pending_ceiling, pending_floor)
        )
        if any_pending and target_delta_mhz == 0:
            self._apply_wall_and_binds(pending_wall, pending_ceiling, pending_floor)
            self._redraw()
            return

        n = len(self._frequencies)
        start = max(0, min(start, n - 1))
        end = max(0, min(end, n - 1))

        if self._drag_orig_freqs is None or len(self._drag_orig_freqs) != len(
            self._frequencies
        ):
            self._drag_orig_freqs = self._np().array(self._frequencies, dtype=float)

        for i in range(start, end + 1):
            self._frequencies[i] = round(self._defaults[i] + target_delta_mhz, 3)

        self._redraw()

        curve = self._curves.get(self._active_curve)
        if curve is None:
            self.app.console.append("[GUI] Active curve missing — cannot apply.\n")
            return
        # Build per-point delta list (kHz, integer) vs default.
        deltas_khz = [
            round((self._frequencies[i] - self._defaults[i]) * 1000)
            for i in range(start, end + 1)
        ]
        # Per-point route: run order follows the selection, so a Fixed point
        # inside it splits the write instead of dragging the whole range to
        # the private table (which stacks on Ada and doubles the offset).
        routes = [_route_for_index(curve, i) for i in range(start, end + 1)]
        runs = group_route_runs(routes, deltas_khz, start)
        pub_runs = [run for run in runs if run[0] == "public"]
        priv_runs = [run for run in runs if run[0] == "private"]
        pub_pts = sum(to - frm + 1 for _r, frm, to, _d in pub_runs)
        priv_pts = sum(to - frm + 1 for _r, frm, to, _d in priv_runs)
        bank = curve.bank
        class_name = _curve_meta_for(curve.curve_id)["class"]
        defaults_mhz = list(self._defaults)
        cid = curve.curve_id.upper()

        if pub_runs and priv_runs:
            self.app.console.append(
                f"[GUI] Applying VFP to {cid} {start}–{end}: {pub_pts} point(s) "
                f"public in {len(pub_runs)} run(s) + {priv_pts} Fixed point(s) "
                f"private (bank {bank}, mode-0 → raw-converted fallback).\n"
            )
        elif pub_runs:
            self.app.console.append(
                f"[GUI] Applying {len(pub_runs)} public VFP group(s) "
                f"to {cid} {start}–{end}…\n"
            )
        else:
            self.app.console.append(
                f"[GUI] Applying private VFP to {cid} "
                f"{start}–{end} (bank {bank}, mode-0 → raw-converted fallback)…\n"
            )

        def apply_routed(
            native,
            gpu=gpu,
            bank=bank,
            seg_start=curve.seg_start,
            class_name=class_name,
            defaults_mhz=defaults_mhz,
            deltas_khz=deltas_khz,
            start=start,
            runs=runs,
            cid=cid,
            pub_pts=pub_pts,
            priv_pts=priv_pts,
            pending_wall=pending_wall,
            pending_ceiling=pending_ceiling,
            pending_floor=pending_floor,
            rail_bit=self._active_p0_rail_bit(),
        ) -> str:
            messages = []
            messages.extend(
                self._apply_binds_inline(
                    native, gpu, rail_bit, pending_ceiling, pending_floor
                )
            )
            if pending_wall is not None:
                messages.append(
                    self._apply_wall_inline(native, gpu, pending_wall, rail_bit)
                )
            applied = 0
            failed = 0
            priv_ok = 0
            priv_modes: List[str] = []
            for route, frm, to, dkz in runs:
                if route == "public":
                    try:
                        native.set_vfp_range_delta(gpu, frm, to, dkz)
                    except Exception as exc:
                        failed += 1
                        messages.append(
                            f"Warning: failed VFP delta group {frm}-{to} ({dkz} kHz): {exc}"
                        )
                        continue
                    applied += 1
                    continue
                # Private run: mode-0 (kHz offset) per point, then the
                # raw-converted mode-1 fallback. Absolute private ids are
                # visible index + seg_start (the slot-1 shift is 1:1).
                base = seg_start + frm
                span = to - frm + 1
                run_ok = False
                try:
                    for offset in range(span):
                        r = native.set_vfp_point_private(
                            gpu, bank, base + offset, dkz, True
                        )
                        if isinstance(r, dict) and r.get("supported") is False:
                            raise RuntimeError("private VFP family unsupported")
                    run_ok = True
                except Exception as exc:
                    msg = str(exc).lower()
                    if "argument" not in msg and "unsupported" not in msg:
                        raise
                    # mode-0 rejected at readback → raw-converted for THIS run.
                if run_ok:
                    priv_ok += span
                    if "mode-0" not in priv_modes:
                        priv_modes.append("mode-0")
                    continue
                # Raw-converted: translate each MHz offset to a raw mode-1
                # f-offset control value via the universal g(def) prior.
                raw_deltas = []
                for local in range(frm, to + 1):
                    def_mhz = int(round(defaults_mhz[local]))
                    tgt_mhz = deltas_khz[local - start] / 1000.0
                    r = native.clk_vf_delta_for_target_mhz(def_mhz, tgt_mhz, class_name)
                    d = r.get("delta") if isinstance(r, dict) else None
                    if d is None:
                        messages.append(
                            f"raw-converted translation failed at def={def_mhz} MHz "
                            f"({cid}); apply aborted."
                        )
                        return "\n".join(messages)
                    raw_deltas.append(int(d))
                r2 = native.set_vfp_range_per_point_private(
                    gpu, bank, base, base + len(raw_deltas) - 1, raw_deltas
                )
                if isinstance(r2, dict) and r2.get("supported") is False:
                    messages.append(f"private VFP write unsupported on {cid}.")
                    return "\n".join(messages)
                priv_ok += len(raw_deltas)
                if "raw-converted" not in priv_modes:
                    priv_modes.append("raw-converted")
            priv_mode = "+".join(priv_modes)
            if pub_runs and priv_runs:
                messages.append(
                    f"Applied {applied} public VFP delta group(s) ({pub_pts} pts); "
                    f"{failed} failed. {priv_ok}/{priv_pts} Fixed point(s) written "
                    f"on the private table ({priv_mode}) — not visible in the "
                    f"public read; Shift+Reset clears them."
                )
            elif pub_runs:
                messages.append(
                    f"Applied {applied} VFP delta group(s); {failed} failed."
                )
            else:
                messages.append(
                    f"Successfully applied private {priv_mode} offsets to {cid} "
                    f"({priv_ok} pts)."
                )
            return "\n".join(messages)

        # ── Server Pascal dual-plane: the logical GPC OC curve applies
        # through the paired write — both planes converge to the same value
        # in the invariant-safe order (raises: plane A first; lowers: plane
        # B first), so plane A >= plane B holds at every instant. ──
        if curve.curve_id == "gpc_oc" and getattr(self, "_dual_plane_gpc", False):
            base = curve.seg_start + start  # absolute private index of `start`
            a_base = base - 80  # plane-A coordinate of the same points
            self.app.console.append(
                f"[GUI] Applying PAIRED dual-plane VFP to GPC OC {start}–{end} "
                f"(planes A {a_base}..+{len(deltas_khz) - 1} + B {a_base + 80}..…)\n"
            )

            def apply_paired(
                native,
                gpu=gpu,
                a_base=a_base,
                deltas_khz=deltas_khz,
                pending_wall=pending_wall,
                pending_ceiling=pending_ceiling,
                pending_floor=pending_floor,
                rail_bit=self._active_p0_rail_bit(),
            ) -> str:
                bind_msgs = self._apply_binds_inline(
                    native, gpu, rail_bit, pending_ceiling, pending_floor
                )
                wall_msg = (
                    self._apply_wall_inline(native, gpu, pending_wall, rail_bit) + "\n"
                    if pending_wall is not None
                    else ""
                )
                wall_msg = "\n".join(bind_msgs + ([wall_msg] if wall_msg else []))
                for offset, dkz in enumerate(deltas_khz):
                    r = native.set_vfp_pair_offset(gpu, a_base + offset, 1, dkz)
                    if isinstance(r, dict) and r.get("supported") is False:
                        raise RuntimeError(
                            "paired dual-plane write unsupported on this GPU"
                        )
                return wall_msg + (
                    f"Successfully applied PAIRED dual-plane offsets to GPC OC "
                    f"({len(deltas_khz)} pts; planes A{a_base}..{a_base + len(deltas_khz) - 1} "
                    f"+ B{a_base + 80}..{a_base + 79 + len(deltas_khz)} converged)."
                )

            self.app.run_native_action(
                "apply paired dual-plane VFP offsets",
                apply_paired,
                on_finished=lambda _rc: self.app.after(0, self._refresh_curve),
            )
            return

        self.app.run_native_action(
            "apply VFP point deltas",
            apply_routed,
            on_finished=lambda _rc: self.app.after(0, self._refresh_curve),
        )

    # ── P0 wall apply (drag → Apply to GPU) ──
    _WALL_STEP_MV = 2.5  # LCM of 5 mV (30/40-series) and 12.5 mV (10/20-series)

    def _snap_wall_mv(self, mv: float) -> float:
        """Snap a free-continuous drag value to the 2.5 mV rail grid."""
        return round(mv / self._WALL_STEP_MV) * self._WALL_STEP_MV

    @staticmethod
    def _format_wall_result(target_mv: float, result: object) -> str:
        """Console message from a set_volt_rail_target result dict."""
        if not isinstance(result, dict):
            return f"P0 wall target {target_mv:g} mV: applied (no readback)."
        if result.get("supported") is False:
            return f"P0 wall target {target_mv:g} mV: unsupported."
        eff = result.get("effective_wall_uV", 0)
        eff_mv = (int(eff) / 1000.0) if eff else target_mv
        return (
            f"P0 wall target {target_mv:g} mV → effective {eff_mv:g} mV "
            f"(clamped to min(target, vbios_wall, vrm_max_wall))."
        )

    def _apply_wall_inline(
        self, native, gpu: str, pending_mv: float, rail_bit: int
    ) -> str:
        """Write a pending wall target from inside an apply lambda (worker
        thread). Returns a console message and schedules the effective-line
        update on the UI thread. Best-effort: a failure is logged, not
        raised, so a combined wall+VFP apply still completes the VFP half.
        """
        target_mv = self._snap_wall_mv(pending_mv)
        try:
            r = native.set_volt_rail_target(gpu, rail_bit, target_mv, None)
        except Exception as exc:
            return f"Warning: P0 wall target {target_mv:g} mV failed: {exc}"
        eff = 0
        if isinstance(r, dict):
            eff = int(r.get("effective_wall_uV", 0) or 0)
        eff_mv = (eff / 1000.0) if eff > 0 else target_mv
        self.app.after(0, lambda em=eff_mv, rb=rail_bit: self._on_wall_applied(em, rb))
        return self._format_wall_result(target_mv, r)

    def _apply_wall_target(self, mv: float) -> None:
        """Apply ONLY a pending wall (no VFP edit) via set_volt_rail_target.

        Targets the ACTIVE curve's rail (mem → HBM rail, xbar → MSVDD).
        """
        gpu = self.app.selected_gpu_target()
        if gpu is None:
            self.app.console.append("[GUI] No GPU selected.\n")
            return
        target_mv = self._snap_wall_mv(mv)
        rail_bit = self._active_p0_rail_bit()

        def apply_wall(native, gpu=gpu, rail_bit=rail_bit, target_mv=target_mv) -> str:
            return self._apply_wall_inline(native, gpu, target_mv, rail_bit)

        self.app.console.append(f"[GUI] Applying P0 wall target {target_mv:g} mV…\n")
        self.app.run_native_action("apply P0 volt-rail target", apply_wall)

    def _apply_wall_and_binds(
        self,
        wall_mv: Optional[float],
        ceiling_mv: Optional[float],
        floor_mv: Optional[float],
    ) -> None:
        """Apply pending P0 writes in dependency order: ceiling (slots 1+2)
        first, then the floor (slot 3), then the effective wall (slot 0
        target) — raising the walls before the wall that clamps to them.

        Offset conversion (melonVolt payload = baseline + offset, stock =
        all-zero): the per-slot baseline is the live wall MINUS the offset
        already held in that slot (captured at p0-bounds load), so
        offset = target_abs − baseline. Min Hold honors the 450 mV hard
        floor like the max side.
        """
        gpu = self.app.selected_gpu_target()
        if gpu is None:
            self.app.console.append("[GUI] No GPU selected.\n")
            return
        rail_bit = self._active_p0_rail_bit()

        def apply_all(native, gpu=gpu, rail_bit=rail_bit) -> str:
            messages = []
            messages.extend(
                self._apply_binds_inline(native, gpu, rail_bit, ceiling_mv, floor_mv)
            )
            if wall_mv is not None:
                messages.append(self._apply_wall_inline(native, gpu, wall_mv, rail_bit))
            return "\n".join(m for m in messages if m)

        parts = []
        if ceiling_mv is not None:
            parts.append(f"ceiling {ceiling_mv:g} mV")
        if floor_mv is not None:
            parts.append(f"floor {floor_mv:g} mV")
        if wall_mv is not None:
            parts.append(f"wall {wall_mv:g} mV")
        self.app.console.append("[GUI] Applying P0 " + " / ".join(parts) + "…\n")
        self.app.run_native_action("apply P0 volt-rail limits", apply_all)

    def _apply_binds_inline(
        self,
        native,
        gpu: str,
        rail_bit: int,
        ceiling_mv: Optional[float],
        floor_mv: Optional[float],
    ) -> list:
        """Write pending ceiling (slots 1+2) and floor (slot 3) offsets.

        Baselines come from the p0-load snapshot (status wall − control
        offset per slot). Returns console messages; failures are logged,
        not raised.
        """
        messages: list = []
        if ceiling_mv is None and floor_mv is None:
            return messages
        slots = self._volt_slots_by_rail.get(rail_bit)
        walls = self._volt_walls_by_rail.get(rail_bit)
        if slots is None or walls is None:
            messages.append(
                "Warning: P0 bind offsets skipped — no VoltRails slot snapshot "
                "for this rail (re-read get-volt-rail-info)."
            )
            return messages
        vbios_off, vrm_off, min_off = slots
        vbios_wall, vrm_wall, min_wall = walls

        if ceiling_mv is not None:
            target_uV = int(round(ceiling_mv * 1000))
            for slot, base_wall, name in (
                (1, vbios_wall - vbios_off, "VBIOS wall"),
                (2, vrm_wall - vrm_off, "VRM wall"),
            ):
                # Baseline wall = 0 → the driver does not expose this wall on
                # the rail (mobile vbios wall is the common case). Writing an
                # offset against a nonexistent wall is undefined — leave that
                # slot untouched and the ceiling rides the other wall.
                if base_wall <= 0:
                    messages.append(
                        f"P0 ceiling: {name} not exposed on this rail "
                        f"(baseline 0) — slot {slot} left uncontrolled."
                    )
                    continue
                offset = target_uV - base_wall
                try:
                    r = native.set_volt_rail_slot_offset(
                        gpu, rail_bit, slot, offset, None
                    )
                except Exception as exc:
                    messages.append(f"Warning: slot {slot} ({name}) failed: {exc}")
                    continue
                applied = int(r.get("applied_value", offset) or offset)
                messages.append(
                    f"P0 ceiling → {name} offset {applied} µV (wall = {ceiling_mv:g} mV)."
                )
        if floor_mv is not None:
            if min_wall <= 0:
                messages.append(
                    "P0 floor: VMIN min-hold not exposed on this rail "
                    "(baseline 0) — slot 3 left uncontrolled."
                )
                return messages
            floor_mv = max(450.0, floor_mv)
            target_uV = int(round(floor_mv * 1000))
            base_min = min_wall - min_off
            offset = target_uV - base_min
            try:
                r = native.set_volt_rail_slot_offset(gpu, rail_bit, 3, offset, None)
            except Exception as exc:
                messages.append(f"Warning: VMIN floor failed: {exc}")
            else:
                applied = int(r.get("applied_value", offset) or offset)
                messages.append(
                    f"P0 floor → VMIN offset {applied} µV (min hold = {floor_mv:g} mV)."
                )
        # Refresh the p0 snapshot so handles/indicators/baselines track the
        # new walls (forced: the walls themselves moved).
        self.app.after(0, lambda: self.ensure_p0_bounds(gpu, force=True))
        return messages

    def _on_wall_applied(self, eff_mv: float, rail_bit: Optional[int] = None) -> None:
        """Update the solid effective line after a wall SET lands.

        The value is recorded per rail; only an apply on the ACTIVE curve's
        rail moves the visible line (and drops that rail's pending drag).
        """
        if self._cleaned_up:
            return
        bit = self._p0_rail_bit if rail_bit is None else int(rail_bit)
        self._p0_effective_by_rail[bit] = eff_mv
        if bit != self._active_p0_rail_bit():
            return
        self._p0_effective_wall_mv = eff_mv
        self._pending_wall_mv = None
        self._redraw()

    def _on_reset_button_press(self, event) -> None:
        """Record Shift at Reset-press time (Tk button commands carry no
        modifier state; the <Button-1> binding fires before the command)."""
        # 0x0001 = Shift mask in the X/Tk modifier bitfield.
        self._reset_with_shift = bool(event.state & 0x0001)

    def _reset_vfp(self):
        """Reset the active curve to default (selected-curve semantics).

        Reset (no Shift) routes PER POINT: publicly writable runs go to the
        open ``set_vfp_range_delta`` 0, Fixed runs (and every point of a
        private-only curve) to the per-point mode-0 clear with the
        raw-converted fallback (delta 0 → the raw f-offset that zeroes the
        effect). A hybrid GPC curve therefore clears BOTH tables — the
        private offsets stack on the public ones, so clearing one alone leaves
        the curve displaced. Never touches other curves' segments.

        Shift+Reset on a curve with a private segment (private or hybrid) →
        ``reset_vfp_private`` (the reset-private-vftable-offset path): ONE RMW
        write clearing every point on the bank — the per-point loop is
        O(points) private SetControl escapes, painfully slow on wide Pascal
        banks. This is also the recovery path for private offsets already
        written by an older build, so a curve whose points now route public
        keeps it (a hybrid curve ALSO zeroes its public runs here).

        Every reset ALSO clears the matching ClkDomains GLOBAL offset(s)
        (see _CURVE_WRITE_BIT): curve-point offsets and domain global
        offsets are separate RM storage — resetting only the curve would
        leave a global offset still shifting the domain. The whole-bank
        Shift+Reset clears the global offsets of ALL domains.
        """
        curve = self._curves.get(self._active_curve)
        if curve is None:
            self.app.console.append("[GUI] No active curve to reset.\n")
            return
        gpu = self.app.selected_gpu_target()
        cid = curve.curve_id.upper()

        shift_full = self._reset_with_shift
        self._reset_with_shift = False
        # Server Pascal dual-plane: EVERY reset path routes through the
        # paired write with target 0. Reset is a sequential fill of 0 and
        # index order is LETHAL there — zeroing plane A point n while its
        # plane B counterpart (n+80) still holds a positive offset violates
        # A >= B (non-monotonic table → soft hang, possibly reboot-only
        # recovery). The paired controller lowers plane B first, then plane
        # A — including the Shift+Reset path: the whole-bank single-RMW
        # reset (reset_vfp_private) has an uncontrollable internal record
        # order and must NOT run on dual-plane cards.
        if curve.write_mode == "private" and getattr(self, "_dual_plane_gpc", False):

            def reset_paired(native, gpu=gpu) -> str:
                # reset_vfp_pair_offset is the CONVERGE controller (both
                # planes to 0, B first) — the OC-apply ratchet never lowers
                # plane A, so it must not be used for resets.
                r = native.reset_vfp_pair_offset(gpu)
                if isinstance(r, dict) and r.get("supported") is False:
                    return "Paired dual-plane reset unsupported on this GPU."
                return (
                    "Successfully reset GPC OC + GPC LIM (ordered paired: plane B "
                    "80–159 → 0, then plane A 0–79 → 0)."
                )

            self.app.console.append(
                "[GUI] Reset: ordered paired clear (plane B first — index order is "
                "lethal on dual-plane cards)…\n"
            )
            self.app.run_native_action(
                "reset VFP paired dual-plane",
                reset_paired,
                on_finished=lambda _rc: self.app.after(0, self._refresh_curve),
            )
            return

        if shift_full and _has_private_segment(curve):
            bank = curve.bank
            # Points the PUBLIC table owns on this curve (empty for a
            # private-only segment): the bank clear cannot reach them, and on
            # a hybrid curve they hold a real offset of their own.
            pub_runs = _public_runs_for(curve)

            def reset_full(
                native, gpu=gpu, bank=bank, cid=cid, pub_runs=pub_runs
            ) -> str:
                r = native.reset_vfp_private(gpu, bank, None)
                if isinstance(r, dict) and r.get("supported") is False:
                    base = f"private whole-bank reset unsupported on {cid}."
                else:
                    count = r.get("points_reset") if isinstance(r, dict) else None
                    count_txt = f", {count} points cleared" if count else ""
                    base = (
                        f"Successfully reset ALL {cid} curve points "
                        f"(private whole-bank{count_txt})."
                    )
                if pub_runs:
                    applied = 0
                    for frm, to in pub_runs:
                        try:
                            native.set_vfp_range_delta(gpu, frm, to, 0)
                        except Exception as exc:
                            base += f" Warning: failed public reset {frm}-{to}: {exc}."
                            continue
                        applied += 1
                    base += (
                        f" Public points also zeroed ({applied}/{len(pub_runs)} "
                        f"run(s))."
                    )
                # Global counterpart: zero EVERY domain's global offset
                # (the reset-private-freq-domain-global-offset footprint).
                return f"{base} {self._all_domain_global_reset(native, gpu)}"

            self.app.console.append(
                "[GUI] Shift+Reset: clearing the whole private bank in one write…\n"
            )
            self.app.run_native_action(
                "reset VFP whole bank",
                reset_full,
                on_finished=lambda _rc: self.app.after(0, self._refresh_curve),
            )
            return

        if curve.write_mode == "public":
            # A per-point read means the curve's points may straddle both
            # tables, and a hybrid curve's seg_start/seg_end are PRIVATE point
            # ids — feeding those to the public writer would hit the wrong
            # points, so walk the VISIBLE range. Without the read (legacy
            # public curve) the segment bounds ARE the public range.
            if getattr(curve, "public_writable", None):
                s, e = 0, len(curve.public_writable) - 1
                runs = _reset_runs(curve, s, e)
            else:
                s, e = curve.seg_start, curve.seg_end
                runs = [("public", s, e, 0)]
            pub_runs = [(frm, to) for route, frm, to, _d in runs if route == "public"]
            priv_runs = [(frm, to) for route, frm, to, _d in runs if route == "private"]
            class_name = _curve_meta_for(curve.curve_id)["class"]
            defaults_mhz = list(curve.defaults)
            seg_start, bank = curve.seg_start, curve.bank

            def reset_public(
                native,
                gpu=gpu,
                s=s,
                e=e,
                cid=cid,
                curve_id=curve.curve_id,
                pub_runs=pub_runs,
                priv_runs=priv_runs,
                class_name=class_name,
                defaults_mhz=defaults_mhz,
                seg_start=seg_start,
                bank=bank,
            ) -> str:
                for frm, to in pub_runs:
                    native.set_vfp_range_delta(gpu, frm, to, 0)
                base = f"Successfully reset {cid} curve to default ({s}–{e}, public)."
                if priv_runs:
                    mode, cleared, supported = _clear_private_runs(
                        native,
                        gpu,
                        bank,
                        seg_start,
                        priv_runs,
                        class_name,
                        defaults_mhz,
                    )
                    if not supported:
                        base += " Private Fixed point clear unsupported."
                    else:
                        base += (
                            f" {cleared} Fixed point(s) cleared on the private "
                            f"table ({mode}, bank {bank}) — they do not show in "
                            f"the public read."
                        )
                return f"{base}{self._domain_global_reset_note(native, gpu, curve_id)}"

            self.app.run_native_action(
                "reset VFP deltas",
                reset_public,
                on_finished=lambda _rc: self.app.after(0, self._refresh_curve),
            )
            return

        bank = curve.bank
        base = curve.seg_start
        end_idx = curve.seg_end
        class_name = _curve_meta_for(curve.curve_id)["class"]
        defaults_mhz = list(curve.defaults)

        def reset_private(
            native,
            gpu=gpu,
            bank=bank,
            base=base,
            end_idx=end_idx,
            class_name=class_name,
            defaults_mhz=defaults_mhz,
            cid=cid,
        ) -> str:
            mode, _cleared, supported = _clear_private_runs(
                native,
                gpu,
                bank,
                base,
                [(0, end_idx - base)],
                class_name,
                defaults_mhz,
            )
            if not supported:
                return f"private reset unsupported on {cid}."
            return f"Successfully reset {cid} (private {mode}, {base}–{end_idx})."

        def reset_private_and_global(native, gpu=gpu, curve_id=curve.curve_id) -> str:
            base = reset_private(native)
            return f"{base}{self._domain_global_reset_note(native, gpu, curve_id)}"

        self.app.run_native_action(
            "reset VFP deltas",
            reset_private_and_global,
            on_finished=lambda _rc: self.app.after(0, self._refresh_curve),
        )

    def _domain_global_reset_note(self, native, gpu: str, curve_id: str) -> str:
        """Console note zeroing the curve's ClkDomains WRITE-record global
        offset (freq + volt plane slots).

        Private-table curve-point offsets and domain GLOBAL offsets are
        separate RM storage — a curve reset alone leaves a global offset
        still shifting the domain, so every single-curve reset also fires
        the corresponding domain global reset (the per-domain form of the
        reset-private-freq-domain-global-offset CLI command). Empty string
        when the curve has no WRITE bit (unknownN curves).

        The global offset is a NET when the driver attaches other domains to
        this one (the OC tab's relation): resetting the XBAR curve zeroes the
        XBAR net and re-parks SYS/HOST at theirs — the old write-0-to-bit1-
        and-bit3 also wiped SYS's own offset on the way. Plane slots are
        generation-dependent (Blackwell 50系: 2/3).
        """
        bit = _CURVE_WRITE_BIT.get(curve_id)
        if bit is None:
            return ""
        from src.tabs.dashboard.sections.overclock import OverclockTab

        oc = getattr(self.app, "tab_overclock", None)
        freq_slot, volt_slot = (
            (2, 3) if getattr(oc, "_is_blackwell_gpu", False) else (0, 1)
        )
        relation = getattr(oc, "_fabric_relation", None)
        parents = relation() if callable(relation) else None
        label = _curve_meta_for(curve_id)["label"]
        if curve_id == "gpc" and getattr(self, "_dual_plane_gpc", False):
            label = "GPC LIM"
        if parents is None:
            # Relation unknown for this card: the fabric bits cannot be
            # resolved, so their reset refuses (the message explains why) —
            # GPC/MEM never carry a parent term and zero as they always did.
            in_relation = OverclockTab._is_fabric_row_bit(bit)
        else:
            in_relation = bit in parents or any(bit in ps for ps in parents.values())
        if in_relation:
            return " " + OverclockTab._reset_fabric_row_action(
                native, gpu, label, bit, parents, freq_slot, volt_slot
            )
        return " " + OverclockTab._reset_clk_domain_action(
            native, gpu, label, (bit,), (freq_slot, volt_slot)
        )

    def _all_domain_global_reset(self, native, gpu: str) -> str:
        """All-domains ClkDomains global offset reset — the footprint of
        the reset-private-freq-domain-global-offset CLI command: every
        WRITE record query_private_freq_domain_info exposes, on both
        plane slots (10~40系 0/1, Blackwell 50系 2/3), unsupported bits
        warn and the rest continue. Bound to the VF curve's whole-bank
        (Shift+Reset) reset for the same separate-storage reason as the
        single-curve note."""
        from src.tabs.dashboard.sections.overclock import OverclockTab

        oc = getattr(self.app, "tab_overclock", None)
        slots = (2, 3) if getattr(oc, "_is_blackwell_gpu", False) else (0, 1)
        return OverclockTab._reset_all_clk_domains_action(native, gpu, slots)
