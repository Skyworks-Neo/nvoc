"""Native ``pynvoc`` GUI backend.

Short direct GUI operations use this adapter. The auto-optimize workflow stays
on the CLI runner so it can keep streamed output and cancellation semantics.
"""

from __future__ import annotations

import importlib
import json
import os
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from typing import TYPE_CHECKING, Any, Callable, List, Optional, Tuple

from src.backend.base import FanSettings

if TYPE_CHECKING:
    from src.app import App


OutputCallback = Callable[[str, str], None]
FinishCallback = Callable[[int], None]
ActionCallback = Callable[[Any], str | None]

NVAPI_PATH_ENV = "NVOC_NVAPI_PATH"
NVML_PATH_ENV = "NVOC_NVML_PATH"


def apply_native_paths(
    nvapi_path: str | None = None,
    nvml_path: str | None = None,
    *,
    override: bool = True,
    warn: Callable[[str], None] | None = None,
) -> None:
    """Seed the NVOC_* library path overrides before the first pynvoc call.

    与 CLI --nvapi-path/--nvml-path 同一机制：写 env，nvoc-core 在首次 GPU
    调用时读取（Windows=SetDllDirectoryW / NVML lib_path；Linux=SONAME 预加载
    / 按路径 dlopen）。优先走 pynvoc.configure_library_paths（带"太迟"校验），
    旧 pynvoc 缺该函数时回落直接写 os.environ——机制等价。成功后镜像回
    os.environ，保证后续 override=False 的配置键应用能看到已生效的值。

    override=True（命令行参数）无条件写入；override=False（配置键）只在对应
    env 尚未设置时生效，得到 参数 > 预设 env > 配置键 的优先级。空串视为未
    提供；"太迟"（库已加载）时经 warn 告知而不崩启动。
    """
    pending: dict[str, str] = {}
    for env, value in ((NVAPI_PATH_ENV, nvapi_path), (NVML_PATH_ENV, nvml_path)):
        value = (value or "").strip()
        if not value:
            continue
        if not override and os.environ.get(env, "").strip():
            continue
        pending[env] = value
    if not pending:
        return

    def _warn(message: str) -> None:
        if warn is not None:
            warn(message)
        else:
            print(message, file=sys.stderr)

    try:
        native = importlib.import_module("pynvoc")
    except Exception:
        native = None
    if native is not None and hasattr(native, "configure_library_paths"):
        try:
            native.configure_library_paths(
                nvapi_path=pending.get(NVAPI_PATH_ENV),
                nvml_path=pending.get(NVML_PATH_ENV),
            )
        except RuntimeError as exc:
            _warn(f"warning: native library path override ignored: {exc}")
            return
    # API 成功时 Rust set_var 已写进程 env；这里镜像进 os.environ（旧 pynvoc
    # 走 API 缺失路径时这一步就是唯一写入），保证后续 override=False 的
    # 优先级判断能看到已生效的值。
    for env, value in pending.items():
        os.environ[env] = value


class _SerializedNative:
    """One-lock proxy over the pynvoc module.

    NVAPI is thread-safe by contract, but the private ClockClient RM escapes
    are not serialized against each other on every driver branch: the
    GRID/vGPU stack can wedge RM when two escapes overlap (live: T10 ERR! at
    GUI startup, where the 8-worker runner overlapped info/get/status with the
    tab-prebuild read waves). The CLI and TUI call one native function at a
    time; funnel the GUI's calls through one RLock to get the same ordering.
    """

    def __init__(self, native: Any, lock: threading.RLock) -> None:
        self._native = native
        self._lock = lock

    def __getattr__(self, name: str) -> Any:
        attr = getattr(self._native, name)
        if name.startswith("_") or not callable(attr):
            return attr

        def _locked(*args: Any, **kwargs: Any) -> Any:
            with self._lock:
                return attr(*args, **kwargs)

        return _locked


class NativeBackend:
    def __init__(self, app: "App") -> None:
        self.app = app
        self._native: Any | None = None
        self._lock = threading.Lock()
        self._native_lock = threading.RLock()
        self._action_running = False
        self._fallback_executor: ThreadPoolExecutor | None = None

    def _pynvoc(self) -> Any:
        if self._native is None:
            self._native = importlib.import_module("pynvoc")
        if not isinstance(self._native, _SerializedNative):
            self._native = _SerializedNative(self._native, self._native_lock)
        return self._native

    def list_gpus(self) -> tuple[int, str, list[dict[str, Any]]]:
        try:
            items = self._pynvoc().discover_gpus("both")
        except Exception as exc:
            return -1, f"pynvoc GPU discovery failed: {exc}", []
        gpus = [item for item in items if isinstance(item, dict)]
        return 0, f"Detected {len(gpus)} GPU(s) via pynvoc.", gpus

    def _force_wake(self, gpu: str) -> bool:
        """Native GC6 wake (force_gc6_exit) via pynvoc.

        Mobile dGPUs drop to GCOFF after a few idle seconds; NVAPI reads then
        fail and get misreported as 'unsupported' (mobile controls, P-States,
        missing live-point data). Best-effort: core's GpuType gate skips
        desktop/server parts (returns True without issuing the escape — the
        T10 GRID stack must never see ForceGC6Exit).
        """
        try:
            wake = getattr(self._pynvoc(), "force_wake", None)
            return bool(wake(gpu)) if callable(wake) else False
        except Exception:
            return False

    def force_wake(self, gpu: str) -> bool:
        """Public alias for the GC6 wake (used by the GUI re-probe path)."""
        return self._force_wake(gpu)

    def run_query(
        self, gpu: str, command_name: str, allow_wake: bool = True
    ) -> tuple[int, str, dict[str, Any]]:
        retcode, output, parsed = self._run_query_once(gpu, command_name)
        if retcode != 0 and allow_wake:
            # A failed read on a mobile GPU is often just GCOFF (idle dGPU
            # powered down) — wake it, give the D0 transition a moment, and
            # retry once before giving up. Monitoring polls pass
            # allow_wake=False so they never block GC6 sleep.
            self._force_wake(gpu)
            time.sleep(0.3)
            retcode, output, parsed = self._run_query_once(gpu, command_name)
        return retcode, output, parsed

    def _run_query_once(
        self, gpu: str, command_name: str
    ) -> tuple[int, str, dict[str, Any]]:
        try:
            native = self._pynvoc()
            if command_name == "info":
                parsed = native.query_info(gpu, "both")
            elif command_name == "status":
                parsed = native.query_status(gpu, "both")
            elif command_name == "get":
                parsed = native.query_settings(gpu, "both")
            else:
                return -1, f"Unsupported native query: {command_name}", {}
            if not isinstance(parsed, dict):
                return -1, f"pynvoc {command_name} query returned non-dict data.", {}
            return 0, self._query_output(command_name, gpu, parsed), parsed
        except Exception as exc:
            return -1, f"pynvoc {command_name} query failed: {exc}", {}

    def query_public_vftable(self, gpu: str, domain: str = "graphics") -> list[dict]:
        try:
            return self._pynvoc().query_public_vftable(gpu, domain, True)
        except Exception:
            self._force_wake(gpu)
            return self._pynvoc().query_public_vftable(gpu, domain, True)

    def query_private_vftable(self, gpu: str) -> dict | None:
        """Read the private ClockClient V/F-POINTS table (segments + points).

        Returns ``None`` when the private family is absent (the open VFP
        interface is the only source for that GPU). Best-effort wake like the
        public read.
        """
        try:
            return self._pynvoc().query_private_vftable(gpu)
        except Exception:
            self._force_wake(gpu)
            try:
                return self._pynvoc().query_private_vftable(gpu)
            except Exception:
                return None

    def query_private_freq_domain_status(
        self, gpu: str, domain_bit: int
    ) -> dict | None:
        """Direct physical clock for one domain (green-curve MEASURE 0x527FC458).

        Returns ``{"domain_bit", "freq_khz"}`` (``freq_khz == 0`` ⇒ driver
        refused / not measurable — caller should not draw a live point), or
        ``{"supported": false}`` when the family is absent, or ``None`` on a
        transient error. Preferred over the counter-based read for XBAR/MSD
        live-point polling: one call, no 50 ms sleep.
        """
        try:
            result = self._pynvoc().query_private_freq_domain_status(
                gpu, int(domain_bit)
            )
        except Exception:
            self._force_wake(gpu)
            try:
                result = self._pynvoc().query_private_freq_domain_status(
                    gpu, int(domain_bit)
                )
            except Exception:
                return None

        # Direct-family fallback: some kernels don't implement the
        # green-curve escape (live P100/TCC 582.41 → supported=false).
        # Retry once through the counter-based two-sample MEASURE — same
        # domain bit, same HBM MEM decode, ~50 ms sleep (fine at the 1 Hz
        # crosshair cadence, unlike the dashboard poll loop).
        if isinstance(result, dict) and result.get("supported") is False:
            try:
                r = self._pynvoc().query_clk_domain_freq(gpu, int(domain_bit))
                if isinstance(r, dict) and r.get("freq_mhz"):
                    return {
                        "domain_bit": int(domain_bit),
                        "freq_khz": int(r["freq_mhz"] * 1000),
                        "counter_fallback": True,
                    }
            except Exception:
                return None
        return result

    def query_private_freq_domain_info(self, gpu: str) -> dict | None:
        """Private ClockClient ClkDomains GetControl (controllable mask + per-
        domain WRITE records). Used by the GUI overclock tab to decide which
        fabric/uncore domains (Sys bit3 / Msd bit5 / Host bit9) the driver
        exposes, and to read bit3's current offset for the Sys RMW write."""
        try:
            return self._pynvoc().query_private_freq_domain_info(gpu)
        except Exception:
            self._force_wake(gpu)
            try:
                return self._pynvoc().query_private_freq_domain_info(gpu)
            except Exception:
                return None

    def query_volt_rails(self, gpu: str) -> dict | None:
        """Private VoltRails family (rail mask + P0 voltage bounds).

        Returns the pynvoc ``query_volt_rails`` dict (with a ``p0`` sub-dict
        of floor/ceiling/effective walls) or ``None`` on a transient error.
        Best-effort wake like the other private reads. Used by the VF Curve
        tab's P0 boundary lines and the wall-drag apply path.
        """
        try:
            return self._pynvoc().query_volt_rails(gpu)
        except Exception:
            self._force_wake(gpu)
            try:
                return self._pynvoc().query_volt_rails(gpu)
            except Exception:
                return None

    def query_vbios_vf_curve(self, gpu: str) -> dict | None:
        """vBIOS GPU Boost 2.0 ladder (Maxwell/Kepler read-only VF curve).

        Returns the pynvoc ``query_vbios_vf_curve`` dict ({available,
        curve_start_index, curve_end_index, points, pstate_marks}) or
        ``None`` on a transient error; ``{available: False}`` on
        generations without the ladder table. Best-effort wake like the
        other private reads.
        """
        try:
            return self._pynvoc().query_vbios_vf_curve(gpu)
        except Exception:
            self._force_wake(gpu)
            try:
                return self._pynvoc().query_vbios_vf_curve(gpu)
            except Exception:
                return None

    def query_fan_info(self, gpu: str) -> dict | None:
        """NVML fan info (count / min / max / current percent).

        Returns the pynvoc ``query_fan_info`` dict or ``None`` when NVML
        can't answer. On legacy GPUs (≤ Kepler) this is the authoritative
        fan source: the private NVAPI cooler family reports zero coolers
        there, while NVML's v1 ``nvmlDeviceGetFanSpeed`` answers (count=1,
        current percent live; min/max are v2-only and None).
        """
        try:
            return self._pynvoc().query_fan_info(gpu)
        except Exception:
            return None

    def query_cooler_info(self, gpu: str) -> dict | None:
        """NVAPI cooler-family info (private FanCoolerGetInfo).

        Returns the pynvoc ``query_cooler_info`` dict (``count`` +
        per-cooler entries) or ``None`` when NVAPI can't answer. Paired
        with ``query_fan_info`` for the fan-policy legacy verdict:
        NVML fans ≥1 with an EMPTY NVAPI cooler family is the ≤Kepler
        signature; modern cards report their coolers through NVAPI too.
        """
        try:
            return self._pynvoc().query_cooler_info(gpu)
        except Exception:
            return None

    def query_mobile_limits(self, gpu: str) -> dict[str, Any]:
        """Fetch the mobile power/thermal control surface (all NVAPI).

        Returns ``{"tgp": dict|None, "dnotifier": dict|None,
        "temp_policies": list, "volt_rail": dict|None,
        "power_limit_w": float|None}``; ``None`` sub-dicts mean the private
        interface isn't exposed by this driver. ``power_limit_w`` is the
        actually-effective power wall (min of requested TGP and the active
        D-Notifier cap — nvidia-smi's PPAB Ceiling "Current" value).
        """
        data = self._query_mobile_limits_once(gpu)
        attempts = 0
        while (
            data["tgp"] is None
            and data["dnotifier"] is None
            and not data["temp_policies"]
            and data.get("volt_rail") is None
            and data.get("power_limit_w") is None
            and attempts < 3
        ):
            # All three failed at once is the GCOFF signature, not three
            # coincidental 'unsupported' verdicts. The wake call returns
            # before the dGPU actually reaches D0, so allow a few
            # wake->settle->retry rounds before concluding 'unsupported'.
            self._force_wake(gpu)
            time.sleep(0.4)
            data = self._query_mobile_limits_once(gpu)
            attempts += 1
        return data

    def _query_mobile_limits_once(self, gpu: str) -> dict[str, Any]:
        native = self._pynvoc()
        # All five sub-queries are independent NVAPI reads and pynvoc runs
        # them lock-free against the Arc'd inventory snapshot — fan them out
        # so the mobile control surface loads in ~max(query) instead of the
        # sum (each sweep is 100-500ms on a woken dGPU).
        from concurrent.futures import ThreadPoolExecutor

        def _safe(fn, default):
            try:
                return fn()
            except Exception:
                return default

        with ThreadPoolExecutor(
            max_workers=6, thread_name_prefix="nvoc-mobile"
        ) as pool:
            tgp_f = pool.submit(_safe, lambda: native.query_tgp_watt_range(gpu), None)
            dnotifier_f = pool.submit(_safe, lambda: native.query_dnotifier(gpu), None)
            policies_f = pool.submit(
                _safe, lambda: native.query_target_temp_policies(gpu), []
            )
            # The actually-effective power wall (nvidia-smi's PPAB Ceiling
            # "Current" value): min(requested TGP, active D-Notifier cap),
            # composed in Rust from the private power-policy family. This is
            # what the TGP slider anchors to — the user sees "I set 100W, the
            # wall actually enforcing is 55W".
            ceiling_f = pool.submit(
                _safe, lambda: native.query_power_ceiling(gpu), None
            )
            enforced_f = pool.submit(
                _safe,
                # NVML enforced power limit — fallback for machines where the
                # private power-policy family is unavailable (the PPAB
                # ceiling path above is preferred where it exists).
                lambda: native.query_status(gpu, "both").get("power_limit_w"),
                None,
            )
            # Private VoltRails P0 bounds: VBIOS/VRM voltage ceilings + the
            # currently-effective voltage wall (the limit slider position).
            volt_rail_f = pool.submit(_safe, lambda: native.query_volt_rails(gpu), None)

        tgp = tgp_f.result()
        dnotifier = dnotifier_f.result()
        policies = policies_f.result()
        ceiling = ceiling_f.result()
        enforced_w = enforced_f.result()
        volt_rail = volt_rail_f.result()
        if not isinstance(policies, list):
            policies = []
        if not isinstance(volt_rail, dict):
            volt_rail = None
        power_limit_w = None
        if isinstance(ceiling, dict):
            power_limit_w = ceiling.get("ceiling_watt")
        if power_limit_w is None:
            power_limit_w = enforced_w
        return {
            "tgp": tgp,
            "dnotifier": dnotifier,
            "temp_policies": policies,
            "volt_rail": volt_rail,
            "power_limit_w": power_limit_w,
        }

    def run_action(
        self,
        description: str,
        action: ActionCallback,
        on_output: OutputCallback,
        on_finished: FinishCallback,
    ) -> bool:
        with self._lock:
            already_running = self._action_running
            if not already_running:
                self._action_running = True
        if already_running:
            on_output("Another native action is already running.\n", "error")
            on_finished(-1)
            return False

        def worker() -> None:
            code = -1
            try:
                on_output(f"> native {description}\n", "command")
                output = action(self._pynvoc())
                if output:
                    on_output(
                        output if output.endswith("\n") else f"{output}\n", "info"
                    )
                code = 0
                on_output("Native action completed.\n", "success")
            except Exception as exc:
                on_output(f"{exc}\n", "error")
            finally:
                with self._lock:
                    self._action_running = False
                on_finished(code)

        submit = getattr(self.app, "run_background", None)
        try:
            if callable(submit):
                submit("native-action", worker)
            else:
                if self._fallback_executor is None:
                    self._fallback_executor = ThreadPoolExecutor(
                        max_workers=2, thread_name_prefix="nvoc-gui-native"
                    )
                self._fallback_executor.submit(worker)
        except Exception as exc:
            with self._lock:
                self._action_running = False
            on_output(f"Failed to schedule native action: {exc}\n", "error")
            on_finished(-1)
            return False
        return True

    def shutdown(self) -> None:
        """Release fallback worker threads when NativeBackend is used standalone."""
        if self._fallback_executor is not None:
            self._fallback_executor.shutdown(wait=True, cancel_futures=True)
            self._fallback_executor = None

    def apply_fan_settings(self, settings: FanSettings) -> None:
        gpu = self.app.selected_gpu_target()
        if gpu is None:
            self.app.console.append("[GUI] No GPU selected.\n")
            return

        def apply(native: Any, gpu: str = gpu, settings: FanSettings = settings) -> str:
            native.set_fan(
                gpu, settings.backend, settings.fan_id, settings.policy, settings.level
            )
            return "Successfully applied fan settings."

        self.app.run_native_action("apply fan settings", apply)

    def reset_fan_settings(self, settings: FanSettings) -> None:
        gpu = self.app.selected_gpu_target()
        if gpu is None:
            self.app.console.append("[GUI] No GPU selected.\n")
            return

        def reset(native: Any, gpu: str = gpu, settings: FanSettings = settings) -> str:
            native.set_fan(gpu, settings.backend, settings.fan_id, "auto", 0)
            return "Successfully reset fan settings."

        self.app.run_native_action("reset fan settings", reset)

    # ── Fan-curve editor (ClientFanPolicies table) ─────────────────────

    def query_fan_curve(
        self, gpu: str, on_loaded: Callable[[str, dict | None], None]
    ) -> None:
        """Background-load the fan-curve table; ``on_loaded`` runs on the UI
        thread with ``(gpu, payload-or-None)`` (None = no curve surface —
        legacy driver / mobile EC board, the editor shows N/A)."""

        def query(native: Any, gpu: str = gpu) -> str:
            try:
                data = native.query_fan_curve(gpu)
            except Exception:
                data = None
            self.app.after(0, lambda: on_loaded(gpu, data))
            return "Loaded fan-curve table." if data else "Fan-curve table unavailable."

        self.app.run_native_action("query fan curve", query)

    def query_cooler_max_rpm(
        self, gpu: str, on_loaded: Callable[[str, Optional[int]], None]
    ) -> None:
        """Background-load the cooler family's max-RPM readout (largest
        across coolers) — the RPM↔PWM conversion anchor for the editor."""

        def query(native: Any, gpu: str = gpu) -> str:
            max_rpm: Optional[int] = None
            try:
                data = native.query_cooler_info(gpu)
            except Exception:
                data = None
            if isinstance(data, dict):
                maxes = [
                    c.get("max") for c in data.get("coolers", []) if isinstance(c, dict)
                ]
                rpm_maxes = [m for m in maxes if isinstance(m, int) and m > 0]
                if rpm_maxes:
                    max_rpm = max(rpm_maxes)
            self.app.after(0, lambda: on_loaded(gpu, max_rpm))
            return (
                f"Cooler max RPM: {max_rpm}."
                if max_rpm
                else "Cooler max RPM unavailable."
            )

        self.app.run_native_action("query cooler max rpm", query)

    def set_fan_curve(
        self,
        gpu: str,
        curve_index: int,
        points: List[Tuple[int, int]],
        on_done: Optional[Callable[[], None]] = None,
    ) -> None:
        """Write one curve slot + activate (same-transaction
        TemperatureContinuous switch + best-effort percent-pin release)."""

        def apply(native: Any, gpu: str = gpu) -> str:
            result = native.set_fan_curve(gpu, curve_index, points, True)
            policy = (
                "policy switched to continuous"
                if result.get("policy_switched_to_continuous")
                else "policy switch rejected"
            )
            pin = "pin released" if result.get("pin_released") else "pin clear skipped"
            joined = ", ".join(f"{t}°C:{r}RPM" for t, r in points)
            if on_done is not None:
                self.app.after(0, on_done)
            return (
                f"Successfully set fan curve {curve_index} ({joined}); {policy}, {pin}."
            )

        self.app.run_native_action("set fan curve", apply)

    def reset_fan_curve(
        self, gpu: str, curve_index: int, on_done: Optional[Callable[[], None]] = None
    ) -> None:
        def reset(native: Any, gpu: str = gpu) -> str:
            native.reset_fan_curve(gpu, curve_index)
            if on_done is not None:
                self.app.after(0, on_done)
            return f"Successfully reset fan curve {curve_index} to factory."

        self.app.run_native_action("reset fan curve", reset)

    def set_fanstop_status(self, gpu: str, enable: bool, curve_index: int) -> None:
        def toggle(native: Any, gpu: str = gpu) -> str:
            native.set_fanstop_status(gpu, enable, curve_index)
            return (
                f"Successfully set fan stop {'on' if enable else 'off'} "
                f"for curve {curve_index}."
            )

        self.app.run_native_action("set fan stop", toggle)

    def activate_fan_curve(self) -> None:
        """Apply-Section with policy=curve: activate the curve editor's
        selected slot. The editor's in-memory points win when the editor
        holds a table; otherwise the driver's current points are written
        back (SetFanCurve is RMW anyway) so "activate" is unambiguous."""
        gpu = self.app.selected_gpu_target()
        if gpu is None:
            self.app.console.append("[GUI] No GPU selected.\n")
            return
        state = getattr(self.app, "curve_editor_state", None)
        slot, points = state() if callable(state) else (0, None)

        def activate(
            native: Any,
            gpu: str = gpu,
            slot: int = slot,
            points: List[Tuple[int, int]] | None = points,
        ) -> str:
            pts = points
            if not pts:
                data = None
                try:
                    data = native.query_fan_curve(gpu)
                except Exception:
                    data = None
                curves = data.get("curves", []) if isinstance(data, dict) else []
                pts = [
                    (int(p["temp_c"]), int(p["rpm"]))
                    for c in curves
                    if isinstance(c, dict) and c.get("index") == slot
                    for p in c.get("points", [])
                    if isinstance(p, dict)
                ]
                if len(pts) != 3:
                    return (
                        f"Fan-curve slot {slot} is unreadable on this GPU — "
                        "open the Curve editor and set the table first."
                    )
            native.set_fan_curve(gpu, slot, pts, True)
            joined = ", ".join(f"{t}°C:{r}RPM" for t, r in pts)
            return f"Activated fan curve {slot} ({joined}); policy continuous."

        self.app.run_native_action("activate fan curve", activate)

    @staticmethod
    def _query_output(command_name: str, gpu: str, parsed: dict[str, Any]) -> str:
        body = json.dumps(parsed, indent=2, sort_keys=True, default=str)
        return f"> native {command_name} --gpu={gpu}\n{body}"
