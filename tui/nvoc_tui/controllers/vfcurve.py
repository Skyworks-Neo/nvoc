from __future__ import annotations

import os
import re
import sys
import threading

from rich.text import Text
from textual.widgets import Button, Checkbox, Input, Select
from textual_plotext import PlotextPlot

from ..models import CurveData
from ..parsing import (
    CURVE_META,
    CURVE_WRITE_BIT,
    curve_meta,
    build_vf_curves,
    compute_vf_plot_bounds_multi,
    extract_ext_curves,
    find_curve_point_for_voltage,
    group_route_runs,
    load_vf_curve_deltas,
    public_vfp_unsupported,
    reverse_lookup_voltage,
    route_for_index,
    write_vf_curve_points,
)
from ..widgets import mnemonic_text
from .base import PaneController
from .overclock import OverclockController

# Per-curve plotext colors: (current line, default scatter).
# The third curve's attribution moved HOST → SYS → MSD; the bit-5 offset
# A/B pinned MSD — see ClkVfSegment::domain_hint in nvapi-rs.
_CURVE_COLORS = {
    "gpc": ("cyan+", "white"),
    "xbar": ("orange+", "gray+"),
    "msd": ("magenta+", "gray+"),
}


def _curve_colors_for(cid: str) -> tuple[str, str]:
    """Color lookup with a yellow-green fallback for unknownN curves
    (plotext's fixed 16-color terminal palette has no yellow-green:
    yellow ≈ light, green ≈ dark)."""
    return _CURVE_COLORS.get(cid) or ("yellow", "green")


_PLOT_MARKER_ASCII = "*"
_PLOT_MARKER_BRAILLE = "braille"


def _stdin_is_linux_console() -> bool:
    """True when stdin is a kernel virtual console (VT).

    The VT renders with the kernel console font, which has no braille
    glyphs. SSH and tmux sessions run on ptys and report False."""
    try:
        name = os.ttyname(sys.__stdin__.fileno())
    except (AttributeError, ValueError, OSError):
        return False
    return re.fullmatch(r"/dev/tty\d+", name) is not None


def plot_marker() -> str:
    """plotext point marker suited to the current terminal.

    Braille (U+2800–U+28FF) gives plotext sub-cell resolution, but the
    Linux console font has no braille glyphs: the kernel draws the code
    point/placeholder instead, turning the VF curve into noise (seen on a
    server's directly attached screen). ``TERM=linux`` or a ``/dev/ttyN``
    stdin identifies that console; SSH, tmux and graphical terminals keep
    braille. ``NVOC_TUI_PLOT_MARKER=braille|ascii`` forces either choice
    (e.g. tmux attached to a VT, where the pty hides the console font).
    """
    override = os.environ.get("NVOC_TUI_PLOT_MARKER", "").strip().lower()
    if override in ("braille", "ascii"):
        return _PLOT_MARKER_BRAILLE if override == "braille" else _PLOT_MARKER_ASCII
    if os.environ.get("TERM", "").strip().lower() == "linux":
        return _PLOT_MARKER_ASCII
    if _stdin_is_linux_console():
        return _PLOT_MARKER_ASCII
    return _PLOT_MARKER_BRAILLE


_CURVE_ORDER = ("gpc", "gpc_oc", "xbar", "msd")

# ── Curve → VoltRails rail mapping (display-only in the TUI) ──
# GPC/MSD ride the PRIMARY rail (lowest bit — the core rail); XBAR and the
# Pascal-HBM MEM curve are fed by the SECONDARY rail (RTX 50-series MSVDD /
# GP100·GV100 HBM). Single-rail parts resolve every curve to the primary.
_SECONDARY_RAIL_CURVES = ("xbar", "mem", "gpc_oc")


def _curve_direct_readable(curve_id: str) -> bool:
    """Whether the live crosshair must DIRECT-READ this curve's domain.

    True for xbar/msd/mem — curves whose live clock only the private
    MEASURE_FREQ path can see (the dashboard poll has no public clock for
    them). GPC is False even though it has a domain_bit: its operating point
    is fed by the dashboard's public Graphics clock instead. unknownN curves
    have no domain_bit. Replaces the old hardcoded ("xbar", "sys") gates
    that left MEM (HBM) crosshair-less.
    """
    return curve_id != "gpc" and curve_meta(curve_id)["domain_bit"] is not None


def _discovered_cids(curves: dict) -> list[str]:
    """Canonical display order: GPC → XBAR → MSD → others (dict order;
    build_vf_curves already returns the dict canonically sorted, so the
    tail is unknownN in discovery order)."""
    known = [cid for cid in _CURVE_ORDER if cid in curves]
    return known + [cid for cid in curves if cid not in _CURVE_ORDER]


def _runs_for(
    curve: CurveData, start: int, end: int
) -> list[tuple[str, int, int, int]]:
    """Per-point write runs over an inclusive VISIBLE range, deltas zeroed."""
    routes = [route_for_index(curve, i) for i in range(start, end + 1)]
    return group_route_runs(routes, [0] * len(routes), start)


def _clear_private_runs(
    native,
    gpu: str,
    bank: int,
    seg_start: int,
    runs: list[tuple[int, int]],
    class_name: str,
    defaults_mhz: list[float],
) -> tuple[str, int, bool]:
    """Zero the private points behind VISIBLE-index runs ``[(frm, to), …]``.

    mode-0 (kHz offset 0) per point; when the family rejects it, the
    raw-converted mode-1 clear for that run (delta 0 → the raw f-offset that
    zeroes the effect, ≈ D0 per the g(def) prior). Returns ``(mode, cleared,
    supported)`` with mode "mode-0" / "raw" / "mode-0+raw"; ``supported`` is
    False when the final write reports the family unsupported.
    """
    modes: list[str] = []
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


class VFCurveController(PaneController):
    def __init__(self, app) -> None:
        super().__init__(app)
        self.poll_timer = None
        self.refresh_inflight = False
        self._refresh_lock = threading.Lock()
        # Multi-curve state (TUI port of the GUI selector, minus editing).
        self._curves: dict[str, CurveData] = {}
        self._active_curve = "gpc"
        self._curve_visible: dict[str, bool] = {}
        self._direct_read_inflight = False
        # EXT-slot domain-current overlays (display-only; see parsing.
        # extract_ext_curves) — Turing gpc block: XBAR/SYS/MSD/HOST,
        # Ampere/Ada xbar block: SYS/MSD/HOST. Visibility-togglable in
        # the selector row, never activatable (no writable points).
        self.domain_curves: list[dict] = []
        self._domain_visible: dict[str, bool] = {}
        # Labels ever mounted as selector checkboxes (stale ones hide).
        self._synced_ext_labels: set[str] = set()
        # Last option list pushed to the curve Select (suppresses no-op
        # set_options calls — each one posts Changed events).
        self._synced_options: list | None = None
        # True while (and shortly after) _sync_curve_widgets writes widget
        # state programmatically. Select/Checkbox Changed events posted by
        # those writes are processed while this is still set (queue order:
        # they precede the call_after_refresh that clears it), so the app
        # handlers can drop them as echoes. Without this, a stale echo can
        # be mistaken for a real switch and re-write the widgets, resonating
        # into an unbounded switch ping-pong (each hop = full plot render +
        # a Log thread worker that never completes under load).
        self._syncing = False
        # P0 voltage-boundary display lines (deep red floor/ceiling + light
        # red effective). Pure display — no drag/apply in the TUI. Cached
        # once per GPU (hardware walls are immutable), like the GUI. The
        # per-rail map lets the lines follow the ACTIVE curve's rail
        # (gpc/msd → primary, xbar/mem → the secondary HBM/MSVDD rail).
        self._p0_bounds: dict | None = None
        self._p0_bounds_gpu: str | None = None
        self._p0_rails: list = []  # raw p0_rails payload
        self._p0_bounds_by_rail: dict[int, dict] = {}  # rail_bit → bounds
        # vBIOS GPU Boost 2.0 ladder (Maxwell/Kepler) — read-only overlay.
        # Queried once per GPU: the image read is a multi-escape loop and
        # the ROM contents don't change under a running session.
        self._bios_curve: dict | None = None
        self._bios_curve_gpu: str | None = None
        # A refresh requested while another was inflight (e.g. a GPU switch
        # racing the auto-refresh tick): re-run once the inflight one lands,
        # so the new GPU's verdict (curve or none) is final.
        self._refresh_pending = False

    def _curve_label(self, curve_id: str) -> str:
        """Display label with the dual-plane rename: on server Pascal
        dual-plane cards the PUBLIC GPC curve is the LIM (voltage-side
        PRE-OC limit) plane; the merged private curve is GPC OC."""
        label = curve_meta(curve_id)["label"]
        if curve_id == "gpc" and getattr(self, "_dual_plane_gpc", False):
            return "GPC LIM"
        return label

    def auto_refresh_label(self) -> Text:
        state = "On" if self.app.config_data.vfcurve.auto_refresh else "Off"
        return mnemonic_text("A", f"uto Refresh: {state}")

    def set_poll_timer(self, enabled: bool) -> None:
        self.app.config_data.vfcurve.auto_refresh = enabled
        self.app.save_config()
        if self.poll_timer is not None:
            self.poll_timer.stop()
            self.poll_timer = None
        if enabled:
            self.poll_timer = self.app.set_interval(2.0, self.tick, pause=False)
        try:
            self.app.query_one(
                "#vf-auto-refresh", Button
            ).label = self.auto_refresh_label()
        except Exception:
            pass
        if (
            enabled
            and not self.app.native_service.action_state.running
            and not self.is_refresh_inflight()
        ):
            self.refresh_curve()

    def activate_shortcut(self, target_id: str) -> bool:
        if target_id in {
            "vf-path",
            "vf-range-start",
            "vf-lock-value",
            "vf-mem-min",
        }:
            self.app.query_one(f"#{target_id}", Input).focus()
            return True
        if target_id == "vf-freq-api":
            self.app.query_one("#vf-freq-api", Select).focus()
            return True
        return self.handle_button(target_id)

    def tick(self) -> None:
        if self.app.native_service.action_state.running or self.is_refresh_inflight():
            return
        self.refresh_curve()

    def is_refresh_inflight(self) -> bool:
        with self._refresh_lock:
            return self.refresh_inflight

    def _begin_refresh(self) -> bool:
        with self._refresh_lock:
            if self.refresh_inflight:
                return False
            self.refresh_inflight = True
            return True

    def _end_refresh(self) -> None:
        with self._refresh_lock:
            self.refresh_inflight = False

    def sync_from_ui(self) -> None:
        self.app.config_data.vfcurve.default_path = self.app.query_one(
            "#vf-path", Input
        ).value.strip()
        self.app.save_config()

    def refresh_curve(self) -> None:
        if not self._begin_refresh():
            # Inflight — remember the request and re-run after it lands
            # (see _consume_pending_refresh). Without this, a GPU switch
            # arriving mid-flight would be swallowed by the inflight guard
            # and the previous GPU's curve would linger on the plot.
            self._refresh_pending = True
            return
        try:
            gpu = self.app.selected_gpu_target()
        except Exception:
            self._end_refresh()
            raise
        if gpu is None:
            self._end_refresh()
            self.clear_plot("No GPU selected.")
            return

        def worker() -> None:
            gpc_points: list[dict] | None = None
            gpc_err: str | None = None
            clk_data: dict | None = None
            domain_info: dict | None = None
            try:
                gpc_points = self.app.native_service.query_public_vftable(gpu)
            except Exception as exc:
                gpc_err = str(exc)
            try:
                clk_data = self.app.native_service.query_private_vftable(gpu)
            except Exception:
                clk_data = None
            # ClkDomains offsets (slot0 kHz / slot1 µV readback) feed the
            # effective-curve synthesis; best-effort like the others.
            try:
                domain_info = self.app.native_service.query_private_freq_domain_info(
                    gpu
                )
            except Exception:
                domain_info = None
            try:
                self.app.call_from_thread(
                    self.on_curve_loaded, gpc_points, gpc_err, clk_data, domain_info
                )
            except Exception:
                self._end_refresh()
                raise

        try:
            self.app.native_service.submit_query(worker)
        except Exception:
            self._end_refresh()
            raise

    def on_gpu_changed(self) -> None:
        """GPU switch: drop the previous GPU's curve and reload for the new one.

        The old curve's point indices / voltages / lock state / P0 walls are
        meaningless against another part — clear them immediately (the plot
        says "loading" rather than showing stale data), then re-query. A GPU
        with no V/F interface stays cleared ("not supported") once the
        refresh lands.
        """
        self._curves = {}
        self._curve_visible = {}
        self._active_curve = "gpc"
        self.app.cache.vf_curve_points = None
        self.app.cache.vf_curves = None
        self.app.cache.curve_visible = {}
        self.app.cache.active_curve = "gpc"
        self.app.cache.vf_live_point = None
        self._p0_bounds = None
        self._p0_rails = []
        self._p0_bounds_by_rail = {}
        self._p0_bounds_gpu = None
        # The vBIOS ladder is per-ROM — a Maxwell/Kepler ladder left in
        # _bios_curve would overlay the new part's driver curve (observed:
        # Maxwell vbios-parsed ladder lingering on a Pascal VF chart).
        self._bios_curve = None
        self._bios_curve_gpu = None
        self.clear_plot("Loading VF curve…")
        self._sync_curve_widgets()
        self.refresh_curve()

    def _consume_pending_refresh(self) -> None:
        """Run one deferred refresh when one was requested mid-flight."""
        if self._refresh_pending:
            self._refresh_pending = False
            self.refresh_curve()

    def on_curve_loaded(
        self,
        gpc_points: "list[dict] | None",
        gpc_err: str | None,
        clk_data: dict | None,
        domain_info: dict | None = None,
    ) -> None:
        self._end_refresh()
        # Desktop Pascal: the private frequency scale is unreliable — the
        # public read stays the sole GPC authority (see build_vf_curves).
        # getattr: test doubles construct bare namespaces (no arch field).
        gpu_desc = self.app.current_gpu()
        arch = str(getattr(gpu_desc, "arch", None) or "")
        pascal = arch.strip().lower() == "pascal"
        curves = build_vf_curves(
            gpc_points, gpc_err, clk_data, domain_info, pascal=pascal
        )
        self.app.cache.vf_curve_points = gpc_points if curves else None
        self.app.cache.vf_curves = curves
        # Segment scale-correction tag (Pascal driver defect): the private
        # GPC values went through the (f+50)/2 decode.
        if curves and any(
            isinstance(s, dict) and s.get("freq_scale_corrected")
            for s in (clk_data or {}).get("segments", [])
        ):
            self.app.write_log(
                "private GPC frequencies exceeded 3000 MHz on Pascal — "
                "applied the (f+50)/2 driver-scale correction (corrected)."
            )
        if curves is None:
            self._curves = {}
            self._curve_visible = {}
            self.domain_curves = []
            self._domain_visible = {}
            self.app.cache.curve_visible = {}
            self.app.cache.vf_live_point = None
            if gpc_err and not public_vfp_unsupported(gpc_err):
                self.app.write_log(f"pynvoc VFP curve query failed: {gpc_err}")
            # No driver VF interface (unsupported OR failed — the legacy
            # generations error out in various ways): the vBIOS GPU Boost
            # 2.0 ladder is THE curve representation. _show_bios_fallback
            # keeps the verdict message when this GPU has no ladder table.
            self.clear_plot(
                "VF curve not supported on this GPU."
                if public_vfp_unsupported(gpc_err)
                else "VF curve query failed."
            )
            self._show_bios_fallback()
            self._sync_curve_widgets()
            self._consume_pending_refresh()
            return
        # Carry over visibility (default: every discovered curve visible) and
        # keep the active curve valid (must exist and be visible).
        prev_visible = self._curve_visible or {}
        self._curves = curves
        # Server Pascal dual-plane: the public GPC curve renders as GPC LIM
        # (the voltage-side PRE-OC limit plane); the merged private curve
        # is GPC OC.
        self._dual_plane_gpc = "gpc_oc" in curves
        self._curve_visible = {cid: prev_visible.get(cid, True) for cid in curves}
        # EXT-slot domain-current overlays (display-only). A label that
        # collides with a main curve is KEPT — Ada's xbar block fills an
        # MSD-scale ext slot alongside the msd main segment; the draw
        # path tags the overlay "·ext" so the lines stay distinguishable.
        self.domain_curves = extract_ext_curves(clk_data)
        prev_ext = self._domain_visible
        self._domain_visible = {
            e["label"]: prev_ext.get(e["label"], True) for e in self.domain_curves
        }
        if self._active_curve not in curves or not self._curve_visible.get(
            self._active_curve
        ):
            self._active_curve = next(
                (cid for cid in curves if self._curve_visible.get(cid)), "gpc"
            )
        self.app.cache.curve_visible = dict(self._curve_visible)
        self.app.cache.active_curve = self._active_curve
        self.app.cache.vf_live_point = None
        self.render_plot()
        self._sync_curve_widgets()
        # P0 voltage-boundary lines: queried once per GPU (cache hit on
        # repeat refresh), so this never adds a per-tick NVAPI read.
        try:
            p0_gpu = self.app.selected_gpu_target()
        except Exception:
            p0_gpu = None
        if p0_gpu is not None:
            self._ensure_p0_bounds(p0_gpu)
        # NOTE: the BIOS ladder is fetched ONLY from the fallback path
        # (_show_bios_fallback, unsupported/failure verdicts) — Pascal and
        # later render the driver curve and must never parse the vBIOS.
        if (
            _curve_direct_readable(self._active_curve)
            and not self._direct_read_inflight
        ):
            self._kick_direct_read(self._active_curve)
        self._consume_pending_refresh()

    def clear_plot(self, title: str) -> None:
        try:
            widget = self.app.query_one("#vf-plot", PlotextPlot)
        except Exception:
            return  # pane not composed / being torn down
        plt = widget.plt
        plt.clear_figure()
        plt.clear_data()
        plt.clear_color()
        plt.title(title)
        plt.xlabel("mV")
        plt.ylabel("MHz")
        widget.refresh()

    def render_plot(self) -> None:
        curves = self._curves or {}
        if not curves:
            # No driver curve: on Maxwell/Kepler the vBIOS ladder IS the
            # curve representation — render it alone instead of the
            # "No VF curve loaded" placeholder.
            ladder_pts = self._bios_ladder_points()
            if ladder_pts:
                self._render_bios_only_plot(ladder_pts)
                return
            self.clear_plot("No VF curve loaded.")
            return
        visible = [
            curves[cid]
            for cid in _discovered_cids(curves)
            if self._curve_visible.get(cid, True)
        ]
        if not visible:
            self.clear_plot("No VF curve visible.")
            return
        active_id = self._active_curve if self._active_curve in curves else "gpc"
        active = curves.get(active_id) if self._curve_visible.get(active_id) else None
        try:
            widget = self.app.query_one("#vf-plot", PlotextPlot)
        except Exception:
            return  # pane not composed / being torn down
        plt = widget.plt
        plt.clear_figure()
        plt.clear_data()
        plt.clear_color()
        marker = plot_marker()
        for curve in visible:
            current_color, default_color = _curve_colors_for(curve.curve_id)
            label = self._curve_label(curve.curve_id)
            plt.plot(
                curve.voltages,
                curve.frequencies,
                marker=marker,
                color=current_color,
                label=label,
            )
            plt.scatter(
                curve.voltages, curve.defaults, marker=marker, color=default_color
            )
            # Effective series: the base curve forward-shifted by its own
            # ClkDomains slot0/slot1 offsets (positive-slot1 display — the
            # public read is broken there, the private table only carries
            # defaults). Display-only overlay, never an edit target. Yellow:
            # distinct from every current-line hue (gpc's is cyan+).
            eff = curve.effective
            if eff is not None and eff.applicable:
                plt.plot(
                    eff.voltages,
                    eff.freqs,
                    marker=marker,
                    color="yellow",
                    label=f"{label} EFF",
                )
        # EXT-slot domain-current overlays (display-only dotted-ish series;
        # see parsing.extract_ext_curves). Plotext palette note: magenta+
        # renders red on some terminal shaders — stick to the verified
        # orange+/cyan+/yellow/green hues.
        _EXT_PLOTEXT_COLORS = {
            "XBAR": "orange+",
            "SYS": "yellow",
            "MSD": "cyan+",
            "HOST": "green",
        }
        for ext in self.domain_curves:
            if not self._domain_visible.get(ext["label"], True):
                continue
            plt.plot(
                ext["volts"],
                ext["freqs"],
                marker=marker,
                color=_EXT_PLOTEXT_COLORS.get(ext["label"], "yellow"),
                label=f"{ext['label']}·ext",
            )
        # vBIOS GPU Boost 2.0 ladder (Maxwell/Kepler): read-only overlay in
        # the same dual-line style as the GUI — upper bound (V_max) cyan+,
        # lower bound (V_min) white (the new-card GPC pair), dim-cyan
        # horizontal segments as the band between. Deliberately NOT green:
        # the live crosshair is green+ and the two must not be confusable.
        ladder_pts = self._bios_ladder_points()
        if ladder_pts:
            for i, p in enumerate(ladder_pts):
                plt.plot(
                    [p["v_min_mv"], p["v_max_mv"]],
                    [p["freq_mhz"], p["freq_mhz"]],
                    marker=marker,
                    color="cyan",
                    label="BIOS Range" if i == 0 else None,
                )
            plt.plot(
                [p["v_max_mv"] for p in ladder_pts],
                [p["freq_mhz"] for p in ladder_pts],
                marker=marker,
                color="cyan+",
                label="BIOS Max",
            )
            plt.plot(
                [p["v_min_mv"] for p in ladder_pts],
                [p["freq_mhz"] for p in ladder_pts],
                marker=marker,
                color="white",
                label="BIOS Min",
            )
        # Live crosshair only on the active curve: GPC frequency from the
        # dashboard status feed, XBAR/MSD from the direct-read poll path.
        # The crosshair VOLTAGE is the rail current on every curve (the
        # dashboard sweep's rail_volts["GPC"] for GPC, the direct-read
        # rail poll for the fabric curves): the public status voltage is a
        # quantized setpoint (pinned 900 mV under load live-observed) while
        # the private VoltRails current is live-sensed (910-920 mV the same
        # moment) — one true source, no 5-20 mV split between curves.
        # Hidden curves are neither plotted nor polled.
        live_point: tuple[float, float] | None = None
        # Single measured working-point crosshair, green on every curve.
        live_color = "green+"
        live_voltage: float | None = None
        if active is not None:
            if active_id == "gpc":
                rail_volts = self.app.cache.rail_volts
                if rail_volts:
                    live_voltage = rail_volts[0][1]
                else:
                    live_voltage = self.app.cache.status.get("voltage_mv")
                live_clock = self.app.cache.status.get("gpu_clock_mhz")
                if isinstance(live_voltage, (int, float)) and isinstance(
                    live_clock, (int, float)
                ):
                    live_point = (float(live_voltage), float(live_clock))
            else:
                cached_point = self.app.cache.vf_live_point
                if cached_point is not None:
                    live_point = cached_point
        if live_point is not None:
            plt.scatter(
                [live_point[0]],
                [live_point[1]],
                marker=marker,
                color=live_color,
                label="Live Point",
            )
            plt.vline(live_point[0], color=live_color)
            plt.hline(live_point[1], color=live_color)
        # Lock + working-point markers stay on the active curve (the public
        # lock concepts only apply to one curve at a time).
        lock_point: tuple[float, float] | None = None
        lock_voltage_mv: float | None = None
        lock_voltage = self.app.cache.status.get("vfp_lock_mv")
        # >0 gate: a 0 mV lock is physically impossible — it is the
        # broken-public-VFP-plane signature (positive gpc slot1 zeroes the
        # lock read alongside the table; live V100 2026-09-01), never a
        # real lock to draw.
        if (
            active is not None
            and isinstance(lock_voltage, (int, float))
            and (lock_voltage > 0)
        ):
            lock_voltage_mv = float(lock_voltage)
            lock_curve_point = find_curve_point_for_voltage(
                active.voltages, active.frequencies, lock_voltage_mv
            )
            if lock_curve_point is not None:
                lock_point = (lock_voltage_mv, lock_curve_point[1])
        if lock_point is not None:
            # A single vertical line at the lock voltage — no horizontal
            # marker: the lock clamps voltage, it doesn't pin frequency, so
            # any hline would just be a (wrong after clamping) reverse curve
            # lookup like the old working-point line was.
            plt.vline(lock_point[0], color="orange+")
            plt.text(
                "Locked at {} mV".format(lock_voltage_mv),
                lock_point[0],
                0,
                color="orange+",
                alignment="right",
            )
        # No separate "working point" line: the live crosshair IS the working
        # point. The old green hline reverse-looked-up the curve at the live
        # voltage, which goes wrong once the P0 voltage floor (effective wall
        # / Volt Limit) clamps the rail — the running GPC frequency no longer
        # matches the curve value at that voltage — and, being drawn after
        # the crosshair, it overprinted the (correct) live hline anyway.
        bounds = compute_vf_plot_bounds_multi(
            visible,
            live_point=live_point,
            lock_point=lock_point,
        )
        # EXT-slot overlays can sit outside the main curves' envelope —
        # widen the frame so they stay in view.
        if bounds is not None and self.domain_curves:
            (x_min, x_max), (y_min, y_max) = bounds
            for ext in self.domain_curves:
                if not self._domain_visible.get(ext["label"], True):
                    continue
                if ext["volts"]:
                    x_min = min(x_min, min(ext["volts"]))
                    x_max = max(x_max, max(ext["volts"]))
                if ext["freqs"]:
                    y_min = min(y_min, min(ext["freqs"]))
                    y_max = max(y_max, max(ext["freqs"]))
            bounds = ((x_min, x_max), (y_min, y_max))
        if bounds is not None:
            (x_min, x_max), (y_min, y_max) = bounds
            plt.xlim(x_min, x_max)
            plt.ylim(y_min, y_max)
        # P0 voltage-boundary vertical lines (display only). Deep red
        # (floor = min_hold, ceiling = min(vbios, vrm)) are immutable per-GPU;
        # light red is the live effective wall. All fall inside the curve's
        # voltage range by design — no axis adjustment. The walls follow the
        # ACTIVE curve's rail: gpc/msd → primary (lowest bit, core); xbar/mem
        # → the second bit when present (Pascal-HBM MEM rail, 50-series
        # MSVDD); single-rail parts fall back to the primary for every curve.
        p0 = self._active_p0_bounds()
        if isinstance(p0, dict):
            floor_uv = int(p0.get("min_hold_uV", 0) or 0)
            if floor_uv > 0:
                plt.vline(floor_uv / 1000.0, color="red")
            vbios_uv = int(p0.get("vbios_wall_uV", 0) or 0)
            vrm_uv = int(p0.get("vrm_max_wall_uV", 0) or 0)
            walls = [w for w in (vbios_uv, vrm_uv) if w > 0]
            if walls:
                plt.vline(min(walls) / 1000.0, color="red")
            # Workable-region indicator: a blue horizontal bar on the row
            # just above the x-axis, spanning floor → ceiling. Region
            # shading isn't expressible in plotext (no background colors;
            # fill attempts drown the curve in marker noise), but a single
            # text-layer full-block row reads as a clean bar. That row is
            # below the curve's in-band segment (the curve only reaches the
            # bottom at its low-voltage end, left of the floor), so it
            # collides with nothing. Text length is in terminal columns —
            # convert the band's data width via the plot's column estimate.
            if (
                floor_uv > 0
                and walls
                and min(walls) > floor_uv
                and bounds is not None
                and widget.size.width > 0
            ):
                plot_cols = max(widget.size.width - 6, 10)  # minus y-axis gutter
                span_cols = int(
                    (min(walls) - floor_uv) / 1000.0 / (x_max - x_min) * plot_cols
                )
                if span_cols >= 2:
                    # Full-block glyphs render as a solid bar rather than a
                    # rule line — reads unmistakably as a region.
                    plt.text(
                        "█" * span_cols,
                        floor_uv / 1000.0,
                        y_min,
                        color="blue+",
                        alignment="left",
                    )
            eff_uv = int(p0.get("effective_wall_uV", 0) or 0)
            if eff_uv > 0:
                # The live wall gets a distinct hue from the immutable deep-red
                # floor/ceiling AND from the orange+ lock crosshair — plotext
                # has no named brown, so pass the 256-color code directly:
                # 130 = #af5f00 brown. (Integer color codes 0-255 are valid
                # plotext colors, same validation path as the names.)
                plt.vline(eff_uv / 1000.0, color=130)
        plt.title("VF Curve")
        plt.xlabel("mV")
        plt.ylabel("MHz")
        widget.refresh()

    # ── Curve selector: active switch + visibility (TUI subtraction) ──

    def poll_live(self) -> None:
        """Dashboard 1 Hz hook: re-render + kick a direct read for xbar/host."""
        if not self._curves:
            return
        self.render_plot()
        if (
            _curve_direct_readable(self._active_curve)
            and not self._direct_read_inflight
        ):
            self._kick_direct_read(self._active_curve)

    def _sync_curve_widgets(self) -> None:
        """Reflect curve discovery/active/visibility into the selector row.

        Tolerates a missing selector (bare-app tests, pre-compose) like
        ``set_poll_timer`` does. Every programmatic ``set_options``/
        ``value`` write posts Changed events back into the app handlers —
        mutating reactives from inside those same handlers can resonate
        into an unbounded event echo loop (pegged core + runaway memory).
        So each write happens only when the widget state actually differs
        from the target, and ``set_options`` (which resets the Select to
        blank — another Changed) only when the discovered set changed.
        """
        try:
            select = self.app.query_one("#vf-active-curve", Select)
        except Exception:
            return
        discovered = _discovered_cids(self._curves)
        options = [(self._curve_label(cid), cid) for cid in discovered] or [
            ("GPC", "gpc")
        ]
        if self._synced_options != options:
            self._synced_options = options
            select.set_options(options)
        self._syncing = True
        if select.value != self._active_curve:
            select.value = self._active_curve
        # Checkbox visibility: an undiscovered curve has nothing to toggle,
        # so its checkbox is hidden entirely (not merely disabled); with a
        # single discovered curve there is nothing to show/hide either —
        # hide the whole checkbox group until ≥2 curves exist.
        # The loop covers the discovered set PLUS every statically-marked-up
        # curve id (gpc/xbar/msd/mem): iterating only the discovered set left
        # an absent domain's static checkbox never visited, hence never
        # hidden — e.g. P100 (gpc+mem only) kept showing XBAR/MSD boxes.
        show_checkboxes = len(discovered) + len(self.domain_curves) >= 2
        static_cids = [cid for cid in CURVE_META if cid != "unknown"]
        all_cids = list(dict.fromkeys(discovered + static_cids))
        for cid in all_cids:
            try:
                checkbox = self.app.query_one(f"#vf-curve-{cid}", Checkbox)
            except Exception:
                # unknownN curves have no static checkbox — mount one into
                # the selector row on first sight (ids are stable per
                # refresh, so a later query_one finds it). Only discovered
                # curves get mounted; an absent static id stays absent.
                if cid not in self._curves:
                    continue
                try:
                    selector = self.app.query_one("#vf-curve-selector")
                    checkbox = Checkbox(
                        self._curve_label(cid),
                        value=True,
                        id=f"vf-curve-{cid}",
                        compact=True,
                    )
                    selector.mount(checkbox)
                except Exception:
                    continue
            checkbox.display = show_checkboxes and cid in self._curves
            # dual-plane rename: the static GPC checkbox relabels to GPC LIM
            if cid == "gpc" and getattr(self, "_dual_plane_gpc", False):
                try:
                    checkbox.label = self._curve_label(cid)
                except Exception:
                    pass
            want = cid in self._curves and self._curve_visible.get(cid, True)
            if checkbox.value != want:
                checkbox.value = want
        # EXT-overlay checkboxes (ids vf-curve-ext-<LABEL>): mounted on
        # first sight like unknownN, hidden when the label disappears from
        # a later refresh. Pure display state — no activation, no guards.
        current_labels = {e["label"] for e in self.domain_curves}
        for label in sorted(self._synced_ext_labels | current_labels):
            cid = f"ext-{label}"
            try:
                checkbox = self.app.query_one(f"#vf-curve-{cid}", Checkbox)
            except Exception:
                if label not in current_labels:
                    continue
                try:
                    selector = self.app.query_one("#vf-curve-selector")
                    checkbox = Checkbox(
                        f"{label}·ext",
                        value=True,
                        id=f"vf-curve-{cid}",
                        compact=True,
                    )
                    selector.mount(checkbox)
                except Exception:
                    continue
            checkbox.display = show_checkboxes and label in current_labels
            want = label in current_labels and self._domain_visible.get(label, True)
            if checkbox.value != want:
                checkbox.value = want
        self._synced_ext_labels = current_labels
        # Echoes posted above are drained before this runs (queue order),
        # so the sync window closes only after they have been ignored.
        self.app.call_after_refresh(self._end_widget_sync)

    def _end_widget_sync(self) -> None:
        self._syncing = False

    def _switch_active_curve(self, curve_id: str) -> None:
        """Select which curve apply/reset and the live crosshair target."""
        if curve_id not in self._curves or curve_id == self._active_curve:
            return
        if not self._curve_visible.get(curve_id, True):
            return  # activating a hidden curve makes no sense
        self._active_curve = curve_id
        self.app.cache.active_curve = curve_id
        self.app.cache.vf_live_point = None
        self.render_plot()
        self._sync_curve_widgets()
        if _curve_direct_readable(curve_id) and not self._direct_read_inflight:
            self._kick_direct_read(curve_id)
        curve = self._curves[curve_id]
        self.app.write_log(
            f"Active curve: {CURVE_META[curve_id]['label']} "
            f"({curve.source}, {curve.write_mode}{curve.public_read_note()})."
        )

    def _toggle_curve_visible(self, curve_id: str, checkbox=None) -> None:
        """Toggle a curve's visibility. Hidden curves are not drawn and not
        polled. Never leaves zero visible curves; vetoes snap the checkbox
        back."""
        if curve_id.startswith("ext-"):
            # EXT-overlay checkbox — pure display state, no guards.
            label = curve_id[len("ext-") :]
            if label in {e["label"] for e in self.domain_curves}:
                self._domain_visible[label] = not self._domain_visible.get(label, True)
                self.render_plot()
            return
        if curve_id not in self._curves:
            return
        currently = self._curve_visible.get(curve_id, True)
        if currently and curve_id == self._active_curve:
            if sum(1 for v in self._curve_visible.values() if v) <= 1:
                if checkbox is not None:
                    # Vetoed — snap the checkbox back OUTSIDE this Changed
                    # handler: mutating the reactive reentrantly from inside
                    # its own callback is what can resonate into an event
                    # echo loop (pegged core + runaway memory).
                    self.app.call_after_refresh(setattr, checkbox, "value", True)
                return
        self._curve_visible[curve_id] = not currently
        if not self._curve_visible.get(curve_id):
            if curve_id == self._active_curve:
                self.app.cache.vf_live_point = None
        if not self._curve_visible.get(self._active_curve, True):
            self._active_curve = next(
                (c for c, v in self._curve_visible.items() if v), self._active_curve
            )
            self.app.cache.vf_live_point = None
        self.app.cache.curve_visible = dict(self._curve_visible)
        self.app.cache.active_curve = self._active_curve
        self.render_plot()
        self._sync_curve_widgets()
        if (
            _curve_direct_readable(self._active_curve)
            and not self._direct_read_inflight
        ):
            self._kick_direct_read(self._active_curve)

    def _kick_direct_read(self, curve_id: str) -> None:
        """Direct physical clock read (0x527FC458) for the live crosshair."""
        curve = self._curves.get(curve_id)
        if curve is None or not self._curve_visible.get(curve_id, True):
            return
        if curve_id != self._active_curve or self._direct_read_inflight:
            return
        try:
            gpu = self.app.selected_gpu_target()
        except Exception:
            return
        if gpu is None:
            return
        domain_bit = curve_meta(curve_id)["domain_bit"]
        if domain_bit is None:
            return  # unknownN curves have no measurable domain bit
        # Snapshot for the completion callback (a refresh may replace the
        # curve dicts while the read is in flight).
        volts = list(curve.voltages)
        freqs = list(curve.frequencies)
        self._direct_read_inflight = True

        def worker() -> None:
            try:
                result = self.app.native_service.query_private_freq_domain_status(
                    gpu, domain_bit
                )
            except Exception:
                # _on_direct_read_done resets the inflight flag; without this
                # guard a raised escape leaves it stuck True forever and the
                # live crosshair silently dies (or retry logic spins).
                result = None
            rail_mv = self._poll_rail_current_mv(curve_id, gpu)
            try:
                self.app.call_from_thread(
                    self._on_direct_read_done, result, curve_id, volts, freqs, rail_mv
                )
            except Exception:
                self._direct_read_inflight = False
                raise

        try:
            self.app.native_service.submit_query(worker)
        except Exception:
            self._direct_read_inflight = False
            raise

    def _poll_rail_current_mv(self, curve_id: str, gpu: str) -> float | None:
        """Live voltage of the rail this curve rides, for the crosshair.

        gpc/msd ride the PRIMARY (core) rail; xbar/mem the SECONDARY rail
        (50-series MSVDD, Pascal-HBM) when the part exposes one — the rail's
        real ``current_uV`` IS the operating voltage for those domains.
        Single-rail parts read the primary rail's live ``current_uV`` too.
        The status voltage (public, quantized setpoint — pinned 900 mV under
        load live-observed, while the private VoltRails current reads
        910-920 mV the same moment) is a DIFFERENT quantity and is only the
        fallback when the rail read fails — every curve's crosshair draws
        the rail current (GPC via the dashboard sweep's rail_volts, the
        fabric curves via this fresh poll).
        Falls back to None → reverse curve lookup in the caller.
        """
        try:
            vr = self.app.native_service.query_volt_rails(gpu)
        except Exception:
            return None
        if not isinstance(vr, dict):
            return None
        rails = vr.get("p0_rails")
        entries = (
            [e for e in rails if isinstance(e, dict)] if isinstance(rails, list) else []
        )
        try:
            bits = sorted({int(e["rail_bit"]) for e in entries if "rail_bit" in e})
        except (TypeError, ValueError):
            return None
        if not bits:
            return None
        bit = (
            bits[1]
            if (curve_id in _SECONDARY_RAIL_CURVES and len(bits) > 1)
            else bits[0]
        )
        for e in entries:
            if e.get("rail_bit") == bit:
                cur = e.get("current_uV")
                if isinstance(cur, (int, float)) and cur > 0:
                    return float(cur) / 1000.0
        return None

    def _on_direct_read_done(
        self,
        result: dict | None,
        curve_id: str,
        volts: list[float],
        freqs: list[float],
        rail_mv: float | None = None,
    ) -> None:
        self._direct_read_inflight = False
        # Stale (different active curve now) or hidden while in flight — a
        # hidden curve gets no crosshair, so drop the result.
        if curve_id != self._active_curve or not self._curve_visible.get(curve_id):
            return
        if not isinstance(result, dict):
            return
        if result.get("supported") is False:
            self.app.cache.vf_live_point = None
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
            else reverse_lookup_voltage(volts, freqs, freq_mhz)
        )
        if volt is None:
            return
        self.app.cache.vf_live_point = (volt, freq_mhz)
        self.render_plot()

    # ── P0 voltage-boundary display (deep red walls + light red effective) ──
    def _ensure_p0_bounds(self, gpu: str) -> None:
        """Query P0 voltage bounds once per GPU (hardware walls don't move).

        Pure display in the TUI — no drag/apply. Short-circuits on a cache
        hit so the per-tick auto-refresh never re-queries volt_rails.
        """
        if self._p0_bounds_gpu == gpu and self._p0_bounds is not None:
            return
        if self._p0_bounds_gpu != gpu:
            self._p0_bounds = None
            self._p0_rails = []
            self._p0_bounds_by_rail = {}
        self._p0_bounds_gpu = gpu
        if gpu is None:
            return

        def worker() -> None:
            vr = self.app.native_service.query_volt_rails(gpu)
            try:
                self.app.call_from_thread(self._on_p0_bounds_loaded, gpu, vr)
            except Exception:
                pass

        try:
            self.app.native_service.submit_query(worker)
        except Exception:
            pass

    def _on_p0_bounds_loaded(self, gpu: str, vr: dict | None) -> None:
        if self._p0_bounds_gpu != gpu:
            return  # a newer GPU switch superseded this query
        p0 = None
        rails: list = []
        if isinstance(vr, dict):
            p0 = vr.get("p0") if isinstance(vr.get("p0"), dict) else None
            raw_rails = vr.get("p0_rails")
            if isinstance(raw_rails, list):
                rails = raw_rails
        self._p0_bounds = p0
        # rail_bit → bounds map (fallback: the primary p0 payload alone when
        # the payload has no p0_rails list).
        by_rail: dict[int, dict] = {}
        for entry in rails:
            if not isinstance(entry, dict):
                continue
            try:
                bit = int(entry.get("rail_bit"))
            except (TypeError, ValueError):
                continue
            by_rail[bit] = entry
        if p0 is not None:
            by_rail.setdefault(0, p0)
        self._p0_rails = rails
        self._p0_bounds_by_rail = by_rail
        self.render_plot()

    # ── vBIOS GPU Boost 2.0 ladder (Maxwell/Kepler read-only overlay) ──
    def _ensure_bios_curve(self, gpu: str) -> None:
        """Query the vBIOS VF ladder once per GPU (the ROM is immutable).

        Pure display in the TUI — no drag/apply. Short-circuits on a cache
        hit so the per-tick auto-refresh never re-reads the image (the
        image read is a multi-escape loop, hundreds of ms).
        """
        if self._bios_curve_gpu == gpu and self._bios_curve is not None:
            return
        if self._bios_curve_gpu != gpu:
            self._bios_curve = None
        self._bios_curve_gpu = gpu
        if gpu is None:
            return

        def worker() -> None:
            curve = self.app.native_service.query_vbios_vf_curve(gpu)
            try:
                self.app.call_from_thread(self._on_bios_curve_loaded, gpu, curve)
            except Exception:
                pass

        try:
            self.app.native_service.submit_query(worker)
        except Exception:
            pass

    def _on_bios_curve_loaded(self, gpu: str, curve: dict | None) -> None:
        if self._bios_curve_gpu != gpu:
            return  # a newer GPU switch superseded this query
        self._bios_curve = curve if isinstance(curve, dict) else None
        # Render ONLY when a ladder actually landed AND no driver curve
        # exists: on Pascal+ the driver curve owns the chart, and on
        # non-ladder generations the unsupported-verdict message must stay
        # on the plot instead of a bare placeholder.
        if self._bios_ladder_points() and not self._curves:
            self.render_plot()

    def _bios_ladder_points(self) -> list[dict]:
        """The curve-window ladder points (payload-driven window; 0..P0 on
        GM200/GK104), or [] when no ladder / not a ladder generation. Nodes
        with an INVERTED vBIOS range (min > max, e.g. GM200 idx74) are
        normalized to lo/hi so segment rendering never folds."""
        bios = self._bios_curve
        if not bios or not bios.get("available"):
            return []
        try:
            start = int(bios.get("curve_start_index", 0))
            end = int(bios.get("curve_end_index", 0))
        except (TypeError, ValueError):
            return []
        out = []
        for p in bios.get("points", []):
            if not isinstance(p, dict):
                continue
            try:
                idx = int(p.get("index", -1))
            except (TypeError, ValueError):
                continue
            if not start <= idx <= end:
                continue
            lo, hi = sorted((float(p["v_min_mv"]), float(p["v_max_mv"])))
            out.append({**p, "v_min_mv": lo, "v_max_mv": hi})
        return out

    def _show_bios_fallback(self) -> None:
        """Maxwell/Kepler branch of "no driver VF interface": fetch the
        vBIOS ladder (once per GPU) and render it read-only. Cache hit draws
        immediately; otherwise _on_bios_curve_loaded → render_plot lands the
        async result on the same chart."""
        try:
            gpu = self.app.selected_gpu_target()
        except Exception:
            gpu = None
        if gpu is None:
            return
        self._ensure_bios_curve(gpu)
        if self._bios_ladder_points():
            self.render_plot()

    def _render_bios_only_plot(self, ladder_pts: list[dict]) -> None:
        """BIOS-ladder-only chart for legacy GPUs (no driver VF interface).

        Same dual-line scheme as the overlay path: upper bound (V_max)
        cyan+, lower bound (V_min) white, dim-cyan horizontal segments as
        the range band. The live crosshair stays green+ — distinct.
        """
        try:
            widget = self.app.query_one("#vf-plot", PlotextPlot)
        except Exception:
            return  # pane not composed / being torn down
        plt = widget.plt
        plt.clear_figure()
        plt.clear_data()
        plt.clear_color()
        marker = plot_marker()
        plt.title("vBIOS VF ladder (read-only)")
        plt.xlabel("mV")
        plt.ylabel("MHz")
        for i, p in enumerate(ladder_pts):
            plt.plot(
                [p["v_min_mv"], p["v_max_mv"]],
                [p["freq_mhz"], p["freq_mhz"]],
                marker=marker,
                color="cyan",
                label="BIOS Range" if i == 0 else None,
            )
        plt.plot(
            [p["v_max_mv"] for p in ladder_pts],
            [p["freq_mhz"] for p in ladder_pts],
            marker=marker,
            color="cyan+",
            label="BIOS Max",
        )
        plt.plot(
            [p["v_min_mv"] for p in ladder_pts],
            [p["freq_mhz"] for p in ladder_pts],
            marker=marker,
            color="white",
            label="BIOS Min",
        )
        # Live working point (same feed as the modern chart's crosshair:
        # rail current on x, public graphics clock on y) — display-only.
        rail_volts = self.app.cache.rail_volts
        live_voltage = (
            rail_volts[0][1] if rail_volts else self.app.cache.status.get("voltage_mv")
        )
        live_clock = self.app.cache.status.get("gpu_clock_mhz")
        if isinstance(live_voltage, (int, float)) and isinstance(
            live_clock, (int, float)
        ):
            plt.scatter(
                [float(live_voltage)],
                [float(live_clock)],
                marker=marker,
                color="green+",
                label="Live Point",
            )
            plt.vline(float(live_voltage), color="green+")
            plt.hline(float(live_clock), color="green+")
        widget.refresh()

    def _active_p0_bounds(self) -> "dict | None":
        """The P0 bounds dict of the ACTIVE curve's rail (primary fallback).

        gpc/msd → the lowest rail bit (core rail); xbar/mem → the second-lowest
        bit when the part exposes one (Pascal-HBM MEM rail, 50-series MSVDD).
        Falls back to the plain ``p0`` payload when no per-rail map exists.
        """
        bits = sorted(self._p0_bounds_by_rail)
        if not bits:
            return self._p0_bounds
        if self._active_curve in _SECONDARY_RAIL_CURVES and len(bits) > 1:
            return self._p0_bounds_by_rail.get(bits[1]) or self._p0_bounds
        return self._p0_bounds_by_rail.get(bits[0]) or self._p0_bounds

    def _domain_global_reset_note(self, native, gpu: str, curve_id: str) -> str:
        """Note zeroing the curve's ClkDomains WRITE-record global offset
        (freq + volt plane slots).

        Private-table curve-point offsets and domain GLOBAL offsets are
        separate RM storage — a curve reset alone leaves a global offset still
        shifting the domain, so every single-curve reset also fires the
        corresponding domain global reset (the per-domain form of the
        reset-private-freq-domain-global-offset CLI command). Empty string
        when the curve has no WRITE bit (unknownN segments).

        The global offset is a NET when the driver attaches other domains to
        this one (the OC pane's relation): resetting the XBAR curve zeroes the
        XBAR net and re-parks SYS/HOST at theirs — the old write-0-to-bit1-
        and-bit3 also wiped SYS's own offset on the way. Plane slots are
        generation-dependent (Blackwell 50系: 2/3).
        """
        bit = CURVE_WRITE_BIT.get(curve_id)
        if bit is None:
            return ""
        oc = getattr(self.app, "overclock_controller", None)
        freq_slot = oc._clk_freq_slot() if oc is not None else 0
        volt_slot = oc._clk_volt_slot() if oc is not None else 1
        relation = getattr(oc, "_fabric_relation", None)
        parents = relation() if callable(relation) else None
        label = curve_meta(curve_id)["label"]
        if parents is None:
            # Relation unknown for this card: the fabric bits cannot be
            # resolved, so their reset refuses (the message explains why) —
            # GPC/MEM never carry a parent term and zero as they always did.
            in_relation = bit in OverclockController._FABRIC_LABELS
        else:
            in_relation = bit in parents or any(bit in ps for ps in parents.values())
        if in_relation:
            return " " + OverclockController._reset_fabric_row_action(
                native, gpu, label, bit, parents, freq_slot, volt_slot
            )
        return " " + OverclockController._reset_clk_domain_action(
            native, gpu, label, (bit,), (freq_slot, volt_slot)
        )

    def handle_button(self, button_id: str) -> bool:
        if button_id == "vf-refresh":
            self.sync_from_ui()
            self.refresh_curve()
            return True
        if button_id == "vf-auto-refresh":
            self.sync_from_ui()
            self.set_poll_timer(not self.app.config_data.vfcurve.auto_refresh)
            return True
        if button_id == "vf-export":
            self.sync_from_ui()
            path = self.app.query_one("#vf-path", Input).value.strip()
            if not path:
                self.app.write_log("VFP export path is empty.")
                return True
            gpu = self.app.selected_gpu_target()

            def export(native, gpu=gpu, path=path) -> str:
                points = native.query_public_vftable(gpu, "graphics", True)
                write_vf_curve_points(path, points)
                return f"Exported {len(points)} VFP point(s) to {path}."

            self.app.run_native_action("export VFP curve", export)
            return True
        if button_id == "vf-import":
            self.sync_from_ui()
            path = self.app.query_one("#vf-path", Input).value.strip()
            if not path:
                self.app.write_log("VFP import path is empty.")
                return True
            gpu = self.app.selected_gpu_target()

            def import_curve(native, gpu=gpu, path=path) -> str:
                points = native.query_public_vftable(gpu, "graphics", True)
                deltas = load_vf_curve_deltas(path, points)
                native.set_domain_vfp_deltas(gpu, "graphics", deltas)
                return f"Imported {len(deltas)} VFP point delta(s) from {path}."

            self.app.run_native_action("import VFP curve", import_curve)
            return True
        if button_id == "vf-reset":
            # Active-curve semantics, routed PER POINT: publicly writable runs
            # go to the open interface, Fixed runs (and every point of a
            # private-only curve) clear per point with a raw-converted
            # fallback. A hybrid GPC curve therefore clears BOTH tables — its
            # private offsets STACK on the public ones, so clearing one alone
            # leaves the curve displaced. Never touches other curves'
            # segments.
            curve = self._curves.get(self._active_curve)
            if curve is None:
                self.app.write_log("No active curve to reset.")
                return True
            gpu = self.app.selected_gpu_target()
            cid = curve.curve_id.upper()
            class_name = CURVE_META[curve.curve_id]["class"]
            defaults_mhz = list(curve.defaults)

            if curve.write_mode == "public":
                # A per-point read means the points may straddle both tables,
                # and a hybrid curve's seg_start/seg_end are PRIVATE point ids
                # — feeding those to the public writer would hit the wrong
                # points, so walk the VISIBLE range. Without the read (legacy
                # public curve) the segment bounds ARE the public range.
                if curve.public_writable:
                    seg_start, seg_end = 0, len(curve.public_writable) - 1
                    runs = _runs_for(curve, seg_start, seg_end)
                else:
                    seg_start, seg_end = curve.seg_start, curve.seg_end
                    runs = [("public", seg_start, seg_end, 0)]
                pub_runs = [
                    (frm, to) for route, frm, to, _d in runs if route == "public"
                ]
                priv_runs = [
                    (frm, to) for route, frm, to, _d in runs if route == "private"
                ]
                bank = curve.bank

                def reset_public(
                    native,
                    gpu=gpu,
                    seg_start=seg_start,
                    seg_end=seg_end,
                    cid=cid,
                    curve_id=curve.curve_id,
                    pub_runs=pub_runs,
                    priv_runs=priv_runs,
                    class_name=class_name,
                    defaults_mhz=defaults_mhz,
                    bank=bank,
                ) -> str:
                    for frm, to in pub_runs:
                        native.set_vfp_range_delta(gpu, frm, to, 0)
                    msg = (
                        f"Successfully reset {cid} curve to default "
                        f"({seg_start}-{seg_end}, public)."
                    )
                    if priv_runs:
                        mode, cleared, supported = _clear_private_runs(
                            native,
                            gpu,
                            bank,
                            curve.seg_start,
                            priv_runs,
                            class_name,
                            defaults_mhz,
                        )
                        if not supported:
                            msg += " Private Fixed point clear unsupported."
                        else:
                            msg += (
                                f" {cleared} Fixed point(s) cleared on the "
                                f"private table ({mode}, bank {bank}) — they do "
                                f"not show in the public read."
                            )
                    return (
                        f"{msg}{self._domain_global_reset_note(native, gpu, curve_id)}"
                    )

                self.app.run_native_action("reset VFP deltas", reset_public)
                return True

            bank = curve.bank
            base = curve.seg_start
            end_idx = curve.seg_end

            # ── Server Pascal dual-plane: every reset routes through the
            # paired write with target 0. Reset is a sequential fill of 0
            # and index order is LETHAL there — zeroing plane A point n
            # while its plane B counterpart (n+80) still holds a positive
            # offset violates A >= B (non-monotonic table → soft hang).
            # The paired controller lowers plane B first, then plane A. ──
            if curve.curve_id == "gpc_oc":

                def reset_paired(native, gpu=gpu) -> str:
                    # reset_vfp_pair_offset is the CONVERGE controller (both
                    # planes to 0, B first) — the OC-apply ratchet never
                    # lowers plane A, so it must not be used for resets.
                    r = native.reset_vfp_pair_offset(gpu)
                    if isinstance(r, dict) and r.get("supported") is False:
                        return "Paired dual-plane reset unsupported on this GPU."
                    return (
                        "Successfully reset GPC OC + GPC LIM (ordered paired: "
                        "plane B 80-159 → 0, then plane A 0-79 → 0)."
                    )

                self.app.run_native_action("reset VFP paired dual-plane", reset_paired)
                return True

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
                return f"Successfully reset {cid} (private {mode}, {base}-{end_idx})."

            def reset_private_and_global(
                native, gpu=gpu, curve_id=curve.curve_id
            ) -> str:
                # The curve's domain GLOBAL offset is separate RM storage:
                # clearing the points alone leaves it shifting the domain.
                base_msg = reset_private(native)
                return (
                    f"{base_msg}{self._domain_global_reset_note(native, gpu, curve_id)}"
                )

            self.app.run_native_action("reset VFP deltas", reset_private_and_global)
            return True
        if button_id == "vf-unlock":
            gpu = self.app.selected_gpu_target()

            def reset_vfp_lock(native, gpu=gpu) -> str:
                native.reset_vfp_lock(gpu)
                return "Successfully reset VFP lock."

            self.app.run_native_action(
                "reset VFP lock",
                reset_vfp_lock,
            )
            return True
        if button_id == "vf-apply-adj":
            start = self.get_int("#vf-range-start")
            end = self.get_int("#vf-range-end")
            delta = self.get_int("#vf-delta")
            if start > end:
                start, end = end, start
            curve = self._curves.get(self._active_curve)
            if curve is None or not curve.frequencies or not curve.defaults:
                self.app.write_log("No VF data loaded for the active curve.")
                return True
            n = len(curve.frequencies)
            start = max(0, min(start, n - 1))
            end = max(0, min(end, n - 1))
            gpu = self.app.selected_gpu_target()
            bank = curve.bank
            seg_start = curve.seg_start
            class_name = CURVE_META[curve.curve_id]["class"]
            defaults_mhz = list(curve.defaults)
            cid = curve.curve_id.upper()
            # TUI range inputs apply a uniform delta over the range.
            deltas_khz = [delta * 1000] * (end - start + 1)
            # Per-point route: a Fixed point inside the range splits the write
            # instead of dragging the whole range to the private table (which
            # stacks on Ada and doubles the offset).
            routes = [route_for_index(curve, i) for i in range(start, end + 1)]
            runs = group_route_runs(routes, deltas_khz, start)
            pub_runs = [run for run in runs if run[0] == "public"]
            priv_runs = [run for run in runs if run[0] == "private"]
            pub_pts = sum(to - frm + 1 for _r, frm, to, _d in pub_runs)
            priv_pts = sum(to - frm + 1 for _r, frm, to, _d in priv_runs)

            # ── Server Pascal dual-plane: the logical GPC OC curve applies
            # through the paired write — both planes converge to the same
            # value in the invariant-safe order (raises: plane A first;
            # lowers: plane B first), so plane A >= plane B holds at every
            # instant. Negative deltas (lowering) are handled by the same
            # call: the controller brings plane B down FIRST. ──
            if curve.curve_id == "gpc_oc":
                a_base = seg_start + start - 80  # plane-A coordinate

                def apply_paired(
                    native,
                    gpu=gpu,
                    a_base=a_base,
                    deltas_khz=deltas_khz,
                    cid=cid,
                ) -> str:
                    for offset, dkz in enumerate(deltas_khz):
                        r = native.set_vfp_pair_offset(gpu, a_base + offset, 1, dkz)
                        if isinstance(r, dict) and r.get("supported") is False:
                            return (
                                f"Paired dual-plane write unsupported on this GPU "
                                f"({cid})."
                            )
                    return (
                        f"Successfully applied PAIRED dual-plane offsets to {cid} "
                        f"({len(deltas_khz)} pts; planes converged, safe order)."
                    )

                self.app.run_native_action(
                    "apply paired dual-plane VFP offsets",
                    apply_paired,
                )
                return True

            def apply_routed(
                native,
                gpu=gpu,
                bank=bank,
                seg_start=seg_start,
                class_name=class_name,
                defaults_mhz=defaults_mhz,
                deltas_khz=deltas_khz,
                start=start,
                runs=runs,
                pub_runs=pub_runs,
                priv_runs=priv_runs,
                pub_pts=pub_pts,
                priv_pts=priv_pts,
                cid=cid,
                delta=delta,
            ) -> str:
                messages: list[str] = []
                applied = 0
                failed = 0
                priv_ok = 0
                priv_modes: list[str] = []
                for route, frm, to, dkz in runs:
                    if route == "public":
                        try:
                            native.set_vfp_range_delta(gpu, frm, to, dkz)
                        except Exception as exc:
                            failed += 1
                            messages.append(
                                f"Warning: failed VFP delta group "
                                f"{frm}-{to} ({dkz} kHz): {exc}"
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
                        # mode-0 rejected at readback → raw-converted, this run.
                    if run_ok:
                        priv_ok += span
                        if "mode-0" not in priv_modes:
                            priv_modes.append("mode-0")
                        continue
                    # Raw-converted: translate each MHz offset to a raw mode-1
                    # f-offset via the g(def) prior.
                    raw_deltas = []
                    for local in range(frm, to + 1):
                        def_mhz = int(round(defaults_mhz[local]))
                        tgt_mhz = deltas_khz[local - start] / 1000.0
                        r = native.clk_vf_delta_for_target_mhz(
                            def_mhz, tgt_mhz, class_name
                        )
                        d = r.get("delta") if isinstance(r, dict) else None
                        if d is None:
                            messages.append(
                                f"raw-converted translation failed at "
                                f"def={def_mhz} MHz ({cid}); apply aborted."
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
                        f"Applied {applied} public VFP delta group(s) "
                        f"({pub_pts} pts); {failed} failed. {priv_ok}/{priv_pts} "
                        f"Fixed point(s) written on the private table "
                        f"({priv_mode}) — not visible in the public read; "
                        f"reset clears them."
                    )
                elif pub_runs:
                    if failed:
                        messages.append(
                            f"Applied {applied} VFP delta group(s); {failed} failed."
                        )
                    else:
                        messages.append(
                            f"Successfully applied {delta} MHz VFP delta "
                            f"to points {start}-{end}."
                        )
                else:
                    messages.append(
                        f"Successfully applied private {priv_mode} offsets "
                        f"to {cid} ({priv_ok} pts)."
                    )
                return "\n".join(messages)

            self.app.run_native_action(
                "apply VFP range delta"
                if pub_runs and not priv_runs
                else "apply VFP point deltas",
                apply_routed,
            )
            return True
        if button_id == "vf-lock-voltage":
            value = self.app.query_one("#vf-lock-value", Input).value.strip()
            if self.app.query_one("#vf-lock-as-mv", Checkbox).value:
                try:
                    voltage_uv = int(float(value) * 1000)
                except (OverflowError, ValueError):
                    self.app.write_log(
                        "Invalid VFP lock voltage: enter a numeric mV value."
                    )
                    return True
                point = None
            else:
                voltage_uv = None
                try:
                    point = int(value)
                except ValueError:
                    self.app.write_log(
                        "Invalid VFP lock point: enter a numeric point index."
                    )
                    return True
            gpu = self.app.selected_gpu_target()

            def lock_vfp_voltage(
                native, gpu=gpu, point=point, voltage_uv=voltage_uv
            ) -> str:
                native.set_vfp_voltage_lock(gpu, point, voltage_uv, False)
                if voltage_uv is not None:
                    return (
                        f"Successfully locked VFP voltage to {voltage_uv / 1000:g} mV."
                    )
                return f"Successfully locked VFP voltage to point {point}."

            self.app.run_native_action(
                "lock VFP voltage",
                lock_vfp_voltage,
            )
            return True
        if button_id == "vf-lock-core":
            backend = str(self.app.query_one("#vf-freq-api", Select).value or "nvml")
            gpu = self.app.selected_gpu_target()
            min_mhz = self.get_int("#vf-core-min")
            max_mhz = self.get_int("#vf-core-max")

            def lock_core(
                native, gpu=gpu, backend=backend, min_mhz=min_mhz, max_mhz=max_mhz
            ) -> str:
                if backend == "nvapi":
                    native.set_vfp_frequency_lock(
                        gpu, "core", max_mhz * 1000, min_mhz * 1000
                    )
                else:
                    native.set_locked_clocks(gpu, backend, "core", min_mhz, max_mhz)
                return f"Successfully locked core clocks to {min_mhz}-{max_mhz} MHz."

            self.app.run_native_action(
                "lock core clocks",
                lock_core,
            )
            return True
        if button_id == "vf-reset-core":
            backend = str(self.app.query_one("#vf-freq-api", Select).value or "nvml")
            gpu = self.app.selected_gpu_target()

            def reset_core(native, gpu=gpu, backend=backend) -> str:
                if backend == "nvapi":
                    native.reset_vfp_frequency_lock(gpu, "core")
                else:
                    native.reset_core_clocks(gpu, backend)
                return "Successfully reset core clocks."

            self.app.run_native_action(
                "reset core clocks",
                reset_core,
            )
            return True
        if button_id == "vf-lock-mem":
            backend = str(self.app.query_one("#vf-freq-api", Select).value or "nvml")
            gpu = self.app.selected_gpu_target()
            min_mhz = self.get_int("#vf-mem-min")
            max_mhz = self.get_int("#vf-mem-max")

            def lock_mem(
                native, gpu=gpu, backend=backend, min_mhz=min_mhz, max_mhz=max_mhz
            ) -> str:
                if backend == "nvapi":
                    native.set_vfp_frequency_lock(
                        gpu, "memory", max_mhz * 1000, min_mhz * 1000
                    )
                else:
                    native.set_locked_clocks(gpu, backend, "memory", min_mhz, max_mhz)
                return f"Successfully locked memory clocks to {min_mhz}-{max_mhz} MHz."

            self.app.run_native_action(
                "lock memory clocks",
                lock_mem,
            )
            return True
        if button_id == "vf-reset-mem":
            backend = str(self.app.query_one("#vf-freq-api", Select).value or "nvml")
            gpu = self.app.selected_gpu_target()

            def reset_mem(native, gpu=gpu, backend=backend) -> str:
                if backend == "nvapi":
                    native.reset_vfp_frequency_lock(gpu, "memory")
                else:
                    native.reset_mem_clocks(gpu, backend)
                return "Successfully reset memory clocks."

            self.app.run_native_action(
                "reset memory clocks",
                reset_mem,
            )
            return True
        return False
