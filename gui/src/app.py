"""
NVOC-GUI Application - Main application window.
"""

import customtkinter as ctk
import ctypes
import os
import re
import sys
import threading
import time
import tkinter as tk
import traceback
from typing import TYPE_CHECKING, Any, Callable, Dict, List, Optional, Tuple

from PIL import Image

from src.backend import NativeBackend, apply_native_paths
from src.cli_runner import CLIRunner
from src.config import Config
from src.parsing import (
    get_vfp_offset_state_from_points,
    native_query_payload,
    parse_info_limits,
    parse_legacy_overvolt_bounds,
    parse_nvapi_power_current_from_get,
    parse_nvml_power_limits_from_get,
    normalize_native_vfp_lock_bounds,
    parse_status_current_values,
    parse_supported_pstates,
    parse_vfp_lock_bounds,
)
from src.task_runner import GuiTaskRunner
from src.widgets.output_console import OutputConsole
from src.widgets.lightweight_controls import LiteButton
from src.tabs.dashboard import DashboardTab
from src.tabs.dashboard.sections import OverclockTab

if TYPE_CHECKING:
    from src.widgets.fan_curve_editor import FanCurveEditor
from src.tabs.vfcurve import VFCurveTab
from src.tabs.vfcurve.sections import AutoscanTab


import shutil


def _is_discovery_offline_error(output: str) -> bool:
    """True when a failed GPU discovery's error indicates the dGPU is gone.

    Discovery re-runs on the offline-backoff cadence (after the user disabled
    the dGPU), and `NvAPI_EnumPhysicalGPUs` returns ApiNotInitialized /
    NoImplementation / NvidiaDeviceNotFound while the dGPU is off. Suppressing
    these per-tick errors keeps the console quiet during backoff; the dashboard
    already logged a single "dGPU probably offline" hint.
    """
    if not output:
        return False
    lowered = output.lower()
    return (
        "not_initialized" in lowered
        or "api_not_initialized" in lowered
        or "noimplementation" in lowered
        or "nvidia_device_not_found" in lowered
        or "novidevicefound" in lowered
        or "gpu is lost" in lowered
    )


if TYPE_CHECKING:
    import pystray

    from src.single_instance import SingleInstanceGuard


def find_cli_exe() -> str:
    """Find the CLI executable from PATH. Returns empty string if not found."""
    return (
        shutil.which("nvoc-autooptimizer") or shutil.which("nvoc-auto-optimizer") or ""
    )


class _ConsoleWindowProxy:
    """Standalone console window.

    Log lines buffer here until the window is first opened; afterwards they
    stream to the live widget. Closing the window just withdraws it (the
    widget and its history stay alive).
    """

    _MAX_LINES = 500

    def __init__(self, app: "App") -> None:
        self._app = app
        self._widget = None  # type: Optional[OutputConsole]
        self._window = None  # type: Optional[ctk.CTkToplevel]
        self._buffer: List[str] = []
        self._lock = threading.Lock()
        # Identical-consecutive-line collapse: a per-second poll logging the
        # same expected condition forever (e.g. "GPU N has no NvAPI backend"
        # on a chip without one) must show once, not flood the console. The
        # first occurrence shows; repeats are counted and flushed as a
        # one-line "repeated N×" summary when a different message arrives.
        self._last_text: Optional[str] = None
        self._repeat_count = 0

    # ── widget lifecycle ────────────────────────────────────────────────
    @staticmethod
    def _mirror_to_file(text: str) -> None:
        """Append one console line to the packaged-build support log.

        The windowed exe has no stderr, so the console buffer is the ONLY
        record of what the startup chain did — mirror it to
        %LOCALAPPDATA%/nvoc-gui/console.log so post-mortems don't require
        driving the UI. Best-effort; failures are ignored.
        """
        try:
            base = os.environ.get("LOCALAPPDATA") or os.path.expanduser("~")
            log_dir = os.path.join(base, "nvoc-gui")
            os.makedirs(log_dir, exist_ok=True)
            now = time.time()
            stamp = f"{time.strftime('%H:%M:%S')}.{int(now * 1000) % 1000:03d}"
            with open(
                os.path.join(log_dir, "console.log"), "a", encoding="utf-8"
            ) as file:
                file.write(f"{stamp} {text}")
                if not text.endswith("\n"):
                    file.write("\n")
        except OSError:
            pass

    def _ensure_window(self) -> "OutputConsole":
        if self._widget is not None and self._widget.winfo_exists():
            return self._widget
        win = ctk.CTkToplevel(self._app)
        win.title("NVOC Console")
        win.geometry("640x360")
        win.protocol("WM_DELETE_WINDOW", self.close)
        widget = OutputConsole(win, height=380)
        widget.pack(fill="both", expand=True, padx=6, pady=6)
        with self._lock:
            backlog, self._buffer = self._buffer[-self._MAX_LINES :], []
        if backlog:
            widget.append_batch(backlog)
        self._window = win
        self._widget = widget
        return widget

    def open(self) -> None:
        self._ensure_window()
        if self._window is not None:
            self._window.deiconify()

    def close(self) -> None:
        if self._window is not None:
            self._window.withdraw()

    def toggle(self) -> None:
        if self._window is not None and self._window.state() != "withdrawn":
            self.close()
        else:
            self.open()

    # ── OutputConsole API ───────────────────────────────────────────────
    def append(self, text: str) -> None:
        pending: List[str] = []
        with self._lock:
            if text == self._last_text:
                # Identical consecutive line — count it, show nothing.
                self._repeat_count += 1
                return
            if self._repeat_count:
                pending.append(
                    f"[GUI] (previous line repeated {self._repeat_count}×)\n"
                )
                self._repeat_count = 0
            self._last_text = text
            self._buffer.append(text)
            if len(self._buffer) > self._MAX_LINES:
                del self._buffer[: len(self._buffer) - self._MAX_LINES]
            pending.append(text)
            live = self._widget
        self._mirror_to_file(text)
        if live is not None and live.winfo_exists():
            live.append_batch(pending)

    def mirror(self, text: str) -> None:
        """Write one diagnostic line to the support log only (no console UI)."""
        self._mirror_to_file(f"[diag] {text}\n")

    def append_batch(self, texts: List[str]) -> None:
        for text in texts:
            self.append(text)

    def clear(self) -> None:
        with self._lock:
            self._buffer = []
            self._last_text = None
            self._repeat_count = 0
        if self._widget is not None and self._widget.winfo_exists():
            self._widget.clear()


class _FanCurveEditorProxy:
    """Standalone fan-curve editor window (the console-window pattern).

    Closing withdraws; the widget and its loaded slot/points stay alive so
    Apply Section with policy=curve keeps activating what the editor holds
    (see NativeBackend.activate_fan_curve).
    """

    def __init__(self, app: "App") -> None:
        self._app = app
        self._window = None  # type: Optional[ctk.CTkToplevel]
        self._widget = None  # type: Optional[FanCurveEditor]

    def _ensure_window(self) -> "FanCurveEditor":
        if self._widget is not None and self._widget.winfo_exists():
            return self._widget
        # Lazy import: matplotlib warms up off-thread at startup; the editor
        # module pulls it in with its chart build.
        from src.widgets.fan_curve_editor import FanCurveEditor

        win = ctk.CTkToplevel(self._app)
        win.title("NVOC Fan Curve Editor")
        win.geometry("560x520")
        win.protocol("WM_DELETE_WINDOW", self.close)
        widget = FanCurveEditor(win, self._app)
        widget.pack(fill="both", expand=True, padx=6, pady=6)
        self._window, self._widget = win, widget
        return widget

    def open(self) -> None:
        self._ensure_window()
        if self._window is not None:
            self._window.deiconify()
            if self._widget is not None:
                self._widget.load()

    def close(self) -> None:
        if self._window is not None:
            self._window.withdraw()

    def toggle(self) -> None:
        if self._window is not None and self._window.state() != "withdrawn":
            self.close()
        else:
            self.open()

    def current_state(self) -> Tuple[int, Optional[List[Tuple[int, int]]]]:
        """(slot, points) the editor holds — (0, None) when never opened."""
        if self._widget is None or not self._widget.winfo_exists():
            return 0, None
        return self._widget.current_state()


def _warm_matplotlib(ready_event: "threading.Event") -> None:
    """Import matplotlib and build the font cache off the UI thread.

    The first matplotlib use triggers a full system-font scan ("Matplotlib is
    building the font cache") that can take minutes on slow machines — running
    it inside the Tk event loop freezes the whole GUI. Doing it here warms the
    cache before the VF-curve chart is built.
    """
    try:
        import matplotlib

        matplotlib.use("Agg")
        import matplotlib.font_manager as fm

        fm.findfont("DejaVu Sans")
    except Exception:
        pass  # chart build falls back to importing on its own
    finally:
        ready_event.set()


def _start_matplotlib_warmup() -> "threading.Event":
    """Point MPLCONFIGDIR at a persistent dir and start the font-cache warm-up."""
    if not os.environ.get("MPLCONFIGDIR"):
        base = os.environ.get("LOCALAPPDATA") or os.path.expanduser("~")
        mpl_dir = os.path.join(base, "nvoc-gui", "mpl")
        try:
            os.makedirs(mpl_dir, exist_ok=True)
            os.environ["MPLCONFIGDIR"] = mpl_dir
        except OSError:
            pass  # keep matplotlib's default config dir
    ready = threading.Event()
    threading.Thread(
        target=_warm_matplotlib, args=(ready,), name="mpl-warmup", daemon=True
    ).start()
    return ready


def _configure_linux_shape_font(root: tk.Tk) -> None:
    """Keep CTk from drawing substituted text glyphs in place of rounded corners."""
    if ctk.DrawEngine.preferred_drawing_method not in ("font_shapes", "circle_shapes"):
        return
    family = "CustomTkinter_shapes_font"
    lookup = ("font", "actual", family, "-family")
    resolved = root.tk.call(*lookup)
    if resolved != family:
        # CTk copies this font to ~/.fonts, which fontconfig need not scan.
        # Register the bundled OTF with Tk/Xft's current process instead.
        path = os.path.join(
            os.path.dirname(ctk.__file__), "assets", "fonts", family + ".otf"
        )
        try:
            add_font = ctypes.CDLL("libfontconfig.so.1").FcConfigAppFontAddFile
            add_font.argtypes = (ctypes.c_void_p, ctypes.c_char_p)
            add_font.restype = ctypes.c_int
            if add_font(None, os.fsencode(path)):
                resolved = root.tk.call(*lookup)
        except (OSError, AttributeError):
            pass
    # Without the exact face, use geometry rather than the fallback font's letters.
    ctk.DrawEngine.preferred_drawing_method = (
        "font_shapes" if resolved == family else "polygon_shapes"
    )


class App(ctk.CTk):
    """Main application window."""

    def __init__(self, single_instance_guard: Optional["SingleInstanceGuard"] = None):
        # MUST precede CTk.__init__: the geometry() override below reads this
        # pin slot, and CTk's own constructor issues geometry() calls — an
        # uninitialized slot would route through CTk's __getattr__ into
        # tkinter and kill construction with a silent AttributeError (the
        # windowed exe has no stderr to show it).
        self._startup_geometry_reapply: Optional[str] = None
        super().__init__()
        if sys.platform.startswith("linux"):
            _configure_linux_shape_font(self)

        # Warm matplotlib (font cache) on a background thread before any tab
        # builds its chart — keeps the Tk event loop responsive.
        self._mpl_ready = _start_matplotlib_warmup()
        # Surface Tk callback exceptions: in the windowed (packaged) build
        # sys.stderr is None, so any exception raised inside an after()- or
        # bind()-delivered callback vanishes silently — exactly how startup
        # failures (dropped limit updates, half-applied tabs) used to hide.
        # Route every callback error into the GUI console AND a file.
        self.report_callback_exception = self._report_callback_exception
        # CLI output batching (see _on_cli_output)
        self._cli_output_buffer: List[str] = []
        self._cli_output_flush_id: Optional[str] = None
        self._cli_output_lock = threading.Lock()
        # Post-native-action refresh chain coalescing
        self._refresh_chain_after_id: Optional[str] = None
        # Idle-time tab prebuild (see _prebuild_next_tab)
        self._tab_prebuild_started = False
        # 'get'-failure re-probe state (see _apply_gpu_get)
        self._get_reprobe_pending = False
        self._get_reprobe_count = 0
        # Per-GPU capability cache: GPU whose P-States are already known
        self._pstates_cached_for = None
        self._last_pstates_logged = None
        # Short-TTL query result cache (see run_gpu_query_async)
        self._query_result_cache: Dict[str, Tuple[float, int, str]] = {}
        self._query_cache_lock = threading.Lock()

        # Global resize session state (used to coalesce expensive per-tab redraw work)
        self._is_resizing = False
        self._resize_settle_after_id = None  # type: Optional[str]
        self._last_root_width = None  # type: Optional[int]
        # Last root geometry (x, y, w, h) — any change (incl. a pure title-bar
        # drag that moves the window without resizing) starts an interaction
        # session that pauses polling, so DWM compositing doesn't contend
        # with the NVAPI sweep and the drag doesn't stutter once per second.
        self._last_root_geom: Optional[Tuple[int, int, int, int]] = None
        self._resize_targets = []  # type: List[Any]

        self.title("NVOC-GUI — NVIDIA GPU VF Curve Optimizer")
        # The 768x712 default is tuned for Windows; on HiDPI Linux the
        # dashboard's own content (fan pane + quick actions) needs the
        # layout size below, otherwise the bottom rows fall off the
        # window. Bounded to 90% of the logical screen. Factor 1.0 Linux
        # sessions keep the original size untouched.
        try:
            size_factor = self._os_dpi_factor()
        except Exception:
            size_factor = 1.0
        if sys.platform.startswith("linux") and size_factor > 1.0:
            logical_w = int(self.winfo_screenwidth() / size_factor * 0.9)
            logical_h = int(self.winfo_screenheight() / size_factor * 0.9)
            width = max(768, min(1200, logical_w))
            height = max(712, min(1000, logical_h))
            self.geometry(f"{width}x{height}")
        else:
            self.geometry("768x712")
        self.minsize(768, 360)
        self._single_instance_guard = single_instance_guard

        # Appearance
        ctk.set_appearance_mode("dark")
        ctk.set_default_color_theme("blue")

        # Chart-scale floor package (see _apply_min_ui_scale). Runs early so
        # the first chart build reads the floored factor; it deliberately
        # does NOT touch CTk's global widget/window scaling any more — the
        # de-CTk'd panels draw point-sized fonts that scaling can't move,
        # so the old widget inflation just built oversized chrome around
        # unchanged text.
        self._ui_scale_multiplier_applied: Optional[float] = None
        self._apply_min_ui_scale()

        # Tray icon (initialized lazily)
        self._tray_icon = None  # type: Optional[pystray.Icon]
        self._tray_thread = None  # type: Optional[Any]
        self._tray_image = None  # type: Optional[Image.Image]
        self._exiting = False
        # Quit request from a foreign thread (tray menu): drained by the
        # single-instance poller on the main thread. Never deliver a quit
        # through after() — see _quit_app.
        self._quit_requested = False

        # ✕ Close button → exit completely
        # Minimize button → hide to tray (via <Unmap>)
        self.protocol("WM_DELETE_WINDOW", self._quit_app)
        self.bind("<Unmap>", self._on_unmap)

        # Config
        app_dir = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
        self.config = Config(app_dir)

        # CLI runner
        saved = self.config.get("cli_exe_path") or ""
        if saved and not os.path.isfile(saved):
            # Stale path in config – discard it and search PATH fresh
            self.config.set("cli_exe_path", "")
            saved = ""
        exe_path = saved or find_cli_exe()
        self.config.set("cli_exe_path", exe_path)

        # Determine working directory for CLI (the auto-optimizer project root)
        self.cli_cwd = (
            os.path.dirname(os.path.dirname(exe_path))
            if os.path.isfile(exe_path)
            else None
        )
        # cli_cwd should be the project root (parent of target/release/)
        if self.cli_cwd and os.path.basename(self.cli_cwd) == "target":
            self.cli_cwd = os.path.dirname(self.cli_cwd)

        self.tasks = GuiTaskRunner()
        self._build_ui()

        # Prebuild the tray icon image off-thread so the first minimize-to-tray
        # doesn't stall the UI thread on Image.open/LANCZOS/font loading.
        self.after(
            2000,
            lambda: self.run_background("tray-icon-prebuild", self._get_tray_image),
        )

        # Setup CLI runner (after console is created)
        self.runner = CLIRunner(
            exe_path,
            on_output=self._on_cli_output,
            submit=self.run_background,
        )

        if not exe_path:
            self.console.append(
                "[GUI] CLI executable not found in PATH.\n"
                "[GUI] Please click '⚙ CLI Path' to locate nvoc-autooptimizer.exe manually.\n"
            )

        # GPU index → display name mapping
        self.gpu_map: Dict[str, int] = {}  # display_text -> gpu_index
        self.gpu_names: Dict[
            int, str
        ] = {}  # gpu_index -> gpu_name string (for capabilities check)
        self.gpu_arches: Dict[
            int, str
        ] = {}  # gpu_index -> architecture string from 'info'
        self._gpu_flags_by_idx: Dict[int, Dict[str, Any]] = {}  # probe-time caps
        self.gpu_uuid_map: Dict[int, str] = {}  # gpu_index -> UUID string
        self._gpu_short_label_by_idx: Dict[int, str] = {}
        self._gpu_long_label_by_idx: Dict[int, str] = {}
        self._gpu_limits_cache: Dict[
            str, Any
        ] = {}  # cached limits from last 'info' parse
        self._gpu_pstates_cache: list[str] = []
        self._dashboard_gpu_lock_active: bool = False
        self._dashboard_mem_lock_active: bool = False
        self._vfp_offset_state_cache = None  # type: Optional[Tuple[bool, Optional[int]]]
        self._vfp_offset_refresh_inflight = False  # is a worker running now
        self._pending_vfp_offset_refresh = False  # do we need one more run
        # 配置键的库路径覆盖：只补 env 还没设置的槽位（main() 里的命令行参数
        # 与用户预设 env 优先），且必须先于 NativeBackend 的首次 GPU 调用。
        apply_native_paths(
            str(self.config.get("nvapi_lib_path") or ""),
            str(self.config.get("nvml_lib_path") or ""),
            override=False,
            warn=lambda message: self.console.append(f"[GUI] {message}\n"),
        )
        self.backend = NativeBackend(self)

        # Guard to suppress _on_gpu_changed during programmatic gpu_var.set() calls
        self._programmatic_gpu_set: bool = False
        # Background GPU re-probe timer: when startup discovery finds no GPU
        # (dGPU disabled at launch) or detection fails, this re-runs discovery
        # periodically so the dGPU is auto-detected when the user re-enables it.
        # Cancelled as soon as a non-empty GPU list lands (or on shutdown).
        self._gpu_reprobe_after_id: Optional[str] = None

        # Initial GPU list — start immediately (no after() hop): discovery
        # runs on a worker thread (pynvoc import + nvapi64 load + NVAPI init
        # never touch Tk), so it overlaps UI construction from tick zero.
        self._refresh_gpu_list()

        # Unconditional: the poller is also the marshal point that drains
        # foreign-thread quit requests (_quit_app from the tray thread);
        # the guard access inside is None-safe.
        self.after(200, self._poll_single_instance_signal)

    def _build_ui(self):
        """Build the main UI layout."""

        # === Top Bar: GPU selector + settings ===
        top_bar = ctk.CTkFrame(self, height=25)
        top_bar.pack(fill="x", padx=10, pady=(5, 1))
        top_bar.pack_propagate(False)

        ctk.CTkLabel(top_bar, text="🎮 GPU:", font=("", 14, "bold")).pack(
            side="left", padx=(10, 5)
        )

        self.gpu_var = ctk.StringVar(value="(detecting...)")
        self.gpu_dropdown = ctk.CTkOptionMenu(
            top_bar,
            variable=self.gpu_var,
            values=["(detecting...)"],
            width=300,
            command=self._on_gpu_changed,
        )
        self.gpu_dropdown.pack(side="left", padx=5)

        def _on_gpu_wheel(event):
            indices = sorted(self._gpu_short_label_by_idx.keys())
            if len(indices) < 2:
                return
            cur_idx = self.gpu_map.get(self.gpu_var.get())
            if cur_idx is None:
                return
            pos = indices.index(cur_idx)
            delta = -1 if event.delta > 0 else 1
            nxt = indices[(pos + delta) % len(indices)]
            label = self._gpu_short_label_by_idx[nxt]
            # Update the selection display immediately, but debounce the heavy
            # info→status→settings query chain — one wheel gesture over many
            # GPUs must not fire it per notch.
            self._programmatic_gpu_set = True
            try:
                self.gpu_var.set(label)
            finally:
                self._programmatic_gpu_set = False
            if self._gpu_wheel_after_id is not None:
                self.after_cancel(self._gpu_wheel_after_id)
            self._gpu_wheel_after_id = self.after(
                250, lambda: self._on_gpu_wheel_settled(label)
            )

        self._gpu_wheel_after_id = None  # type: Optional[str]

        self.gpu_dropdown.bind("<MouseWheel>", _on_gpu_wheel)

        LiteButton(
            top_bar, text="🔍 Detect", width=80, command=self._refresh_gpu_list
        ).pack(side="left", padx=5)

        # Pin/Topmost button
        self.is_topmost = False

        def toggle_topmost():
            self.is_topmost = not self.is_topmost
            self.attributes("-topmost", self.is_topmost)
            if self.is_topmost:
                self.pin_btn.configure(
                    text="📌", fg_color="#d35400", hover_color="#e67e22"
                )
            else:
                self.pin_btn.configure(
                    text="📌", fg_color="#2f6fa5", hover_color="#3B8ED0"
                )

        self.pin_btn = LiteButton(top_bar, text="📌", width=30, command=toggle_topmost)
        self.pin_btn.pack(side="right", padx=(5, 10))

        # Exe path button
        LiteButton(
            top_bar, text="⚙ CLI Path", width=85, command=self._set_cli_path
        ).pack(side="right", padx=5)

        # Show exe path label
        self.exe_label = ctk.CTkLabel(
            top_bar, text="", font=("", 9), text_color="gray60"
        )
        self.exe_label.pack(side="right", padx=0)
        self._update_exe_label()

        # === Main content: PanedWindow with tabs + console ===
        # Using a simple pack layout with configurable console

        # Tab view
        self.tabview = ctk.CTkTabview(self, anchor="nw", command=self._on_tab_changed)
        self.tabview.pack(fill="both", expand=True, padx=10, pady=(0, 5))

        # Resize coordinator: mark active resize sessions and flush once at settle.
        self.bind("<Configure>", self._on_root_configure, add="+")

        # Performance fix: CTkTabview is very sensitive to high-frequency <Configure> events.
        # However, CustomTkinter handles internal layout via these events.
        # We can try to reduce the impact by ensuring the main window doesn't update
        # too many internal state variables during the drag.

        # Create tabs. The Overclock page itself is gone — its sections are
        # hosted on the Dashboard; the OverclockTab object still exists
        # (parented to a hidden frame) to own the logic and widgets.
        _tab_dashboard = self.tabview.add("📊 Dashboard")
        _tab_vfcurve = self.tabview.add("📈 VF Curve")
        self._oc_hidden_host = tk.Frame(self)

        # === Output Console lives in its own window now ===
        # The bottom dock is gone; the dashboard gets a Console button.
        # Logs buffer until the window is first opened.
        self.console = _ConsoleWindowProxy(self)
        # Fan-curve editor lives in its own window too (Curve button on the
        # Fan Control section); state survives close-withdraw so Apply with
        # policy=curve activates the edited slot.
        self.curve_editor = _FanCurveEditorProxy(self)

        # Show the window layout immediately before rendering heavy tabs.
        # update_idletasks (layout/paint only) — update() would pump the full
        # event loop mid-build, re-entering callbacks against half-built tabs.
        self.update_idletasks()

        # Placeholders for tabs
        self.tab_dashboard = None
        self.tab_autoscan = None
        self.tab_overclock = None
        self.tab_vfcurve = None

        # Defer initialization of the default selected tab to avoid blocking startup
        # Build the default (Dashboard) tab at the first event-loop turn —
        # the old after(50) was 50ms of pure scheduler latency before the
        # first screen. after(0) keeps attribute-init order safe.
        self.after(0, self._on_tab_changed)

    def _on_tab_changed(self):
        """Lazy load tabs when they are selected and handle visibility for performance."""
        current_tab = self.tabview.get()

        # First entry into a tab constructs its whole widget page on the spot
        # (~3.4 ms per CTk widget — a visible freeze on weak single-cores), so
        # after startup we prebuild the remaining tabs one per idle slice.
        if not self._tab_prebuild_started:
            self._tab_prebuild_started = True
            self.after(400, self._prebuild_next_tab)

        if current_tab.endswith("Dashboard") and self.tab_dashboard is None:
            self.tab_dashboard = DashboardTab(self.tabview.tab("📊 Dashboard"), self)
            self.register_resize_target(self.tab_dashboard)
            # Clear vfp_lock sentinel if needed
            self.tab_dashboard._last_vfp_lock_mv = object()
            self._sync_dashboard_lock_state_from_cache()
            # Force one immediate lock-state refresh chain for dashboard-only usage.
            self._query_gpu_get()
            self.tab_dashboard._fetch_once()

        # Leaving VF Curve: stop its crosshair timer and hand polling back to
        # the dashboard so the metric rows refresh again.
        if not current_tab.endswith("VF Curve"):
            if self.tab_vfcurve is not None:
                self.tab_vfcurve.stop_live_poll()
            if self.tab_dashboard is not None:
                self.tab_dashboard._set_vfcurve_active(False)

        elif current_tab.endswith("VF Curve"):
            if self.tab_vfcurve is None:
                self.tab_vfcurve = VFCurveTab(self.tabview.tab("📈 VF Curve"), self)
                self.register_resize_target(self.tab_vfcurve)
                if hasattr(self, "_locked_voltage_mv_cache"):
                    self.tab_vfcurve.sync_lock_from_voltage(
                        self._locked_voltage_mv_cache
                    )
                if hasattr(self, "_gpu_limits_cache") and self._gpu_limits_cache:
                    self.tab_vfcurve.sync_freq_locks_from_cache(self._gpu_limits_cache)
            # Crosshair refresh is owned by vfcurve's own low-cadence timer so
            # the dashboard poll's after(0) completion cannot interpose a blit
            # ahead of a mouse-press on the curve.
            self.tab_vfcurve.start_live_poll()
            if self.tab_dashboard is not None:
                self.tab_dashboard._set_vfcurve_active(True)
            # P-States are a per-GPU capability: query once per GPU
            # selection, not on every tab entry.
            gpu = self.selected_gpu_target()
            if gpu is None or self._pstates_cached_for != gpu:
                self._query_gpu_get()
            # Load only if the tab has no data yet: curve changes are
            # covered by the action-triggered refresh chain.
            if not self.tab_vfcurve._voltages:
                self.tab_vfcurve._refresh_curve()

    def _overclock_content_host(self):
        """Dashboard frame hosting the overclock top panels (integration mode)."""
        return getattr(self.tab_dashboard, "oc_panels_host", None)

    def _fan_content_host(self):
        """Dashboard frame hosting the fan-control section."""
        return getattr(self.tab_dashboard, "fan_panels_host", None)

    def _prebuild_next_tab(self):
        """Construct one not-yet-built tab per call, in idle slices.

        Tk/Tcl is single-threaded — widget construction cannot be moved off
        the main thread — but building hidden tab pages AFTER first paint
        (instead of on first click) removes the per-tab entry freeze. One
        tab per slice keeps the event loop responsive between builds.
        """
        builders = [
            ("tab_overclock", "⚡ Overclock", OverclockTab),
            ("tab_vfcurve", "📈 VF Curve", VFCurveTab),
        ]
        for attr, tab_name, cls in builders:
            if getattr(self, attr, None) is not None:
                continue
            try:
                if cls is OverclockTab:
                    tab = cls(
                        self._oc_hidden_host,
                        self,
                        content_parent=self._overclock_content_host(),
                        fan_parent=self._fan_content_host(),
                    )
                else:
                    tab = cls(self.tabview.tab(tab_name), self)
                setattr(self, attr, tab)
                self.register_resize_target(tab)
                if attr == "tab_vfcurve":
                    if hasattr(self, "_locked_voltage_mv_cache"):
                        tab.sync_lock_from_voltage(self._locked_voltage_mv_cache)
                    if hasattr(self, "_gpu_limits_cache") and self._gpu_limits_cache:
                        tab.sync_freq_locks_from_cache(self._gpu_limits_cache)
                    # Background preload: fetch the curve once the dashboard
                    # is up so the first tab switch shows data instantly.
                    self.after(600, tab._refresh_curve)
                elif attr == "tab_overclock":
                    if hasattr(self, "_gpu_limits_cache") and self._gpu_limits_cache:
                        tab.check_capabilities(self._gpu_limits_cache)
                        tab.update_limits(self._gpu_limits_cache)
                    else:
                        # First paint must already be the correct layout.
                        # Priority: (1) probe-time capability flags from GPU
                        # discovery (gpu_type.rs verdict — is_mobile etc.),
                        # (2) LAST session's persisted limits from config
                        # (also carries slider ranges). With either applied,
                        # the later info query finds matching verdicts (mode
                        # early-return, xbar no-op) and nothing re-packs.
                        # A stale config cache (GPU swapped) self-corrects
                        # with one layout switch — the pre-cache behavior.
                        last_idx = self.get_current_gpu_index()
                        flags = (
                            self._gpu_flags_by_idx.get(last_idx)
                            if last_idx is not None
                            else None
                        )
                        try:
                            if flags:
                                tab.check_capabilities(dict(flags))
                            else:
                                cached = self.config.get("last_gpu_limits")
                                if isinstance(cached, dict) and cached:
                                    tab.check_capabilities(dict(cached))
                                    tab.update_limits(dict(cached))
                        except Exception:
                            pass
                    if self._gpu_pstates_cache:
                        tab.set_supported_pstates(self._gpu_pstates_cache)
                    if self._vfp_offset_state_cache is not None:
                        has_vfp_offset, uniform_offset = self._vfp_offset_state_cache
                        tab.set_vfp_state(has_vfp_offset, uniform_offset)
                self.console.mirror(
                    "prebuild overclock OK; cache has range keys: "
                    f"{sorted(k for k in (getattr(self, '_gpu_limits_cache', {}) or {}) if 'power' in k)}"
                )
            except Exception:
                # A failed prebuild must not break startup; the tab will be
                # built lazily on first entry as before. Surface it — a silent
                # swallow here cost a full startup's worth of limit updates.
                self.console.append(
                    f"[GUI] Tab prebuild failed:\n{traceback.format_exc()}\n"
                )
                return
            self.after(100, self._prebuild_next_tab)
            return
        if self.tab_autoscan is None and self.tab_vfcurve is not None:
            try:
                self.tab_autoscan = AutoscanTab(self.tab_vfcurve.autoscan_host, self)
                self.register_resize_target(self.tab_autoscan)
            except Exception:
                return

        # If an older session suspended tab children, restore once and keep normal geometry.
        # Suspending CTkScrollableFrame-heavy tabs can corrupt layout after repeated resizes.
        for internal_name in [
            "tab_dashboard",
            "tab_autoscan",
            "tab_overclock",
            "tab_vfcurve",
        ]:
            tab_obj = getattr(self, internal_name, None)
            if tab_obj is None or not hasattr(tab_obj, "_suspended_children"):
                continue
            for child, mgr, info in tab_obj._suspended_children:
                if mgr == "pack":
                    child.pack(**info)
                elif mgr == "grid":
                    child.grid(**info)
                elif mgr == "place":
                    child.place(**info)
            del tab_obj._suspended_children

    def _update_exe_label(self):
        exe = self.config.get("cli_exe_path", "")
        short = os.path.basename(exe) if exe else "Not set"
        self.exe_label.configure(text=f"[{short}]")

    def _set_cli_path(self):
        """Open file dialog to select CLI executable."""
        from tkinter import filedialog

        path = filedialog.askopenfilename(
            title="Select nvoc-auto-optimizer.exe",
            filetypes=[("Executable", "*.exe"), ("All Files", "*.*")],
        )
        if path:
            self.config.set("cli_exe_path", path)
            self.runner.exe_path = path
            # Update cwd
            self.cli_cwd = os.path.dirname(os.path.dirname(path))
            if os.path.basename(self.cli_cwd) == "target":
                self.cli_cwd = os.path.dirname(self.cli_cwd)
            self._update_exe_label()
            self.console.append(f"[GUI] CLI path set to: {path}\n")
            self._refresh_gpu_list()

    def _on_cli_output(self, text: str):
        """Buffer worker output and schedule one batched UI update."""
        with self._cli_output_lock:
            self._cli_output_buffer.append(text)
            if self._cli_output_flush_id is None:
                self._cli_output_flush_id = self.after(100, self._flush_cli_output)

    def _flush_cli_output(self) -> None:
        with self._cli_output_lock:
            self._cli_output_flush_id = None
            if not self._cli_output_buffer:
                return
            buffered, self._cli_output_buffer = self._cli_output_buffer, []
        self.console.append_batch(buffered)

    def run_background(self, name: str, task: Callable[[], Any]) -> Any:
        """Submit non-UI work to the central GUI task runner."""
        return self.tasks.submit(name, task)

    def register_resize_target(self, target: Any):
        """Register a tab-like object that supports on_resize_state_changed()."""
        if target is None or target in self._resize_targets:
            return
        self._resize_targets.append(target)

    def _notify_resize_targets(self, resizing: bool, force_flush: bool = False):
        for target in list(self._resize_targets):
            cb = getattr(target, "on_resize_state_changed", None)
            if not callable(cb):
                continue
            try:
                cb(resizing=resizing, force_flush=force_flush)
            except Exception:
                # Resize hooks are best-effort and must never break the UI
                # thread — but a swallowed hook also silently skips whatever
                # that hook was mid-applying (e.g. the deferred limits
                # flush). Log it so the skipped work is visible.
                self.console.append(
                    f"[GUI] Resize hook failed:\n{traceback.format_exc()}\n"
                )

    def _begin_resize_session(self):
        if self._is_resizing:
            return
        self._is_resizing = True
        self._notify_resize_targets(resizing=True)

    def _end_resize_session(self):
        self._resize_settle_after_id = None
        if not self._is_resizing:
            return
        self._is_resizing = False
        self._notify_resize_targets(resizing=False, force_flush=True)

    def _on_root_configure(self, event):
        """Track active drag-resize AND title-bar move sessions.

        A Windows title-bar drag fires <Configure> with the same w/h but a
        changing x/y — so gating on width alone missed pure moves and the
        dashboard NVAPI sweep kept firing once per second, contending with
        DWM compositing and stuttering the drag. Any geometry change
        (x/y/w/h) starts (or re-arms) an interaction session that pauses
        polling; 140 ms of quiet ends it and flushes deferred work.
        """
        if event.widget is not self:
            return
        # Monitor switches surface here as a geometry jump: re-check the
        # UI-scale floor (no-op unless the OS DPI factor crossed it).
        self._apply_min_ui_scale()
        geom = (int(event.x), int(event.y), int(event.width), int(event.height))
        # Only width is used downstream by resize-sensitive redraws, but the
        # session itself keys on the full geometry so moves are covered.
        self._last_root_width = geom[2]
        if self._last_root_geom == geom:
            return
        self._last_root_geom = geom
        self._begin_resize_session()
        if self._resize_settle_after_id:
            try:
                self.after_cancel(self._resize_settle_after_id)
            except Exception:
                pass
        self._resize_settle_after_id = self.after(140, self._end_resize_session)

    def _report_callback_exception(self, exc_type, exc_value, exc_tb):
        """Tk callback exception hook (see __init__ for why it exists).

        The console keeps the UI-visible one-liner; the full traceback goes
        to %LOCALAPPDATA%/nvoc-gui/callback_tracebacks.log so packaged-build
        failures stay diagnosable even with sys.stderr = None.
        """
        text = "".join(traceback.format_exception(exc_type, exc_value, exc_tb))
        try:
            self.console.append(f"[GUI] Callback error: {exc_value!r}\n")
        except Exception:
            pass
        try:
            base = os.environ.get("LOCALAPPDATA") or os.path.expanduser("~")
            log_dir = os.path.join(base, "nvoc-gui")
            os.makedirs(log_dir, exist_ok=True)
            with open(
                os.path.join(log_dir, "callback_tracebacks.log"),
                "a",
                encoding="utf-8",
            ) as file:
                file.write(f"=== {time.strftime('%Y-%m-%d %H:%M:%S')} ===\n{text}\n")
        except OSError:
            pass

    def after(self, ms, func=None, *args):
        """Worker-thread-safe ``Widget.after``.

        tkinter only marshals a cross-thread ``after()`` once the main
        thread is dispatching the Tk loop; before that it blocks ~1s and
        raises ``RuntimeError: main thread is not in main loop``. Startup
        fires workers from ``App.__init__`` (tick zero) whose results
        routinely finish while the UI is still constructing, and every one
        of those deliveries used to race that window — the discovery race
        was just the first one observed. Retry from ANY thread instead of
        dropping: main-thread callers keep tkinter's exact semantics.
        """
        if threading.current_thread() is threading.main_thread():
            return super().after(ms, func, *args)
        deadline = time.monotonic() + 60.0
        while True:
            if getattr(self, "_exiting", False):
                return None
            try:
                return super().after(ms, func, *args)
            except RuntimeError:
                # Each failed attempt already spends ~1s inside tkinter's
                # own main-loop wait; the short pause just paces the retry.
                if time.monotonic() > deadline:
                    self.console.append(
                        "[GUI] Warning: UI loop never came up; a background "
                        "result was dropped.\n"
                    )
                    return None
                time.sleep(0.1)

    def _deliver_to_ui(self, callback: Callable[[], None]) -> None:
        """Deliver one worker result to the UI thread (see ``after``)."""
        self.after(0, callback)

    def set_startup_geometry(self, width: int, height: int, x: int, y: int) -> None:
        """Pin the window to an exact geometry, surviving CTk's DPI re-apply.

        Thin wrapper over the auto-pinning ``geometry()`` override — kept as
        the self-documenting entry point for drivers and tests.
        """
        self.geometry(f"{width}x{height}+{x}+{y}")

    def geometry(self, geometry_string=None):
        """Auto-pinning ``geometry()``.

        Any size+position spec set while the window is UNMAPPED (i.e. any
        driver/test calling plain ``app.geometry(...)`` before ``mainloop``,
        and the app's own constructor) is recorded and re-applied after
        map: CTk's ScalingTracker re-issues geometry from ITS OWN stored
        size at map time, silently clobbering whatever the script set (the
        "window ignores the code's startup dimensions" effect). The
        ``<Map>`` hook re-applies AFTER CTk's own map handler (binding order
        — ours is added later, add="+" runs last), and the after-timer is
        the fallback for already-mapped windows; both clear the pin once
        the requested geometry has stuck.
        """
        if (
            geometry_string is not None
            and "x" in geometry_string
            and not self.winfo_ismapped()
            and not getattr(self, "_exiting", False)
        ):
            # getattr, never a bare read: CTk forwards unknown attributes to
            # tkinter, so a bare read on a half-constructed window raises.
            first_pin = getattr(self, "_startup_geometry_reapply", None) is None
            self._startup_geometry_reapply = geometry_string
            if first_pin:
                self.after(350, self._reapply_startup_geometry)
                self.bind("<Map>", self._on_startup_geometry_map, add="+")
        return super().geometry(geometry_string)

    def _on_startup_geometry_map(self, _event) -> None:
        if self._startup_geometry_reapply is not None:
            # Run after CTk's own <Map> scaling handler (add="+" binding
            # order) so the re-apply lands last and wins.
            self.after(0, self._reapply_startup_geometry)

    def _reapply_startup_geometry(self) -> None:
        spec = self._startup_geometry_reapply
        if spec is None or getattr(self, "_exiting", False):
            return
        if not self.winfo_ismapped():
            # The after(350) fallback can fire before mainloop actually
            # maps the window (long construction): wait for the real map.
            self.after(100, self._reapply_startup_geometry)
            return
        # Mapped now — route through super() so the pinned spec isn't
        # re-recorded, then retire the pin.
        super().geometry(spec)
        self._startup_geometry_reapply = None

    # The chart package (figure density, chart fonts, plot height band) is
    # tuned against the 125%/150% panels this app is developed on; a 100%-
    # scaling 1080p screen renders the VF-curve plot flat and small. The
    # floor below raises the CHART's effective scale to 1.25 on such
    # screens. It used to also raise the whole UI via CTk's manual
    # widget/window multipliers — reverted: the de-CTk'd panels (overclock,
    # fan, buttons) draw point-sized fonts that CTk scaling cannot move,
    # so the widget inflation only produced oversized chrome around
    # unchanged text ("big buttons, tiny fonts"). Higher OS factors
    # (125%, 150%) are passed through untouched.
    _MIN_EFFECTIVE_UI_SCALE = 1.25

    @classmethod
    def _min_ui_scale_multiplier(cls, os_factor: float) -> float:
        """Manual CTk scaling multiplier for an OS DPI factor (1.0 = none)."""
        if os_factor >= cls._MIN_EFFECTIVE_UI_SCALE:
            return 1.0
        return cls._MIN_EFFECTIVE_UI_SCALE / max(0.5, os_factor)

    def _effective_ui_scale(self) -> float:
        """The effective scale the chart package renders at.

        OS DPI factor multiplied by the sub-floor multiplier — the quantity
        the VF-curve chart must match (it used to read CTk's widget scaling,
        which equaled this only while the floor still drove the global
        multipliers).
        """
        os_factor = self._os_dpi_factor()
        return os_factor * self._min_ui_scale_multiplier(os_factor)

    # X11 sessions expose their HiDPI scale as the Xft.dpi X resource
    # (96/120/144/168/192 for 100/125/150/175/200%). Tk still reports the
    # X server's 96-dpi logical screen size, and CustomTkinter 6 hardcodes
    # 1.0 for Linux ("DPI awareness on Linux not implemented"), so neither
    # of those sources can be used. Clamp a nonsense resource to a sane
    # desktop range instead of silently defaulting to 100%.
    _MIN_UI_SCALE = 1.0
    _MAX_UI_SCALE = 3.0
    _x11_dpi_probed = False
    _x11_dpi_factor_value: Optional[float] = None

    def _os_dpi_factor(self) -> float:
        """The window's real OS DPI factor (per-monitor, Win32 truth).

        CTk's per-window dict is filled with a provisional 1.0 at window
        creation and only corrected asynchronously — reading it at
        __init__-time misfires the floor on 150% displays (1.5 UI briefly
        renders at 1.25× and the chart bakes at 125 dpi until CTk's own
        correction lands, which is exactly the "first frame wrong, then it
        re-renders" effect). GetDpiForWindow answers truthfully the moment
        the window exists; the rest are fallbacks for exotic setups.
        On Linux/X11 the equivalent truth is the Xft.dpi X resource.
        """
        try:
            if sys.platform == "win32":
                user32 = ctypes.windll.user32
                GA_ROOT = 2
                hwnd = user32.GetAncestor(self.winfo_id(), GA_ROOT)
                if hwnd:
                    dpi = user32.GetDpiForWindow(hwnd)
                    if dpi:
                        return self._clamp_ui_scale(dpi / 96.0)
        except Exception:
            pass
        if sys.platform.startswith("linux"):
            factor = self._x11_dpi_factor()
            if factor is not None:
                return self._clamp_ui_scale(factor)
        factor = self._system_dpi_factor()
        if sys.platform.startswith("linux"):
            # No Xft.dpi: fall back to Tk's screen scaling (72 dpi per
            # unit) relative to the 96-dpi baseline. On a plain Xorg
            # server with real monitor millimetres this recovers the
            # physical DPI; on the 96-dpi logical X server GNOME exposes
            # it is 1.0, which is the safe no-op.
            try:
                scaling = float(self.tk.call("tk", "scaling"))
                if scaling > 0:
                    factor = max(factor, scaling * 72.0 / 96.0)
            except Exception:
                pass
        return self._clamp_ui_scale(factor)

    @staticmethod
    def _system_dpi_factor() -> float:
        try:
            if sys.platform == "win32":
                dpi = ctypes.windll.user32.GetDpiForSystem()
                if dpi:
                    return dpi / 96.0
        except Exception:
            pass
        return 1.0

    @classmethod
    def _clamp_ui_scale(cls, factor: float) -> float:
        if factor <= 0:
            return 1.0
        return round(min(cls._MAX_UI_SCALE, max(cls._MIN_UI_SCALE, factor)), 2)

    @classmethod
    def _x11_dpi_factor(cls) -> Optional[float]:
        """DPI factor from the Xft.dpi X resource, None when unavailable.

        Read through libX11 rather than spawning `xrdb`: the packaged
        bundle already needs libX11 for _tkinter/Xft and must not depend
        on a CLI tool being on PATH. Result cached — the resource is a
        per-session constant, and this runs from resize callbacks.
        """
        if cls._x11_dpi_probed:
            return cls._x11_dpi_factor_value
        cls._x11_dpi_probed = True
        try:
            import ctypes.util

            lib = None
            for soname in (
                ctypes.util.find_library("X11"),
                "libX11.so.6",
            ):
                if not soname:
                    continue
                try:
                    lib = ctypes.CDLL(soname)
                    break
                except OSError:
                    continue
            if lib is None:
                return None
            lib.XOpenDisplay.restype = ctypes.c_void_p
            lib.XOpenDisplay.argtypes = [ctypes.c_char_p]
            lib.XGetDefault.restype = ctypes.c_char_p
            lib.XGetDefault.argtypes = [
                ctypes.c_void_p,
                ctypes.c_char_p,
                ctypes.c_char_p,
            ]
            lib.XCloseDisplay.argtypes = [ctypes.c_void_p]
            display = lib.XOpenDisplay(None)
            if not display:
                return None
            try:
                raw = lib.XGetDefault(display, b"Xft", b"dpi")
                if raw:
                    dpi = float(raw)
                    if 48.0 <= dpi <= 480.0:
                        cls._x11_dpi_factor_value = dpi / 96.0
            finally:
                lib.XCloseDisplay(display)
        except Exception:
            cls._x11_dpi_factor_value = None
        return cls._x11_dpi_factor_value

    def _matplotlib_dpi_ratio(self) -> float:
        """Device pixel ratio matplotlib's Tk backend applies by itself.

        Matplotlib's TkAgg multiplies the figure dpi by
        ``winfo_fpixels('1i') / 96`` (Linux) or Tk's scaling on Windows.
        On Linux the app now sets Tk scaling to the Xft factor, so the
        backend would double the effective chart dpi unless callers pass
        dpi / ratio. Windows keeps its existing (uncompensated) behavior.
        """
        if sys.platform.startswith("linux"):
            try:
                return max(1.0, float(self.winfo_fpixels("1i")) / 96.0)
            except Exception:
                pass
        return 1.0

    @classmethod
    def _tk_scaling_for_os_factor(cls, os_factor: float) -> float:
        """Tk pixels-per-point for an OS DPI factor (96 dpi baseline).

        Tk uses `tk scaling` only to convert negative (pixel) font sizes
        back to points; Xft then renders those points at its own DPI.
        Leaving the two DPIs disagreeing makes CTk's pixel fonts render
        at 2× their nominal size on a 192-dpi Xft session, which is the
        "big chrome, clipped text" failure. Keep them equal.
        """
        return 96.0 * os_factor / 72.0

    def _apply_linux_ui_scaling(self, os_factor: float) -> None:
        """Make CTk geometry/font scaling and Tk font scaling agree (Linux).

        CustomTkinter 6.0.0 returns 1.0 from its ScalingTracker on every
        non-Windows platform, so CTk widgets and windows stay at 100%
        while Tk/Xft point-sized text renders at Xft.dpi (200% here).
        Mirror the Xft factor into CTk's global multipliers and into Tk's
        point/pixel conversion factor; on Windows CTk already tracks the
        real monitor DPI and this is intentionally a no-op.
        Idempotent and cheap when the factor is unchanged.
        """
        if not sys.platform.startswith("linux"):
            return
        clamped = self._clamp_ui_scale(os_factor)
        if clamped == getattr(self, "_linux_ui_scale_applied", None):
            return
        try:
            if not self.winfo_exists():
                return
        except Exception:
            return
        try:
            self.tk.call("tk", "scaling", self._tk_scaling_for_os_factor(clamped))
            ctk.set_widget_scaling(clamped)
            ctk.set_window_scaling(clamped)
            self._linux_ui_scale_applied = clamped
        except Exception:
            pass

    def _apply_min_ui_scale(self) -> None:
        """Keep the CHART's effective scale at or above the floor.

        Records the sub-floor multiplier for the VF-curve chart package and
        logs the startup verdict to the support log ("1080p chart too small"
        is only diagnosable if the log says whether the floor fired). The
        floor itself still never inflates CTk's global widget/window
        multipliers (that produced oversized chrome around the de-CTk'd
        panels' unchanged point fonts). On Linux the REAL OS DPI factor is
        separately mirrored into CTk and Tk scaling by
        ``_apply_linux_ui_scaling`` — without it CTk stays at 1.0 while
        Xft renders point fonts at Xft.dpi. Idempotent and cheap when
        nothing changed (the resize/move hook calls it to catch monitor
        switches).
        """
        if getattr(self, "_exiting", False):
            return
        os_factor = self._os_dpi_factor()
        self._apply_linux_ui_scaling(os_factor)
        multiplier = self._min_ui_scale_multiplier(os_factor)
        changed = multiplier != getattr(self, "_ui_scale_multiplier_applied", object())
        os_changed = os_factor != getattr(self, "_ui_scale_os_scale_applied", object())
        # The startup verdict lands in the support log on EVERY run — the
        # pre-_build_ui first call has no console yet; the flag makes the
        # next call with a console write it.
        needs_log = not getattr(self, "_ui_scale_logged", False)
        if not changed and not os_changed and not needs_log:
            return
        self._ui_scale_multiplier_applied = multiplier
        self._ui_scale_os_scale_applied = os_factor
        console = getattr(self, "console", None)
        if console is not None:
            # Only consume the startup-log flag once the line actually
            # landed — the pre-_build_ui first call has no console yet.
            self._ui_scale_logged = True
            try:
                tk_scaling = round(float(self.tk.call("tk", "scaling")), 3)
            except Exception:
                tk_scaling = 0
            console.mirror(
                f"ui scale: os_factor={os_factor:g} multiplier={multiplier:g} "
                f"effective={os_factor * multiplier:g} "
                f"(chart floor {self._MIN_EFFECTIVE_UI_SCALE:g}; "
                f"ctk={getattr(self, '_linux_ui_scale_applied', 0):g} "
                f"tk_scaling={tk_scaling:g})"
            )

    def _refresh_gpu_list(self):
        """Query native GPU discovery and populate GPU dropdown."""
        self.console.append("[GUI] Detecting GPUs...\n")

        def _worker():
            retcode, output, gpus = self.backend.list_gpus()
            self._deliver_to_ui(lambda: self._apply_gpu_list(retcode, output, gpus))

        self.run_background("gpu-list", _worker)

    def _start_gpu_reprobe(self) -> None:
        """Begin background GPU rediscovery (scenario A: no GPU at startup).

        Re-runs discovery every few seconds until a non-empty GPU list lands,
        then stops itself. Lets the GUI pick up the dGPU the moment the user
        re-enables it without requiring a manual 'Detect' click.
        """
        if getattr(self, "_exiting", False):
            return
        if self._gpu_reprobe_after_id is not None:
            return  # already armed
        self._gpu_reprobe_after_id = self.after(5000, self._gpu_reprobe_tick)

    def _gpu_reprobe_tick(self) -> None:
        self._gpu_reprobe_after_id = None
        if getattr(self, "_exiting", False):
            return
        # Still no usable GPU? re-probe. _apply_gpu_list re-arms the timer if
        # the list is still empty/failed, and stops it once a GPU lands.
        if not self.selected_gpu_target():
            self._refresh_gpu_list()
        # else: a GPU is selected now — _apply_gpu_list already stopped the
        # reprobe when it populated the dropdown.

    def _stop_gpu_reprobe(self) -> None:
        if self._gpu_reprobe_after_id is not None:
            try:
                self.after_cancel(self._gpu_reprobe_after_id)
            except Exception:
                pass
            self._gpu_reprobe_after_id = None

    def _apply_gpu_list(
        self, retcode: int, output: str, items: List[Dict[str, Any]]
    ) -> None:
        """Apply native GPU discovery results to the dropdown."""
        # Suppress per-tick discovery-error spam during offline backoff: the
        # dashboard already logged one "dGPU probably offline" hint and is
        # re-probing on a slow cadence. Logging every failed re-probe (each
        # producing "NvAPI_EnumPhysicalGPUs failed: API_NOT_INITIALIZED")
        # floods the console just like the pre-backoff status spam did.
        if output and not (retcode != 0 and _is_discovery_offline_error(output)):
            self.console.append(output if output.endswith("\n") else f"{output}\n")
        if retcode != 0:
            if not _is_discovery_offline_error(output):
                self.console.append("[GUI] Failed to detect GPUs.\n")
            self.gpu_dropdown.configure(values=["(detection failed)"])
            self.gpu_var.set("(detection failed)")
            # No GPU detected (e.g. dGPU disabled at launch) — start a background
            # re-probe so the dGPU is picked up when re-enabled.
            self._start_gpu_reprobe()
            return

        short_labels: Dict[int, str] = {}
        long_labels: Dict[int, str] = {}
        gpu_names: Dict[int, str] = {}
        gpu_uuid_map: Dict[int, str] = {}
        # Probe-time capability flags (gpu_type.rs detect_gpu_type computed in
        # discover_gpus) — available the moment detection lands, before the
        # info query, so the overclock panel never paints the desktop modal
        # first and re-packs on a mobile GPU.
        self._gpu_flags_by_idx: Dict[int, Dict[str, Any]] = {}

        for fallback_idx, item in enumerate(items):
            try:
                idx = int(item.get("index", fallback_idx))
            except (TypeError, ValueError):
                idx = fallback_idx
            name = str(item.get("name") or f"GPU {idx}")
            gpu_id_hex = str(item.get("gpu_id_hex") or "").strip()
            short = f"GPU {idx}: {name}"
            long = f"{short}  [{gpu_id_hex}]" if gpu_id_hex else short
            short_labels[idx] = short
            long_labels[idx] = long
            gpu_names[idx] = name
            if gpu_id_hex:
                gpu_uuid_map[idx] = gpu_id_hex
            arch = str(item.get("arch") or item.get("codename") or "").strip()
            if arch:
                self.gpu_arches[idx] = arch
            self._gpu_flags_by_idx[idx] = {
                "gpu_name": name,
                "gpu_architecture": arch,
                "codename": str(item.get("codename") or ""),
                "is_mobile": item.get("is_mobile"),
                "is_legacy_voltage": item.get("is_legacy_voltage"),
                "xbar_supported": item.get("xbar_supported"),
                "backend_nvml": item.get("backend_nvml"),
            }

        ordered_indices = sorted(short_labels.keys())
        if not ordered_indices:
            self.gpu_dropdown.configure(values=["(no GPUs found)"])
            self._programmatic_gpu_set = True
            try:
                self.gpu_var.set("(no GPUs found)")
            finally:
                self._programmatic_gpu_set = False
            # No GPUs visible — re-probe in the background.
            self._start_gpu_reprobe()
            return

        self.gpu_map = {}
        for idx in ordered_indices:
            self.gpu_map[short_labels[idx]] = idx
            self.gpu_map[long_labels[idx]] = idx
        self._gpu_short_label_by_idx = short_labels
        self._gpu_long_label_by_idx = long_labels
        self.gpu_names = gpu_names
        self.gpu_uuid_map = gpu_uuid_map

        self.gpu_dropdown.configure(values=[long_labels[i] for i in ordered_indices])
        last_idx_raw = str(self.config.get("last_gpu_idx", "")).strip()
        last_idx = int(last_idx_raw) if last_idx_raw.isdigit() else None
        last = self.config.get("last_gpu_id", "")
        if last_idx is None and last in self.gpu_map:
            last_idx = self.gpu_map[last]
        if last_idx not in ordered_indices:
            last_idx = ordered_indices[0]

        # Programmatic selection below is guarded (no _on_gpu_changed), so a
        # re-detection that silently falls back to another GPU (the selected
        # part disappeared) must clear the VF curve itself — otherwise the
        # removed GPU's curve lingers on the chart. Compare native targets
        # (uuid > index): a re-indexed list can seat a different card on the
        # same index.
        prev_target = self.selected_gpu_target()
        self._programmatic_gpu_set = True
        try:
            self.gpu_var.set(short_labels[last_idx])
        finally:
            self._programmatic_gpu_set = False
        if (
            prev_target is not None
            and prev_target != self.selected_gpu_target()
            and self.tab_vfcurve is not None
        ):
            self.tab_vfcurve.on_gpu_changed()
        self.console.append(f"[GUI] Found {len(ordered_indices)} GPU(s).\n")
        # A GPU landed — stop the background re-probe (no longer needed).
        self._stop_gpu_reprobe()
        # Detection landed after the overclock panel was built (slow NVAPI
        # init / GCOFF wake): apply the probe-time capability flags now so
        # the mobile/desktop layout corrects immediately, not at info time.
        if self.tab_overclock is not None:
            flags = self._gpu_flags_by_idx.get(last_idx)
            if flags:
                try:
                    self.tab_overclock.check_capabilities(dict(flags))
                except Exception:
                    pass
        self._query_gpu_info()

    def _on_gpu_changed(self, selected: str):
        """Called by CTkOptionMenu when the user picks a different GPU."""
        # A pending wheel-debounced switch is superseded by this explicit pick
        if self._gpu_wheel_after_id is not None:
            self.after_cancel(self._gpu_wheel_after_id)
            self._gpu_wheel_after_id = None
        if self._programmatic_gpu_set:
            return  # ignore changes triggered by our own gpu_var.set() calls
        if selected.startswith("("):
            return  # placeholder value, nothing to do

        selected_idx = self.gpu_map.get(selected)
        if selected_idx is None:
            m = re.match(r"^GPU\s+(\d+)\s*:", selected)
            selected_idx = int(m.group(1)) if m else None
        if selected_idx is not None and selected_idx in self._gpu_short_label_by_idx:
            short = self._gpu_short_label_by_idx[selected_idx]
            self._programmatic_gpu_set = True
            try:
                self.gpu_var.set(short)
            finally:
                self._programmatic_gpu_set = False
            self.config.set("last_gpu_idx", str(selected_idx))
            self.config.set("last_gpu_id", short)
            self.console.append(f"[GUI] GPU switched to: {short}\n")
        else:
            self.config.set("last_gpu_id", selected)
            self.console.append(f"[GUI] GPU switched to: {selected}\n")

        # Reset dashboard VFP-lock sentinel so first poll after switch always syncs
        if self.tab_dashboard is not None:
            self.tab_dashboard._last_vfp_lock_mv = object()
        self._invalidate_query_cache()
        self._dashboard_gpu_lock_active = False
        self._dashboard_mem_lock_active = False
        self._pstates_cached_for = None
        self._vfp_offset_state_cache = None
        self._gpu_pstates_cache = []
        if self.tab_overclock:
            self.tab_overclock.set_vfp_state(False)
            self.tab_overclock.set_supported_pstates([])
        # VF curve: the previous GPU's curve (point indices, voltages, lock
        # state, P0 walls) is meaningless against the new part — clear it and
        # reload; a GPU with no V/F interface stays cleared with a message.
        if self.tab_vfcurve is not None:
            self.tab_vfcurve.on_gpu_changed()

        # Re-run the full init chain: info → limits → status → OC values → curve
        self._query_gpu_info()

    def _on_gpu_wheel_settled(self, label: str):
        """Fire the GPU-switch query chain after wheel scrolling settles."""
        self._gpu_wheel_after_id = None
        self._on_gpu_changed(label)

    def _query_gpu_info(self):
        """Run 'info' for the selected GPU and parse hardware limits.

        'get' (P-States / OC capabilities) has no dependency on 'info' — fire
        it concurrently; pynvoc queries run lock-free against the Arc'd
        inventory snapshot, so they genuinely overlap instead of queueing.
        'status' stays chained after info (its merge wants the info cache).
        """
        self.run_gpu_query_async(
            ["info"],
            lambda _retcode, output: self._parse_gpu_info(output),
            thread_name="gpu-info",
        )
        self.run_gpu_query_async(["get"], self._apply_gpu_get, thread_name="gpu-get")

    def _parse_gpu_info(self, output: str):
        """Parse 'info' output to extract hardware limits for overclock tab."""
        limits = parse_info_limits(output)

        # Add cached GPU identity fields to limits for capability checks
        current_gpu_idx = self.get_current_gpu_index()
        if current_gpu_idx is not None and current_gpu_idx in self.gpu_names:
            limits["gpu_name"] = self.gpu_names[current_gpu_idx]
        if current_gpu_idx is not None and current_gpu_idx in self.gpu_arches:
            limits["gpu_architecture"] = self.gpu_arches[current_gpu_idx]

        if current_gpu_idx is not None and limits.get("gpu_architecture"):
            self.gpu_arches[current_gpu_idx] = str(limits["gpu_architecture"])

        if limits:
            self.console.append(f"[GUI] GPU limits: {limits}\n")
            # Store limits so _apply_initial_status can merge current OC values.
            # NOTE: No race condition here — _query_initial_status() is called
            # synchronously at the end of this callback (which itself runs on the
            # main thread via after(0,...)).  The 'status' worker thread is only
            # spawned *after* _gpu_limits_cache is fully populated, so
            # _apply_initial_status always sees a complete cache.
            self._gpu_limits_cache = limits
            # Persist for next session's first-paint layout pre-apply (see
            # _prebuild_next_tab): the payload carries the capability flags
            # (is_mobile / xbar_supported / is_legacy_voltage, from gpu_type.rs)
            # plus the slider ranges. Validate JSON-safety first — a
            # non-serializable value would kill config's flush-loop thread.
            import json as _json

            try:
                _json.loads(_json.dumps(limits))
                self.config.set("last_gpu_limits", limits)
            except (TypeError, ValueError):
                pass
            if self.tab_overclock:
                self.tab_overclock.check_capabilities(limits)
                self.tab_overclock.update_limits(limits)
            # Expose power watt info for dashboard
            if "power_watt_max" in limits:
                self.gpu_power_watt_max: int = limits["power_watt_max"]
                self.gpu_power_watt_min: int = limits.get("power_watt_min", 0)
        else:
            self.console.append("[GUI] Warning: 'info' returned no parseable limits.\n")

        # Always query status after info, regardless of parse result.
        # _apply_initial_status will merge into whatever _gpu_limits_cache contains.
        # ('get' was already fired concurrently with 'info' in _query_gpu_info.)
        self._query_initial_status()

    def _query_initial_status(self):
        """Run 'status' once at startup to detect VFP lock, then refresh VF curve."""
        self.run_gpu_query_async(
            ["status"], self._apply_initial_status, thread_name="init-status"
        )

    def _query_gpu_get(self):
        """Run 'get' once to capture supported P-States and related OC capabilities."""
        self.run_gpu_query_async(["get"], self._apply_gpu_get, thread_name="gpu-get")

    def _query_overclock_status(self):
        """Run 'status' and refresh Overclock current values from latest cache."""
        self.run_gpu_query_async(
            ["status"],
            self._apply_overclock_status,
            thread_name="overclock-status",
            allow_wake=False,  # automatic refresh chain: never block GC6
        )

    @staticmethod
    def _native_query_payload(output: str) -> Optional[Dict[str, Any]]:
        """Extract the JSON body emitted by NativeBackend query helpers."""
        return native_query_payload(output)

    @staticmethod
    def _parse_status_current_values(
        output: str,
    ) -> Tuple[Optional[float], Dict[str, Any]]:
        """Extract lock voltage and current OC/limit values from CLI 'status' output."""
        return parse_status_current_values(output)

    def _apply_overclock_status(self, retcode: int, output: str):
        """Apply status-derived current values to cache and Overclock controls."""
        if retcode != 0:
            self.console.append(
                "[GUI] Warning: failed to refresh overclock status cache.\n"
            )
            return

        _, limits_update = self._parse_status_current_values(output)
        if not limits_update:
            return

        merged = {**getattr(self, "_gpu_limits_cache", {}), **limits_update}
        self._gpu_limits_cache = merged
        if self.tab_overclock:
            self.tab_overclock.update_limits(merged)

    @staticmethod
    def _parse_supported_pstates(output: str) -> List[str]:
        """Extract ordered NVML P-State labels from CLI 'get' output."""
        return parse_supported_pstates(output)

    @staticmethod
    def _parse_nvml_power_limits_from_get(output: str) -> Dict[str, int]:
        """Extract NVML power limit values (W) from CLI 'get' output."""
        return parse_nvml_power_limits_from_get(output)

    @staticmethod
    def _parse_nvapi_power_current_from_get(output: str) -> Dict[str, int]:
        """Extract NVAPI power limit current (%) from CLI 'get' output."""
        return parse_nvapi_power_current_from_get(output)

    def _apply_gpu_get(self, retcode: int, output: str):
        """Merge supported P-State data from CLI 'get' into the cached GPU state."""
        merged = dict(getattr(self, "_gpu_limits_cache", {}))
        if retcode != 0:
            # Transient read failure (dGPU waking from GC6): KEEP the last
            # known-good P-States instead of wiping the cache to 'unsupported',
            # and schedule a delayed re-probe (wake + re-query).
            self.console.append(
                "[GUI] 'get' query failed (GPU may be waking); keeping last known P-States.\n"
            )
            merged["supported_pstates"] = list(self._gpu_pstates_cache or [])
            self._gpu_limits_cache = merged
            self._sync_dashboard_lock_state_from_cache(merged)
            if self.tab_overclock:
                self.tab_overclock.update_limits(merged)
            if self.tab_vfcurve:
                self.tab_vfcurve.sync_freq_locks_from_cache(merged)
            retries = getattr(self, "_get_reprobe_count", 0)
            if retries < 2 and getattr(self, "_get_reprobe_pending", False) is False:
                self._get_reprobe_pending = True
                self._get_reprobe_count = retries + 1
                self.after(
                    1500,
                    lambda: (
                        setattr(self, "_get_reprobe_pending", False),
                        self.run_background(
                            "wake-gpu",
                            lambda: self.backend.force_wake(
                                self.selected_gpu_target() or ""
                            ),
                        ),
                        self._query_gpu_get(),
                    ),
                )
            return

        native_payload = self._native_query_payload(output)
        if native_payload is not None:
            self._get_reprobe_count = 0  # success: reset the re-probe budget
            self._pstates_cached_for = self.selected_gpu_target()
            merged.update(native_payload)
            for key in (
                "vfp_lock_gpu_core_upperbound_mhz",
                "vfp_lock_gpu_core_lowerbound_mhz",
                "vfp_lock_memory_upperbound_mhz",
                "vfp_lock_memory_lowerbound_mhz",
            ):
                merged.pop(key, None)
            merged.update(normalize_native_vfp_lock_bounds(native_payload))
            pstates = native_payload.get("supported_pstates", [])
            fresh = (
                [str(pstate) for pstate in pstates] if isinstance(pstates, list) else []
            )
            if fresh or not self._gpu_pstates_cache:
                self._gpu_pstates_cache = fresh
            # else: empty result on a possibly half-awake GPU — keep the last
            # known-good list rather than silently downgrading to 'unsupported'.
            merged["supported_pstates"] = self._gpu_pstates_cache
            self._gpu_limits_cache = merged
            self._sync_dashboard_lock_state_from_cache(merged)
            if fresh and fresh != self._last_pstates_logged:
                self._last_pstates_logged = list(fresh)
                self.console.append(f"[GUI] Supported P-States: {', '.join(fresh)}\n")
            elif not self._gpu_pstates_cache:
                self.console.append(
                    "[GUI] Warning: native settings returned no supported P-States.\n"
                )
            if self.tab_overclock:
                self.tab_overclock.update_limits(merged)
            if self.tab_vfcurve:
                self.tab_vfcurve.sync_freq_locks_from_cache(merged)
            return

        pstates = self._parse_supported_pstates(output)
        self._gpu_pstates_cache = pstates

        for key in (
            "vfp_lock_gpu_core_upperbound_mhz",
            "vfp_lock_gpu_core_lowerbound_mhz",
            "vfp_lock_memory_upperbound_mhz",
            "vfp_lock_memory_lowerbound_mhz",
        ):
            merged.pop(key, None)
        merged.update(self._parse_vfp_lock_bounds(output))

        legacy_bounds = self._parse_legacy_overvolt_bounds(output)
        if legacy_bounds:
            for key in (
                "legacy_overvolt_pstate",
                "legacy_overvolt_current_mv",
                "legacy_overvolt_min_mv",
                "legacy_overvolt_max_mv",
            ):
                merged.pop(key, None)
            merged.update(legacy_bounds)

        nvml_power = self._parse_nvml_power_limits_from_get(output)
        if nvml_power:
            for key in (
                "power_limit_nvml_current_w",
                "power_limit_nvml_min_w",
                "power_limit_nvml_max_w",
            ):
                merged.pop(key, None)
            merged.update(nvml_power)

        nvapi_power = self._parse_nvapi_power_current_from_get(output)
        if nvapi_power:
            merged["power_limit_current"] = nvapi_power["power_limit_current"]

        merged["supported_pstates"] = pstates
        self._gpu_limits_cache = merged
        self._sync_dashboard_lock_state_from_cache(merged)

        if pstates and pstates != self._last_pstates_logged:
            self._last_pstates_logged = list(pstates)
            self.console.append(f"[GUI] Supported P-States: {', '.join(pstates)}\n")
        elif pstates:
            pass
        else:
            self.console.append(
                "[GUI] Warning: 'get' returned no parseable supported P-States.\n"
            )

        if self.tab_overclock:
            self.tab_overclock.update_limits(merged)
        if self.tab_vfcurve:
            self.tab_vfcurve.sync_freq_locks_from_cache(merged)

    def _sync_dashboard_lock_state_from_cache(
        self, limits: Optional[Dict[str, Any]] = None
    ) -> None:
        """Update dashboard GPU/MEM lock indicators from cached 'get' lock bounds."""
        source = (
            limits if limits is not None else getattr(self, "_gpu_limits_cache", {})
        )
        source = source or {}

        def _has_pair(lo_key: str, hi_key: str) -> bool:
            lo = source.get(lo_key)
            hi = source.get(hi_key)
            try:
                return (
                    lo is not None
                    and hi is not None
                    and str(lo).strip() != ""
                    and str(hi).strip() != ""
                )
            except Exception:
                return False

        self._dashboard_gpu_lock_active = _has_pair(
            "vfp_lock_gpu_core_lowerbound_mhz",
            "vfp_lock_gpu_core_upperbound_mhz",
        )
        self._dashboard_mem_lock_active = _has_pair(
            "vfp_lock_memory_lowerbound_mhz",
            "vfp_lock_memory_upperbound_mhz",
        )

    @staticmethod
    def _parse_vfp_lock_bounds(output: str) -> Dict[str, int]:
        """Parse VFP lock bounds (core/memory) from CLI 'get' output."""
        return parse_vfp_lock_bounds(output)

    @staticmethod
    def _parse_legacy_overvolt_bounds(output: str) -> Dict[str, int | str]:
        """Parse legacy Overvolt rows from CLI 'get' output and normalize to mV."""
        return parse_legacy_overvolt_bounds(output)

    def _apply_initial_status(self, retcode: int, output: str):
        """Parse VFP Lock and current OC settings from 'status' output, sync all tabs."""
        locked_voltage_mv = None  # type: Optional[float]

        if retcode == 0:
            locked_voltage_mv, limits_update = self._parse_status_current_values(output)

            # Merge parsed current values with cached limits and push to overclock tab
            if limits_update:
                cached = getattr(self, "_gpu_limits_cache", {})
                merged = {**cached, **limits_update}
                self._gpu_limits_cache = merged  # update cache for lazy load
                # Ensure check_capabilities is called with gpu_name for proper capability detection
                if "gpu_name" in merged and self.tab_overclock:
                    self.tab_overclock.check_capabilities(merged)
                self.console.append(
                    f"[GUI] OC current values from status: {limits_update}\n"
                )
                if self.tab_overclock:
                    self.tab_overclock.update_limits(merged)

        if locked_voltage_mv is not None:
            self.console.append(
                f"[GUI] VFP lock detected at {locked_voltage_mv:.2f} mV syncing...\n"
            )
        else:
            self.console.append("[GUI] VFP lock: None\n")

        # Sync lock state into vfcurve tab. A curve fetch is only needed to
        # resolve the pending lock before data exists; with data loaded the
        # sync itself maps the lock to a point index.
        self._locked_voltage_mv_cache = locked_voltage_mv
        if self.tab_vfcurve:
            self.tab_vfcurve.sync_lock_from_voltage(locked_voltage_mv)
            if not self.tab_vfcurve._voltages:
                self.tab_vfcurve._refresh_curve()
        else:
            self.refresh_vfp_offset_state()

    def _apply_vfp_offset_state(
        self, has_vfp_offset: bool, uniform_core_offset_mhz: Optional[int] = None
    ):
        """Cache and push the current VF curve offset state into interested tabs."""
        self._vfp_offset_state_cache = (has_vfp_offset, uniform_core_offset_mhz)
        if self.tab_overclock:
            self.tab_overclock.set_vfp_state(has_vfp_offset, uniform_core_offset_mhz)

    def _get_vfp_offset_gpu_key(self) -> str:
        """Return a stable key for the currently selected GPU."""
        uuid = self.get_current_gpu_uuid()
        if uuid:
            return uuid
        idx = self.get_current_gpu_index()
        return f"gpu_{idx if idx is not None else 0}"

    def refresh_vfp_offset_state(self, force: bool = False):
        """Refresh pointwise VF offset state without requiring the VF Curve tab UI."""
        if self.tab_vfcurve is not None:
            return
        if self._vfp_offset_refresh_inflight:
            self._pending_vfp_offset_refresh = True
            return
        if (not force) and self._vfp_offset_state_cache is not None:
            self._apply_vfp_offset_state(*self._vfp_offset_state_cache)
            return

        gpu = self.selected_gpu_target()
        if gpu is None:
            return

        self._vfp_offset_refresh_inflight = True
        self._pending_vfp_offset_refresh = False
        gpu_key = self._get_vfp_offset_gpu_key()

        def _worker():
            retcode = 0
            vfp_offset_state = None
            try:
                points = self.backend.query_public_vftable(gpu)
                vfp_offset_state = get_vfp_offset_state_from_points(points)
            except Exception:
                retcode = -1
            self.after(
                0,
                lambda: self._on_vfp_offset_refresh_done(
                    gpu_key, retcode, vfp_offset_state
                ),
            )

        self.run_background("detect-vfp-offset", _worker)

    def _on_vfp_offset_refresh_done(
        self,
        gpu_key: str,
        retcode: int,
        vfp_offset_state: Optional[Tuple[bool, Optional[int]]],
    ) -> None:
        """Finalize a lightweight VF offset refresh."""
        self._vfp_offset_refresh_inflight = False
        rerun = self._pending_vfp_offset_refresh and self.tab_vfcurve is None
        self._pending_vfp_offset_refresh = False

        if (
            gpu_key == self._get_vfp_offset_gpu_key()
            and retcode == 0
            and vfp_offset_state is not None
        ):
            self._apply_vfp_offset_state(*vfp_offset_state)

        if rerun:
            self.refresh_vfp_offset_state(force=True)

    def get_gpu_args(self) -> List[str]:
        """Get the --gpu=ID argument list for the currently selected GPU."""
        gpu_text = self.gpu_var.get()
        if gpu_text.startswith("("):
            return []

        # Use the gpu_map built during detection
        if gpu_text in self.gpu_map:
            return [f"--gpu={self.gpu_map[gpu_text]}"]

        # Fallback: try to extract GPU index from "GPU N: ..." format
        m = re.match(r"^GPU\s+(\d+)\s*:", gpu_text)
        if m:
            return [f"--gpu={m.group(1)}"]

        # If we can't parse it, don't pass --gpu
        return []

    def get_current_gpu_index(self) -> Optional[int]:
        """Return the integer index of the currently selected GPU, or None."""
        gpu_text = self.gpu_var.get()
        if gpu_text in self.gpu_map:
            return self.gpu_map[gpu_text]
        m = re.match(r"^GPU\s+(\d+)\s*:", gpu_text)
        if m:
            return int(m.group(1))
        return None

    def get_current_gpu_uuid(self) -> Optional[str]:
        """Return the UUID string of the currently selected GPU, or None."""
        idx = self.get_current_gpu_index()
        if idx is not None:
            return self.gpu_uuid_map.get(idx)
        return None

    def selected_gpu_target(self) -> Optional[str]:
        """Return the native pynvoc GPU target for the current selection."""
        idx = self.get_current_gpu_index()
        if idx is None:
            return None
        return self.gpu_uuid_map.get(idx) or str(idx)

    def show_gpu_command(self, command_args: List[str]) -> None:
        """Run a GPU-scoped native query and stream it to the console."""
        command_name = command_args[0] if command_args else ""
        self.run_gpu_query_async(
            command_args,
            lambda retcode, output: (
                self.console.append(output if output.endswith("\n") else f"{output}\n")
                if retcode == 0
                else self.console.append(f"{output}\n")
            ),
            thread_name=f"show-{command_name or 'query'}",
        )

    # TTL for reused query results. Tab entry / GPU-switch chains re-query the
    # same (gpu, command) within a couple of seconds; serving the cached
    # result collapses those redundant driver round-trips.
    _QUERY_CACHE_TTL_S = 2.0

    def _query_cache_key(self, gpu: Any, command_name: str) -> Optional[str]:
        gpu_id = getattr(gpu, "gpu_id", None)
        if gpu_id is None:
            uuid = getattr(gpu, "uuid", None)
            gpu_id = uuid if uuid else repr(gpu)
        return f"{gpu_id}:{command_name}"

    def _invalidate_query_cache(self) -> None:
        with self._query_cache_lock:
            self._query_result_cache.clear()

    def run_gpu_query_async(
        self,
        command_args: List[str],
        callback: Callable[[int, str], None],
        thread_name: str = "gpu-query",
        use_cache: bool = True,
        allow_wake: bool = True,
    ) -> bool:
        """Run a GPU-scoped native query asynchronously and return whether it started."""
        gpu = self.selected_gpu_target()
        if gpu is None:
            return False
        command_name = command_args[0] if command_args else ""
        if command_name not in {"info", "status", "get"}:
            callback(-1, f"Unsupported native query: {command_name}")
            return False

        cache_key = self._query_cache_key(gpu, command_name)
        if use_cache:
            now = time.monotonic()
            with self._query_cache_lock:
                cached = self._query_result_cache.get(cache_key)
                if cached is not None:
                    ts, retcode, output = cached
                    if now - ts < self._QUERY_CACHE_TTL_S:
                        self.after(0, lambda: callback(retcode, output))
                        return True

        def _worker():
            retcode, output, _parsed = self.backend.run_query(
                gpu, command_name, allow_wake=allow_wake
            )
            if retcode == 0:
                with self._query_cache_lock:
                    self._query_result_cache[cache_key] = (
                        time.monotonic(),
                        retcode,
                        output,
                    )
            # Guard the main-thread marshal during shutdown: an inflight
            # worker (dash-poll / vfcurve-refresh) may complete after
            # _do_shutdown sets _exiting and tears down widgets; scheduling
            # after() on a destroyed root raises a Tcl error. _deliver_to_ui
            # also rides out the pre-mainloop startup window.
            if not getattr(self, "_exiting", False):
                self._deliver_to_ui(lambda: callback(retcode, output))

        self.run_background(thread_name, _worker)
        return True

    def curve_editor_state(self) -> Tuple[int, Optional[List[Tuple[int, int]]]]:
        """The curve editor's held (slot, points) — consumed by
        NativeBackend.activate_fan_curve on Apply with policy=curve."""
        return self.curve_editor.current_state()

    def _on_native_output(self, text: str, _level: str = "info") -> None:
        if getattr(self, "_exiting", False):
            return
        self.after(0, lambda: self.console.append(text))

    def run_native_action(
        self,
        description: str,
        action: Callable[[Any], Optional[str]],
        on_finished: Optional[Callable[[int], None]] = None,
    ) -> bool:
        if self.selected_gpu_target() is None:
            self.console.append("[GUI] No GPU selected.\n")
            if on_finished is not None:
                self.after(0, lambda: on_finished(-1))
            return False
        started = self.backend.run_action(
            description,
            action,
            self._on_native_output,
            lambda code: (
                None
                if getattr(self, "_exiting", False)
                else self.after(
                    0,
                    lambda: self._after_native_action(code, on_finished, description),
                )
            ),
        )
        if not started:
            return False
        return True

    def run_native_action_chain(
        self, commands: List[Tuple[str, Callable[[Any], Optional[str]]]]
    ) -> None:
        queue = list(commands)
        all_commands = list(commands)

        def start_next(_code: int = 0) -> None:
            if _code != 0:
                return
            if not queue:
                self.refresh_after_native_action(
                    curve_affecting=any(
                        k in " ".join(d for d, _ in all_commands).lower()
                        for k in self._CURVE_AFFECTING
                    )
                )
                return
            description, action = queue.pop(0)
            started = self.backend.run_action(
                description,
                action,
                self._on_native_output,
                lambda code: self.after(0, lambda: start_next(code)),
            )
            if not started:
                return

        start_next()

    # Only these actions can change the VF curve; everything else (PPAB,
    # fan, D-Notifier, TGP, temp ...) skips the curve re-query.
    _CURVE_AFFECTING = ("vfp", "offset", "curve", "reset all")

    def _after_native_action(
        self,
        code: int,
        on_finished: Optional[Callable[[int], None]] = None,
        description: str = "",
    ) -> None:
        if on_finished is not None:
            on_finished(code)
        if code == 0:
            low = description.lower()
            self.refresh_after_native_action(
                curve_affecting=any(k in low for k in self._CURVE_AFFECTING)
            )

    def refresh_after_native_action(self, curve_affecting: bool = False) -> None:
        """Re-query everything after a native action (4-query chain).

        Coalesced: bursts (chained actions, PPAB auto-enable during mobile
        panel load) collapse into one deferred chain instead of stacking
        callback storms on the UI thread. The VF-curve re-query runs only
        when the action can actually change the curve (offsets / VFP ops).
        """
        if curve_affecting:
            self._pending_chain_curve = True
        if self._refresh_chain_after_id is not None:
            self.after_cancel(self._refresh_chain_after_id)
        self._refresh_chain_after_id = self.after(
            300, self._refresh_after_native_action_now
        )

    def _refresh_after_native_action_now(self) -> None:
        self._refresh_chain_after_id = None
        want_curve = getattr(self, "_pending_chain_curve", False)
        self._pending_chain_curve = False
        # A native action mutated GPU state — cached query results are stale.
        self._invalidate_query_cache()
        self._query_gpu_get()
        self._query_overclock_status()
        if self.tab_dashboard:
            self.tab_dashboard._fetch_once()
        if self.tab_vfcurve and want_curve:
            # force=True: a deliberate curve-affecting WRITE must re-query
            # even inside the 2.5 s dedup window — a voltage addend applied
            # right after an auto-refresh tick would otherwise leave the
            # tab showing the pre-write synthesis until the next tick.
            self.tab_vfcurve._refresh_curve(force=True)

    def run_cli_display(
        self, args: List[str], on_finished: Optional[Callable[[int], None]] = None
    ) -> None:
        """Run CLI command and stream output to the console.

        This helper now accepts an optional completion callback for command chaining.
        """
        self.runner.run(args, cwd=self.cli_cwd, on_finished=on_finished)

    def run_cli(
        self, args: List[str], on_finished: Optional[Callable[[int], None]] = None
    ) -> None:
        """Run CLI command with custom on_finished callback."""
        self.runner.run(args, cwd=self.cli_cwd, on_finished=on_finished)

    def cancel_cli(self):
        """Cancel the running CLI process."""
        self.runner.cancel()

    # ── System Tray ──────────────────────────────────────────────────────────

    def _get_tray_image(self) -> Image.Image:
        """Return a PIL Image for the tray icon.

        Priority:
          1. Same .ico file that PyInstaller uses (next to exe or frozen root).
          2. Any .ico / .png in the app directory.
          3. Programmatically generated NVOC icon as fallback.
        """
        if self._tray_image is not None:
            return self._tray_image

        # Determine the base directory (works both frozen and dev)
        if getattr(sys, "frozen", False):
            base = sys._MEIPASS  # type: ignore[attr-defined]
            exe_dir = os.path.dirname(sys.executable)
        else:
            base = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
            exe_dir = base

        # Candidate icon files in preferred order
        candidates = []
        for d in (exe_dir, base):
            for name in (
                "NVOC-GUI.ico",
                "nvoc_gui.ico",
                "icon.ico",
                "NVOC-GUI.png",
                "nvoc_gui.png",
                "icon.png",
            ):
                candidates.append(os.path.join(d, name))

        for path in candidates:
            if os.path.isfile(path):
                try:
                    img = Image.open(path).convert("RGBA")
                    img = img.resize((64, 64), Image.LANCZOS)
                    self._tray_image = img
                    return img
                except Exception:
                    pass

        # Fallback: generate a simple green "N" icon
        img = Image.new("RGBA", (64, 64), (30, 30, 30, 255))
        # Draw a simple styled rectangle as background
        from PIL import ImageDraw, ImageFont

        draw = ImageDraw.Draw(img)
        draw.rounded_rectangle([4, 4, 60, 60], radius=10, fill=(0, 120, 60, 255))
        try:
            font = ImageFont.truetype("arialbd.ttf", 36)
        except Exception:
            font = ImageFont.load_default()
        draw.text((18, 10), "N", font=font, fill=(255, 255, 255, 255))
        self._tray_image = img
        return img

    def _build_tray_icon(self) -> Optional["pystray.Icon"]:
        """Create and return a new pystray.Icon instance.

        Returns None when pystray is unusable in this environment — the
        import itself probes the display (headless Linux raises
        DisplayNameError from the X11 backend at import time), so it must
        stay lazy and failure-tolerant instead of a module-level import.
        """
        try:
            import pystray
        except Exception:
            return None
        menu = pystray.Menu(
            pystray.MenuItem("显示主界面", self._show_from_tray, default=True),
            pystray.Menu.SEPARATOR,
            pystray.MenuItem("退出", self._quit_app),
        )
        return pystray.Icon("NVOC-GUI", self._get_tray_image(), "NVOC-GUI", menu)

    def _on_unmap(self, event):
        """Called when the window is minimized (iconified)."""
        # Only act on the root window itself, not child widgets
        if event.widget is self:
            self.after(50, self._check_minimized)

    def _check_minimized(self):
        """Hide to tray if the window is currently in iconic (minimized) state."""
        if self.state() == "iconic":
            self._hide_to_tray()

    def _hide_to_tray(self):
        """Hide the main window and show the tray icon."""
        # Build the icon BEFORE withdrawing: on tray-less environments
        # (headless Linux — pystray import fails) the window must stay
        # reachable through the taskbar instead of vanishing.
        tray_icon = self._build_tray_icon()
        if tray_icon is None:
            return
        self.withdraw()
        # (Re)create tray icon each time so pystray state is clean
        if self._tray_icon is not None:
            try:
                self._tray_icon.stop()
            except Exception:
                pass
        self._tray_icon = tray_icon
        self._tray_thread = self.run_background("tray-icon", self._tray_icon.run)
        # Keep-alive: after long tray idles Windows pages the GUI's working
        # set out, making the first restore repaint painfully slow. A slow
        # layout tick keeps the widget pages resident.
        if self._tray_keepalive_id is None:
            self._tray_keepalive_tick()

    _tray_keepalive_id = None

    def _tray_keepalive_tick(self):
        if self._exiting or self.winfo_viewable():
            self._tray_keepalive_id = None
            return
        try:
            self.update_idletasks()
        except Exception:
            self._tray_keepalive_id = None
            return
        self._tray_keepalive_id = self.after(30000, self._tray_keepalive_tick)

    def _show_from_tray(self, icon=None, item=None):
        """Restore the main window from the tray."""
        if self._tray_icon is not None:
            self._tray_icon.stop()
            self._tray_icon = None
        # Schedule on main thread
        self.after(0, self._restore_window)

    def _restore_window(self):
        self.deiconify()
        self.state("normal")
        self.update_idletasks()
        self.lift()
        self.attributes("-topmost", True)
        self.after(150, lambda: self.attributes("-topmost", self.is_topmost))
        self.focus_force()

    def _poll_single_instance_signal(self):
        """Restore the running instance when a duplicate launch requests it."""
        # Drain foreign-thread quit requests first: _quit_app from the tray
        # thread cannot reach the Tk loop through after() (the override
        # drops exiting-state deliveries by design), so this always-running
        # main-thread tick is the marshal point for the shutdown. Clear the
        # flag first: the drain must be single-shot even if a stray armed
        # tick fires again after shutdown.
        if self._quit_requested:
            self._quit_requested = False
            self._do_shutdown()
            return
        if self._exiting:
            return
        try:
            if (
                self._single_instance_guard
                and self._single_instance_guard.consume_activation_request()
            ):
                self._activate_from_second_launch()
        finally:
            if not self._exiting and self.winfo_exists():
                self.after(200, self._poll_single_instance_signal)

    def _activate_from_second_launch(self):
        """Bring the main window back to the foreground and flash the taskbar icon."""
        if self._tray_icon is not None:
            self._tray_icon.stop()
            self._tray_icon = None
        self._restore_window()
        self.after(120, self._flash_taskbar_icon_twice)

    def _flash_taskbar_icon_twice(self):
        """Flash the window caption/taskbar icon twice on Windows."""
        if sys.platform != "win32":
            return

        class FLASHWINFO(ctypes.Structure):
            _fields_ = [
                ("cbSize", ctypes.c_uint),
                ("hwnd", ctypes.c_void_p),
                ("dwFlags", ctypes.c_uint),
                ("uCount", ctypes.c_uint),
                ("dwTimeout", ctypes.c_uint),
            ]

        FLASHW_CAPTION = 0x00000001
        FLASHW_TRAY = 0x00000002

        flash_info = FLASHWINFO(
            cbSize=ctypes.sizeof(FLASHWINFO),
            hwnd=self.winfo_id(),
            dwFlags=FLASHW_CAPTION | FLASHW_TRAY,
            uCount=2,
            dwTimeout=0,
        )
        try:
            ctypes.windll.user32.FlashWindowEx(ctypes.byref(flash_info))
        except Exception:
            pass

    def _quit_app(self, icon=None, item=None):
        """Fully exit the application."""
        if self._exiting:
            return

        # Tray-menu callback runs on the pystray thread and must not touch
        # Tk: the after() override drops deliveries once _exiting is set —
        # and the shutdown itself used to be scheduled through it after
        # setting that very flag, so the request was silently dropped and
        # the app survived as a hidden zombie (tray gone, process alive).
        # Set the flag FIRST (before _exiting) so the single-instance
        # poller's re-arm can never race past it, and let the poller run
        # the shutdown on the main thread.
        foreign_thread = threading.current_thread() is not threading.main_thread()
        if foreign_thread:
            self._quit_requested = True
        self._exiting = True

        if foreign_thread:
            # Stop the tray icon from this thread — icon.stop() is the one
            # pystray entry point designed for the icon's own thread.
            if self._tray_icon is not None:
                try:
                    self._tray_icon.stop()
                except Exception:
                    pass
                self._tray_icon = None
            return

        self._do_shutdown()

    def _do_shutdown(self):
        """Perform shutdown cleanup. Must run on the main Tk thread."""
        # 1. Stop all periodic timers FIRST so they cannot re-arm during
        # the join below and submit new work into a draining runner.
        if hasattr(self, "tab_dashboard") and self.tab_dashboard is not None:
            self.tab_dashboard._stop_polling()
        # Cancel the background GPU re-probe timer (scenario A).
        if hasattr(self, "_stop_gpu_reprobe"):
            self._stop_gpu_reprobe()

        if hasattr(self, "tab_vfcurve") and self.tab_vfcurve is not None:
            if hasattr(self.tab_vfcurve, "_stop_auto_refresh"):
                self.tab_vfcurve._stop_auto_refresh()
            if hasattr(self.tab_vfcurve, "cleanup"):
                self.tab_vfcurve.cleanup()

        # Cancel the post-native-action refresh chain BEFORE joining workers:
        # a vfcurve-refresh worker inflight when the curve tab was active can
        # take seconds (VFP RM escape + GCOFF wake+retry, serialized on the
        # pynvoc InventoryCache mutex with the dash-poll worker). Its
        # after(0,...) completion re-arms this chain; cancel it now.
        if getattr(self, "_refresh_chain_after_id", None) is not None:
            try:
                self.after_cancel(self._refresh_chain_after_id)
            except Exception:
                pass
            self._refresh_chain_after_id = None

        # 2. Stop tray icon (no-op if already stopped from tray thread)
        if self._tray_icon is not None:
            self._tray_icon.stop()
            self._tray_icon = None
        if self._tray_keepalive_id is not None:
            self.after_cancel(self._tray_keepalive_id)
            self._tray_keepalive_id = None

        # 3. Shut down workers. Use wait=False: GuiTaskRunner workers are
        # daemon threads, so an inflight NVAPI call (which can block seconds
        # on a GCOFF mobile dGPU, holding the InventoryCache mutex) won't
        # deadlock the main thread in a join — the process reaps the daemons
        # on exit. cancel_futures drops anything still queued. The
        # _cleaned_up guard in vfcurve._refresh_curve/_on_query_done stops
        # the curve refresh chain from re-submitting after cleanup.
        self.runner.shutdown()
        self.backend.shutdown()
        self.tasks.shutdown(wait=False, cancel_futures=True)
        self._flush_cli_output()
        self.config.close()

        # 4. Destroy window synchronously
        self.destroy()
