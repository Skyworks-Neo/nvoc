from __future__ import annotations

from pathlib import Path
from types import SimpleNamespace

import pytest
from nvoc_tui.app import NVOCApp, _is_offline_error
from nvoc_tui.controllers import vfcurve
from nvoc_tui.controllers.console import ConsoleController
from nvoc_tui.controllers.dashboard import DashboardController
from nvoc_tui.controllers.header import HeaderController
from nvoc_tui.controllers.overclock import OverclockController
from nvoc_tui.controllers.vfcurve import VFCurveController, plot_marker
from nvoc_tui.models import AppConfig, CurveData, GpuCache, GpuDescriptor


class FakeApp:
    def __init__(self) -> None:
        self.config_data = AppConfig()
        self.cache = GpuCache()
        self.root_dir = Path.cwd()
        self.widgets: dict[str, object] = {}
        self.actions: list[str] = []
        self.action_outputs: list[str | None] = []
        self.query_calls: list[tuple] = []
        self.logs: list[str] = []
        self.native = FakeNative()
        self.native_service = SimpleNamespace(
            action_state=SimpleNamespace(running=False)
        )
        self.classes: set[str] = set()
        self.gpus = []
        self.refreshes = 0
        self.reprobe_starts = 0
        self.reprobe_stops = 0
        self.timers: list[FakeTimer] = []
        self.dashboard_focuses = 0
        self.full_refreshes = 0

    def query_one(self, selector: str, _widget_type=None):
        return self.widgets[selector]

    def has_class(self, class_name: str) -> bool:
        return class_name in self.classes

    def set_class(self, condition: bool, class_name: str) -> None:
        if condition:
            self.classes.add(class_name)
        else:
            self.classes.discard(class_name)

    def gpu_args(self) -> list[str]:
        return ["--gpu=0"]

    def save_config(self) -> None:
        pass

    def selected_gpu_target(self) -> str:
        return "0x0000"

    def selected_gpu_idx(self) -> int:
        return 0

    def current_gpu(self):
        return SimpleNamespace(uuid=None)

    def call_from_thread(self, callback, *args) -> None:
        callback(*args)

    def call_after_refresh(self, callback, *args) -> None:
        callback(*args)

    def run_native_action(self, description: str, action) -> None:
        self.actions.append(description)
        output = action(self.native)
        self.action_outputs.append(output)
        if output:
            self.write_log(output)

    def run_action_chain(self, commands) -> None:
        for description, action in commands:
            self.actions.append(description)
            output = action(self.native)
            self.action_outputs.append(output)
            if output:
                self.write_log(output)

    def run_query(
        self,
        command_name: str,
        callback,
        *,
        log_output: bool = True,
        allow_wake: bool = True,
    ) -> None:
        self.query_calls.append((
            command_name,
            callback,
            {"log_output": log_output, "allow_wake": allow_wake},
        ))

    def write_log(self, text: str) -> None:
        self.logs.append(text)

    def set_interval(self, interval: float, callback, *, pause: bool = False):
        timer = FakeTimer(interval, callback, pause)
        self.timers.append(timer)
        return timer

    def refresh_gpu_list(self) -> None:
        self.refreshes += 1

    def start_gpu_reprobe(self) -> None:
        self.reprobe_starts += 1

    def _stop_gpu_reprobe(self) -> None:
        self.reprobe_stops += 1

    def focus_dashboard_tab_switcher(self) -> None:
        self.dashboard_focuses += 1

    def refresh_all_state(self) -> None:
        self.full_refreshes += 1


class FakeTimer:
    def __init__(self, interval: float, callback, pause: bool = False) -> None:
        self.interval = interval
        self.callback = callback
        self.paused = pause
        self.stopped = False

    def stop(self) -> None:
        self.stopped = True

    def pause(self) -> None:
        self.paused = True

    def resume(self) -> None:
        self.paused = False


class FakePanel:
    def __init__(self, classes: set[str] | None = None) -> None:
        self.classes = classes or set()

    def has_class(self, class_name: str) -> bool:
        return class_name in self.classes

    def add_class(self, class_name: str) -> None:
        self.classes.add(class_name)

    def remove_class(self, class_name: str) -> None:
        self.classes.discard(class_name)


# The fabric_relations block a table that attaches nothing emits
# (Turing/Pascal): a KNOWN relation with no edge, the default answer of
# FakeNative.query_private_vftable below.
_EMPTY_RELATION = {
    "fabric_relations": {
        "source": "vftable-ext",
        "table_available": True,
        "roster": [],
        "edges": [],
    }
}


class FakeNative:
    def __init__(self) -> None:
        self.calls: list[tuple] = []
        self.raise_on_set_clock: Exception | None = None
        self.raise_on_set_vfp_point_private: Exception | None = None
        # Raised by the mem-range nvapi pstate lock when set (pre-Kepler
        # part: the NVML pstate query is Not Supported).
        self.raise_on_set_nvapi_pstate_lock: Exception | None = None
        self.direct_freq_khz: int = 0
        # What the mem-range pstate setters return (pynvoc: None on a clean
        # apply, else the overlap warning string).
        self.pstate_lock_warning: str | None = None

    def query_public_vftable(self, gpu, domain, infer_missing_default):
        self.calls.append((
            "query_public_vftable",
            gpu,
            domain,
            infer_missing_default,
        ))
        return [
            {
                "index": 7,
                "voltage_uv": 800000,
                "frequency_khz": 1800000,
                "delta_khz": 15000,
                "default_frequency_khz": 1785000,
            }
        ]

    def query_private_vftable(self, gpu):
        self.calls.append(("query_private_vftable", gpu))
        # Test-settable. The default is a relation that IS known and declares
        # no edge (Turing/Pascal): the fabric rows write raw, which is
        # what most of these tests pin. ``vftable_payload = None`` models an
        # older pynvoc / a failed read — the relation stays UNKNOWN and the
        # rows refuse — and ``_vftable_payload(...)`` opts into edges.
        return getattr(self, "vftable_payload", _EMPTY_RELATION)

    def query_private_freq_domain_status(self, gpu, domain_bit):
        self.calls.append(("query_private_freq_domain_status", gpu, domain_bit))
        return {"domain_bit": domain_bit, "freq_khz": self.direct_freq_khz}

    def query_volt_rails(self, gpu):
        self.calls.append(("query_volt_rails", gpu))
        return getattr(self, "volt_rails_payload", None)

    def set_vfp_point_private(self, gpu, bank, index, delta_khz, freq_mode):
        self.calls.append((
            "set_vfp_point_private",
            gpu,
            bank,
            index,
            delta_khz,
            freq_mode,
        ))
        if self.raise_on_set_vfp_point_private is not None:
            raise self.raise_on_set_vfp_point_private
        return {"applied": True}

    def set_vfp_range_per_point_private(self, gpu, bank, start, end, deltas):
        self.calls.append((
            "set_vfp_range_per_point_private",
            gpu,
            bank,
            start,
            end,
            list(deltas),
        ))
        return {"applied": True}

    def query_fan_curve(self, gpu):
        self.calls.append(("query_fan_curve", gpu))
        return getattr(self, "fan_curve_payload", None)

    def set_fan_curve(self, gpu, curve_index, points, activate=True, fan_id=None):
        self.calls.append((
            "set_fan_curve",
            gpu,
            curve_index,
            list(points),
            activate,
            fan_id,
        ))
        if getattr(self, "raise_on_set_fan_curve", None) is not None:
            raise self.raise_on_set_fan_curve
        return {
            "applied": True,
            "curve": curve_index,
            "policy_switched_to_continuous": True,
            "pin_released": True,
        }

    def reset_fan_curve(self, gpu, curve_index):
        self.calls.append(("reset_fan_curve", gpu, curve_index))
        return {"applied": True, "curve": curve_index, "reset": True}

    def set_fanstop_status(self, gpu, enable, curve_index=None):
        self.calls.append(("set_fanstop_status", gpu, enable, curve_index))
        return {"applied": True}

    def clk_vf_delta_for_target_mhz(self, def_mhz, delta_mhz, class_name):
        # Mirrors the call semantics used by the GUI/TUI raw-converted path:
        # the 3rd argument is the desired MHz offset (not an absolute
        # target); the raw f-offset scales it 10×.
        self.calls.append((
            "clk_vf_delta_for_target_mhz",
            def_mhz,
            delta_mhz,
            class_name,
        ))
        return {"delta": int(delta_mhz * 10)}

    def set_power_limit(self, gpu, backend, value):
        self.calls.append(("set_power_limit", gpu, backend, value))

    def set_thermal_limit(self, gpu, value):
        self.calls.append(("set_thermal_limit", gpu, value))

    def set_voltage_boost(self, gpu, value):
        self.calls.append(("set_voltage_boost", gpu, value))

    def set_legacy_voltage_delta(self, gpu, delta_uv, pstate):
        self.calls.append(("set_legacy_voltage_delta", gpu, delta_uv, pstate))

    def set_clk_domain_offset(self, gpu, domain_bit, offset_khz, flags, unknown):
        self.calls.append((
            "set_clk_domain_offset",
            gpu,
            domain_bit,
            offset_khz,
            flags,
            unknown,
        ))
        return {"applied": True, "applied_mHz": offset_khz / 1000.0}

    def query_private_freq_domain_info(self, gpu):
        self.calls.append(("query_private_freq_domain_info", gpu))
        # Test-settable full payload (volt-plane anchor reads).
        payload = getattr(self, "freq_domain_info_payload", None)
        if payload is not None:
            return payload
        # controllable mask 0x3FF (bits 0-9 incl. bit3 SYS, bit5 MSD, bit9 HOST);
        # bit3 slot-0 current offset (kHz) for the Sys/Xbar-cancel RMW baseline.
        return {
            "controllable_mask": "0x000003FF",
            "entries": [
                {"bit": 3, "values_kHz": [getattr(self, "bit3_current_khz", 0)]},
            ],
        }

    def set_volt_rail_target(self, gpu, rail_bit, target_mv, unknown):
        self.calls.append(("set_volt_rail_target", gpu, rail_bit, target_mv, unknown))
        return {"applied": True, "effective_wall_uV": int(target_mv * 1000)}

    def set_ppab_status(self, gpu, enabled):
        self.calls.append(("set_ppab_status", gpu, enabled))

    def set_dnotifier(self, gpu, level):
        self.calls.append(("set_dnotifier", gpu, level))

    def set_tgp_watt(self, gpu, watts, policy_index):
        self.calls.append(("set_tgp_watt", gpu, watts, policy_index))

    def set_target_temp(self, gpu, celsius, policy_index):
        self.calls.append(("set_target_temp", gpu, celsius, policy_index))

    def set_fan(self, gpu, backend, fan_id, policy, level):
        self.calls.append(("set_fan", gpu, backend, fan_id, policy, level))

    def set_clock_offset(self, gpu, backend, domain, offset, pstate):
        self.calls.append(("set_clock_offset", gpu, backend, domain, offset, pstate))
        if self.raise_on_set_clock is not None:
            raise self.raise_on_set_clock

    def set_nvml_pstate_lock(self, gpu, pstart, pend):
        self.calls.append(("set_nvml_pstate_lock", gpu, pstart, pend))
        return self.pstate_lock_warning

    def set_nvapi_pstate_lock(self, gpu, pstart, pend):
        self.calls.append(("set_nvapi_pstate_lock", gpu, pstart, pend))
        if self.raise_on_set_nvapi_pstate_lock is not None:
            raise self.raise_on_set_nvapi_pstate_lock
        return self.pstate_lock_warning

    def set_pstate_native_lock(self, gpu, pstate):
        self.calls.append(("set_pstate_native_lock", gpu, pstate))

    def reset_pstate_native_lock(self, gpu):
        self.calls.append(("reset_pstate_native_lock", gpu))

    def reset_locked_clocks(self, gpu, backend, domain):
        self.calls.append(("reset_locked_clocks", gpu, backend, domain))

    def reset_vfp_frequency_lock(self, gpu, domain):
        self.calls.append(("reset_vfp_frequency_lock", gpu, domain))

    def set_vfp_voltage_lock(self, gpu, point, voltage_uv, immediate):
        self.calls.append(("set_vfp_voltage_lock", gpu, point, voltage_uv, immediate))

    def reset_vfp_deltas(self, gpu, domain):
        self.calls.append(("reset_vfp_deltas", gpu, domain))

    def reset_vfp_lock(self, gpu):
        self.calls.append(("reset_vfp_lock", gpu))

    def set_vfp_range_delta(self, gpu, start, end, delta):
        self.calls.append(("set_vfp_range_delta", gpu, start, end, delta))


def test_dashboard_tick_suppresses_status_json_output() -> None:
    app = FakeApp()

    DashboardController(app).tick()

    assert len(app.query_calls) == 1
    command_name, callback, kwargs = app.query_calls[0]
    assert command_name == "status"
    assert callback.__name__ == "on_status_loaded"
    assert kwargs["log_output"] is False
    assert kwargs["allow_wake"] is True  # first sample may wake the GPU


def test_offline_error_classification_excludes_unsupported_features() -> None:
    assert _is_offline_error("NvAPI: API_NOT_INITIALIZED")
    assert DashboardController._looks_like_offline_error("GPU is lost")
    assert not _is_offline_error("NVAPI_NOT_SUPPORTED")
    assert not DashboardController._looks_like_offline_error("function not supported")


def test_dashboard_enters_backoff_after_three_offline_failures() -> None:
    app = FakeApp()
    controller = DashboardController(app)
    controller.set_poll_timer(1.0)

    for _ in range(3):
        controller.on_status_loaded(-1, "API_NOT_INITIALIZED", {})

    assert controller._in_offline_backoff is True
    assert controller._effective_interval() == 5.0
    assert app.refreshes == 1
    assert app.logs == [
        "dGPU probably offline — polling paused, re-probing for the GPU to come back."
    ]
    assert app.timers[-1].interval == 5.0


def test_dashboard_backoff_tick_reprobes_instead_of_querying() -> None:
    app = FakeApp()
    controller = DashboardController(app)
    controller._in_offline_backoff = True

    controller.tick()

    assert app.refreshes == 1
    assert app.query_calls == []


def test_dashboard_success_restores_user_poll_interval() -> None:
    app = FakeApp()
    app.widgets["#metrics"] = SimpleNamespace(update=lambda _value: None)
    controller = DashboardController(app)
    controller._user_interval = 2.5
    controller._in_offline_backoff = True
    controller._consecutive_offline = 4
    controller._offline_hint_logged = True

    controller.on_status_loaded(0, "", {})

    assert controller._in_offline_backoff is False
    assert controller._consecutive_offline == 0
    assert app.logs == ["dGPU back online — resuming polling."]
    assert app.timers[-1].interval == 2.5


def test_header_reprobes_empty_gpu_list_and_stops_after_gpu_returns() -> None:
    app = FakeApp()
    select = SimpleNamespace(options=[], value=None)
    select.set_options = lambda options: setattr(select, "options", options)
    app.widgets["#gpu-select"] = select
    controller = HeaderController(app)

    controller.on_gpu_list_loaded(-1, "API_NOT_INITIALIZED", [])

    assert app.logs == []
    assert app.reprobe_starts == 1
    assert select.value == "-1"

    controller.on_gpu_list_loaded(
        0, "", [GpuDescriptor(index=2, name="RTX", gpu_id_hex="0x2")]
    )

    assert app.reprobe_stops == 1
    assert select.options == [("GPU 2: RTX [0x2]", "2")]
    assert select.value == "2"
    assert app.dashboard_focuses == 1
    assert app.full_refreshes == 1


def test_console_write_log_collapses_identical_runs() -> None:
    # A per-second poll logging the same expected condition forever (e.g.
    # "GPU N has no NvAPI backend" on a chip without one) shows once; the
    # repeat count flushes as a one-line summary on the next distinct line.
    written: list[str] = []

    class _Log:
        def write_line(self, line: str) -> None:
            written.append(line)

        def scroll_end(self) -> None:
            pass

    log = _Log()
    app = FakeApp()
    app.widgets = {"#output-log": log}
    app.query_one = lambda selector, expect=None: log

    controller = ConsoleController(app)
    for _ in range(5):
        controller.write_log("pynvoc query failed: GPU 256 has no NvAPI backend\n")

    assert written == ["pynvoc query failed: GPU 256 has no NvAPI backend"]

    controller.write_log("different message\n")

    assert written[-1] == "(previous line repeated 4×)"


def test_console_maximize_toggle_updates_app_class_and_label() -> None:
    app = FakeApp()
    log = SimpleNamespace(focused=False)
    log.focus = lambda: setattr(log, "focused", True)
    app.widgets = {
        "#log-panel": FakePanel(),
        "#toggle-log": SimpleNamespace(label="Hide (^t)"),
        "#maximize-log": SimpleNamespace(label="Max (^x)"),
        "#output-log": log,
    }

    controller = ConsoleController(app)

    controller.toggle_output_maximized()

    assert app.has_class("output-maximized") is True
    assert app.widgets["#maximize-log"].label == "Restore (^x)"
    assert log.focused is True

    controller.toggle_output_maximized()

    assert app.has_class("output-maximized") is False
    assert app.widgets["#maximize-log"].label == "Max (^x)"


def test_console_maximize_from_hidden_shows_and_persists_output() -> None:
    app = FakeApp()
    panel = FakePanel(classes={"hidden"})
    app.widgets = {
        "#log-panel": panel,
        "#toggle-log": SimpleNamespace(label="Show (^t)"),
        "#maximize-log": SimpleNamespace(label="Max (^x)"),
        "#output-log": SimpleNamespace(focus=lambda: None),
    }

    ConsoleController(app).toggle_output_maximized()

    assert panel.has_class("hidden") is False
    assert app.widgets["#toggle-log"].label == "Hide (^t)"
    assert app.config_data.ui.log_expanded is True
    assert app.has_class("output-maximized") is True


def test_console_hide_from_maximized_clears_maximized_state() -> None:
    app = FakeApp()
    app.classes.add("output-maximized")
    panel = FakePanel()
    app.widgets = {
        "#log-panel": panel,
        "#toggle-log": SimpleNamespace(label="Hide (^t)"),
        "#maximize-log": SimpleNamespace(label="Restore (^x)"),
    }

    ConsoleController(app).toggle_output()

    assert panel.has_class("hidden") is True
    assert app.has_class("output-maximized") is False
    assert app.widgets["#maximize-log"].label == "Max (^x)"
    assert app.config_data.ui.log_expanded is False


def test_app_binds_ctrl_x_to_output_maximize_toggle() -> None:
    assert any(
        binding.key == "ctrl+x" and binding.action == "toggle_output_maximized"
        for binding in NVOCApp.BINDINGS
        if hasattr(binding, "key")
    )


def test_overclock_apply_limits_for_nvapi_calls_native_apis() -> None:
    app = FakeApp()
    app.widgets = {
        "#power-api": SimpleNamespace(value="nvapi"),
        "#power-limit": SimpleNamespace(value="110"),
        "#thermal-limit": SimpleNamespace(value="88"),
        "#voltage-boost": SimpleNamespace(value="25"),
    }

    assert OverclockController(app).handle_button("limits-apply") is True

    assert app.actions == ["apply limits"]
    assert app.action_outputs == ["Successfully applied nvapi limits."]
    assert app.logs == ["Successfully applied nvapi limits."]
    assert app.native.calls == [
        ("set_power_limit", "0x0000", "nvapi", 110),
        ("set_thermal_limit", "0x0000", 88),
        ("set_voltage_boost", "0x0000", 25),
    ]


def test_overclock_apply_ignores_pstate_fields() -> None:
    app = FakeApp()
    app.cache.settings["supported_pstates"] = ["P0", "P2"]
    app.widgets = {
        "#oc-api": SimpleNamespace(value="nvapi"),
        "#core-offset": SimpleNamespace(value="100"),
        "#mem-offset": SimpleNamespace(value="200"),
        "#pstate-start": SimpleNamespace(value="P5"),
        "#pstate-end": SimpleNamespace(value="P2"),
    }

    assert OverclockController(app).handle_button("oc-apply") is True

    assert app.actions == ["apply overclock"]
    assert "Successfully applied core offset 100 MHz." in app.action_outputs[0]
    assert "Successfully applied memory offset 200 MHz." in app.action_outputs[0]
    assert app.native.calls == [
        ("set_clock_offset", "0x0000", "nvapi", "core", 100, "P0"),
        ("set_clock_offset", "0x0000", "nvapi", "memory", 200, "P0"),
    ]


def test_overclock_pstate_limits_rejects_unknown_start_with_available_list() -> None:
    app = FakeApp()
    app.cache.settings["supported_pstates"] = ["P0", "P2"]
    app.widgets = {
        "#oc-api": SimpleNamespace(value="nvapi"),
        "#pstate-start": SimpleNamespace(value="P5"),
        "#pstate-end": SimpleNamespace(value="P2"),
    }

    assert OverclockController(app).handle_button("pstate-limits-apply") is True

    assert app.actions == []
    assert app.native.calls == []
    assert app.logs == ["Unknown pstate P5. Available pstates: P0, P2."]


def test_overclock_pstate_limits_calls_nvapi() -> None:
    app = FakeApp()
    app.cache.settings["supported_pstates"] = ["P0", "P2"]
    app.widgets = {
        "#oc-api": SimpleNamespace(value="nvapi"),
        "#pstate-start": SimpleNamespace(value="P0"),
        "#pstate-end": SimpleNamespace(value="P2"),
    }

    assert OverclockController(app).handle_button("pstate-limits-apply") is True

    assert app.actions == ["apply PState limits"]
    assert app.action_outputs == ["Successfully applied nvapi PState limits P0-P2."]
    assert app.native.calls == [("set_nvapi_pstate_lock", "0x0000", "P0", "P2")]


def test_overclock_pstate_limits_defaults_blank_end_to_start_and_calls_nvml() -> None:
    app = FakeApp()
    app.cache.settings["supported_pstates"] = ["P0", "P2"]
    app.widgets = {
        "#oc-api": SimpleNamespace(value="nvml"),
        "#pstate-start": SimpleNamespace(value="P2"),
        "#pstate-end": SimpleNamespace(value=""),
    }

    assert OverclockController(app).handle_button("pstate-limits-apply") is True

    assert app.actions == ["apply PState limits"]
    assert app.action_outputs == ["Successfully applied nvml PState limits P2-P2."]
    assert app.native.calls == [("set_nvml_pstate_lock", "0x0000", "P2", "P2")]


def test_overclock_pstate_limits_enriches_native_unknown_pstate() -> None:
    # A mem-range failure whose message mentions an unknown pstate still
    # enriches with the available list — but under the fallback design any
    # mem-range failure first arms the native pin (that IS the contract:
    # failure ⇒ pre-Kepler part). The enrichment surfaces when the pin
    # path itself raises unknown-pstate.
    app = FakeApp()
    app.cache.settings["supported_pstates"] = ["P0", "P2"]
    app.native.raise_on_set_clock = RuntimeError("unknown pstate")
    app.widgets = {
        "#oc-api": SimpleNamespace(value="nvapi"),
        "#pstate-start": SimpleNamespace(value="P0"),
        "#pstate-end": SimpleNamespace(value=""),
    }

    original = app.native.set_pstate_native_lock

    def raise_unknown(*args):
        original(*args)
        raise app.native.raise_on_set_clock

    app.native.set_pstate_native_lock = raise_unknown
    app.native.raise_on_set_nvapi_pstate_lock = RuntimeError("Not Supported")

    try:
        OverclockController(app).handle_button("pstate-limits-apply")
    except RuntimeError as exc:
        assert str(exc) == "unknown pstate. Available pstates: P0, P2."
    else:
        raise AssertionError("expected RuntimeError")


def test_overclock_pstate_reset_uses_nvapi_memory_vfp_lock() -> None:
    app = FakeApp()
    app.widgets = {
        "#oc-api": SimpleNamespace(value="nvapi"),
    }

    assert OverclockController(app).handle_button("pstate-limits-reset") is True

    assert app.actions == ["reset PState limits"]
    assert app.action_outputs == ["Successfully reset nvapi PState limits."]
    assert app.native.calls == [("reset_vfp_frequency_lock", "0x0000", "memory")]


def test_overclock_pstate_reset_uses_nvml_memory_locked_clocks() -> None:
    app = FakeApp()
    app.widgets = {
        "#oc-api": SimpleNamespace(value="nvml"),
    }

    assert OverclockController(app).handle_button("pstate-limits-reset") is True

    assert app.actions == ["reset PState limits"]
    assert app.action_outputs == ["Successfully reset nvml PState limits."]
    assert app.native.calls == [("reset_locked_clocks", "0x0000", "nvml", "memory")]


def test_overclock_pstate_limits_mem_range_first_on_any_gpu() -> None:
    # Mem-range is ALWAYS the first choice — no generation gating. A
    # legacy-voltage part (Maxwell Titan X) gets the range lock until it
    # actually fails.
    app = _oc_app(codename="GM200", arch="Maxwell")
    app.cache.settings["supported_pstates"] = ["P0", "P2"]
    app.widgets.update({
        "#oc-api": SimpleNamespace(value="nvapi"),
        "#pstate-start": SimpleNamespace(value="P0"),
        "#pstate-end": SimpleNamespace(value="P2"),
    })

    assert OverclockController(app).handle_button("pstate-limits-apply") is True

    assert app.actions == ["apply PState limits"]
    assert app.action_outputs == ["Successfully applied nvapi PState limits P0-P2."]
    assert app.native.calls == [("set_nvapi_pstate_lock", "0x0000", "P0", "P2")]


def test_overclock_pstate_limits_mem_range_failure_falls_back_to_pin() -> None:
    # Runtime mem-range failure (pre-Kepler part: NVML pstate mem-clock
    # query Not Supported) → retry with the native single-P-State pin on the
    # range's high-perf endpoint.
    app = _oc_app(codename="GF108")
    app.cache.settings["supported_pstates"] = ["P0", "P8", "P12"]
    app.widgets.update({
        "#oc-api": SimpleNamespace(value="nvapi"),
        "#pstate-start": SimpleNamespace(value="P8"),
        "#pstate-end": SimpleNamespace(value="P12"),
    })
    app.native.raise_on_set_nvapi_pstate_lock = RuntimeError("Not Supported")

    assert OverclockController(app).handle_button("pstate-limits-apply") is True

    assert app.actions == ["apply PState limits"]
    output = app.action_outputs[0]
    assert output.startswith("Memory-range P-State lock unavailable on this GPU")
    assert "Successfully pinned NVAPI P-State P8." in output
    # Mem-range attempted first, then the pin fallback.
    assert app.native.calls == [
        ("set_nvapi_pstate_lock", "0x0000", "P8", "P12"),
        ("set_pstate_native_lock", "0x0000", "P8"),
    ]


def test_overclock_pstate_pin_sticky_after_fallback() -> None:
    # After the fallback armed, subsequent applies go straight to the pin
    # (no mem-range retry) and reset clears the pin.
    app = _oc_app(codename="GF108")
    app.cache.settings["supported_pstates"] = ["P0", "P8"]
    app.widgets.update({
        "#oc-api": SimpleNamespace(value="nvapi"),
        "#pstate-start": SimpleNamespace(value="P8"),
        "#pstate-end": SimpleNamespace(value=""),
    })
    app.native.raise_on_set_nvapi_pstate_lock = RuntimeError("Not Supported")
    controller = OverclockController(app)
    controller.handle_button("pstate-limits-apply")

    controller.handle_button("pstate-limits-apply")
    assert app.native.calls[-1] == ("set_pstate_native_lock", "0x0000", "P8")

    controller.handle_button("pstate-limits-reset")
    assert app.native.calls[-1] == ("reset_pstate_native_lock", "0x0000")


def test_overclock_pstate_fallback_cleared_on_prime() -> None:
    # A fresh settings load (also fires on GPU switch) clears the fallback.
    app = _oc_app(codename="GF108")
    app.cache.settings["supported_pstates"] = ["P0", "P8"]
    app.widgets.update({
        "#oc-api": SimpleNamespace(value="nvapi"),
        "#pstate-start": SimpleNamespace(value="P8"),
        "#pstate-end": SimpleNamespace(value=""),
    })
    app.native.raise_on_set_nvapi_pstate_lock = RuntimeError("Not Supported")
    controller = OverclockController(app)
    controller.handle_button("pstate-limits-apply")
    assert controller._pstate_pin_fallback is True

    controller.prime_inputs()

    assert controller._pstate_pin_fallback is False


def test_overclock_pstate_limits_mem_range_warning_surfaced() -> None:
    # Overlapping P-States outside the requested range (identical memory
    # clocks after a VBIOS edit): the lock applies anyway and the action
    # output leads with the warning.
    app = _oc_app(codename="GM200", arch="Maxwell")
    app.cache.settings["supported_pstates"] = ["P0"]
    app.widgets.update({
        "#oc-api": SimpleNamespace(value="nvapi"),
        "#pstate-start": SimpleNamespace(value="P0"),
        "#pstate-end": SimpleNamespace(value="P0"),
    })
    app.native.pstate_lock_warning = (
        "P0 maps to memory lock window 3501-3601 MHz, which also overlaps "
        "NVML P-States outside the requested range: P2 — applying anyway"
    )

    assert OverclockController(app).handle_button("pstate-limits-apply") is True

    assert app.actions == ["apply PState limits"]
    output = app.action_outputs[0]
    assert output.startswith("Warning: P0 maps to memory lock window")
    assert "Successfully applied nvapi PState limits P0-P0." in output
    assert app.native.calls == [("set_nvapi_pstate_lock", "0x0000", "P0", "P0")]
    app = FakeApp()
    app.widgets = {
        "#fan-api": SimpleNamespace(value="nvml"),
        "#fan-id": SimpleNamespace(value="2"),
    }

    assert OverclockController(app).handle_button("fan-reset") is True

    assert app.actions == ["reset fan"]
    assert app.action_outputs == ["Successfully reset fan control."]
    assert app.logs == ["Successfully reset fan control."]
    assert app.native.calls == [("set_fan", "0x0000", "nvml-cooler", "2", "auto", 0)]


def test_overclock_shortcut_focuses_target_widget() -> None:
    app = FakeApp()
    target = SimpleNamespace(focused=False)
    target.focus = lambda: setattr(target, "focused", True)
    app.widgets = {"#power-api": target}

    assert OverclockController(app).activate_shortcut("power-api") is True

    assert target.focused is True


def test_vfcurve_export_action_writes_static_curve(tmp_path: Path) -> None:
    app = FakeApp()
    curve_path = tmp_path / "curve.csv"
    app.widgets = {
        "#vf-path": SimpleNamespace(value=str(curve_path)),
    }

    assert VFCurveController(app).handle_button("vf-export") is True

    assert app.config_data.vfcurve.default_path == str(curve_path)
    assert app.actions == ["export VFP curve"]
    assert curve_path.read_text(encoding="utf-8").splitlines() == [
        "voltage,frequency,delta,default_frequency",
        "800000,1800000,15000,1785000",
    ]


def test_vfcurve_refresh_suppresses_overlapping_workers(tmp_path: Path) -> None:
    app = FakeApp()
    app.root_dir = tmp_path
    scheduled: list[object] = []

    app.native_service.submit_query = scheduled.append
    controller = VFCurveController(app)

    controller.refresh_curve()
    controller.refresh_curve()

    assert len(scheduled) == 1
    assert controller.is_refresh_inflight() is True


def test_vfcurve_refresh_keeps_points_in_memory(tmp_path: Path) -> None:
    app = FakeApp()
    app.root_dir = tmp_path
    points = [
        {
            "voltage_uv": 800000,
            "frequency_khz": 1800000,
            "default_frequency_khz": 1750000,
        }
    ]
    app.native_service.query_public_vftable = lambda _gpu: points
    app.native_service.submit_query = lambda job: job()
    controller = VFCurveController(app)
    rendered: list[bool] = []
    controller.render_plot = lambda: rendered.append(True)

    controller.refresh_curve()

    assert app.cache.vf_curve_points == points
    assert rendered == [True]
    assert not (tmp_path / "vfp_cache").exists()
    assert controller.is_refresh_inflight() is False


def test_vfcurve_refresh_clears_inflight_when_thread_start_fails(
    tmp_path: Path,
) -> None:
    app = FakeApp()
    app.root_dir = tmp_path

    def fail_submit(_job) -> None:
        raise RuntimeError("query queue unavailable")

    app.native_service.submit_query = fail_submit
    controller = VFCurveController(app)

    with pytest.raises(RuntimeError):
        controller.refresh_curve()

    assert controller.is_refresh_inflight() is False


def test_header_gpu_switch_reloads_vf_curve() -> None:
    """Switching GPUs must drop the previous GPU's curve and re-query it
    (regression: the old curve lingered on the plot when the new part had
    no V/F interface and auto-refresh was off)."""
    app = FakeApp()
    app.widgets = _selector_widgets()
    submitted: list[object] = []
    app.native_service.submit_query = submitted.append
    controller = VFCurveController(app)
    app.vfcurve_controller = controller
    # The switch also drops the overclock pane's previous-part state.
    app.overclock_controller = SimpleNamespace(on_gpu_changed=lambda: None)
    # Previous GPU's curve + per-GPU P0 walls loaded.
    controller._curves = {
        "gpc": CurveData("gpc", voltages=[800.0], frequencies=[1500.0])
    }
    controller._p0_bounds = {"min_hold_uV": 600_000}
    controller._p0_bounds_gpu = "0x0000"
    # A legacy ladder cached for the previous GPU (Maxwell vbios-parsed
    # curve) must not overlay the new part's driver curve.
    controller._bios_curve = {"available": True, "points": [{"index": 1}]}
    controller._bios_curve_gpu = "0x0000"

    HeaderController(app).on_gpu_selected("1")

    assert app.full_refreshes == 1
    assert controller._curves == {}
    assert controller._p0_bounds is None
    assert controller._p0_bounds_gpu is None
    assert controller._bios_curve is None
    assert controller._bios_curve_gpu is None
    # The reload query was submitted for the new GPU.
    assert len(submitted) == 1


def test_vfcurve_unsupported_gpu_clears_plot_with_message() -> None:
    """A GPU with no V/F-curve interface must clear the plot and say so —
    not "query failed", and not the previous GPU's curve."""
    app = FakeApp()
    app.widgets = _selector_widgets()
    titles: list[str] = []
    plot = _plot_widget()
    plot.plt.title = titles.append
    app.widgets["#vf-plot"] = plot

    def unsupported(_gpu, _domain="graphics", _infer=True):
        raise RuntimeError("NvAPI function not supported")

    app.native_service.query_public_vftable = unsupported
    app.native_service.query_private_vftable = lambda _gpu: None
    app.native_service.submit_query = lambda job: job()
    controller = VFCurveController(app)
    controller._curves = {
        "gpc": CurveData("gpc", voltages=[800.0], frequencies=[1500.0])
    }

    controller.refresh_curve()

    assert controller._curves == {}
    assert "not supported" in titles[-1]


def test_vfcurve_refresh_requested_inflight_reruns_after_landing() -> None:
    """A refresh requested while another was inflight (a GPU switch racing
    the auto-refresh tick) must re-run once the inflight one lands."""
    app = FakeApp()

    def unsupported(_gpu, _domain="graphics", _infer=True):
        raise RuntimeError("NvAPI function not supported")

    app.native_service.query_public_vftable = unsupported
    app.native_service.query_private_vftable = lambda _gpu: None
    submitted: list[object] = []
    app.native_service.submit_query = submitted.append
    controller = VFCurveController(app)

    controller.refresh_curve()  # inflight (worker not yet run)
    controller.refresh_curve()  # deferred behind the inflight one
    assert len(submitted) == 1
    assert controller._refresh_pending is True

    submitted[0]()  # inflight worker lands

    assert controller._refresh_pending is False
    # The deferred refresh re-submits; the unsupported verdict ALSO fires the
    # Maxwell/Kepler BIOS-ladder fallback (one fetch per GPU) in between:
    # [refresh, bios-ladder fetch, deferred refresh].
    assert len(submitted) == 3
    assert "_ensure_bios_curve" in submitted[1].__qualname__


def test_vfcurve_lock_voltage_rejects_invalid_point() -> None:
    app = FakeApp()
    app.widgets = {
        "#vf-lock-value": SimpleNamespace(value=""),
        "#vf-lock-as-mv": SimpleNamespace(value=False),
    }

    assert VFCurveController(app).handle_button("vf-lock-voltage") is True

    assert app.actions == []
    assert app.native.calls == []
    assert app.logs == ["Invalid VFP lock point: enter a numeric point index."]


def test_vfcurve_lock_voltage_rejects_invalid_mv() -> None:
    app = FakeApp()
    app.widgets = {
        "#vf-lock-value": SimpleNamespace(value="not a number"),
        "#vf-lock-as-mv": SimpleNamespace(value=True),
    }

    assert VFCurveController(app).handle_button("vf-lock-voltage") is True

    assert app.actions == []
    assert app.native.calls == []
    assert app.logs == ["Invalid VFP lock voltage: enter a numeric mV value."]


def test_vfcurve_lock_voltage_accepts_mv_value() -> None:
    app = FakeApp()
    app.widgets = {
        "#vf-lock-value": SimpleNamespace(value="875.5"),
        "#vf-lock-as-mv": SimpleNamespace(value=True),
    }

    assert VFCurveController(app).handle_button("vf-lock-voltage") is True

    assert app.actions == ["lock VFP voltage"]
    assert app.action_outputs == ["Successfully locked VFP voltage to 875.5 mV."]
    assert app.logs == ["Successfully locked VFP voltage to 875.5 mV."]
    assert app.native.calls == [("set_vfp_voltage_lock", "0x0000", None, 875500, False)]


def test_vfcurve_reset_vfp_reports_success() -> None:
    app = FakeApp()
    controller = VFCurveController(app)
    controller._curves = {
        "gpc": CurveData(
            "gpc",
            write_mode="public",
            seg_start=0,
            seg_end=1,
            frequencies=[1800.0, 1900.0],
            defaults=[1785.0, 1890.0],
        )
    }

    assert controller.handle_button("vf-reset") is True

    # The curve's domain GLOBAL offset is separate RM storage: the reset also
    # zeroes bit0 on both plane slots (GPC is never a net — bit0 carries no
    # parent term on any card).
    assert app.actions == ["reset VFP deltas"]
    assert app.action_outputs == [
        "Successfully reset GPC curve to default (0-1, public)."
        " Successfully reset GPC domain global offset"
        " (bit 0 slot 0 → 0; bit 0 slot 1 → 0)."
    ]
    assert app.logs == [
        "Successfully reset GPC curve to default (0-1, public)."
        " Successfully reset GPC domain global offset"
        " (bit 0 slot 0 → 0; bit 0 slot 1 → 0)."
    ]
    assert app.native.calls == [
        ("set_vfp_range_delta", "0x0000", 0, 1, 0),
        ("set_clk_domain_offset", "0x0000", 0, 0, 0, None),
        ("set_clk_domain_offset", "0x0000", 0, 0, 1, None),
    ]


def test_vfcurve_reset_private_curve_uses_mode0_clear() -> None:
    app = FakeApp()
    # A card whose driver-described relation attaches nothing to XBAR
    # (Turing/Pascal): the curve reset zeroes bit1 raw on both plane slots.
    app.overclock_controller = _adopt_relation(app)
    controller = VFCurveController(app)
    controller._curves = {
        "xbar": CurveData(
            "xbar",
            source="private",
            write_mode="private",
            bank=1,
            seg_start=2,
            seg_end=4,
            frequencies=[1000.0, 1100.0, 1200.0],
            defaults=[1000.0, 1100.0, 1200.0],
        )
    }
    controller._active_curve = "xbar"

    assert controller.handle_button("vf-reset") is True

    assert app.actions == ["reset VFP deltas"]
    assert app.native.calls == [
        ("set_vfp_point_private", "0x0000", 1, 2, 0, True),
        ("set_vfp_point_private", "0x0000", 1, 3, 0, True),
        ("set_vfp_point_private", "0x0000", 1, 4, 0, True),
        ("set_clk_domain_offset", "0x0000", 1, 0, 0, None),
        ("set_clk_domain_offset", "0x0000", 1, 0, 1, None),
    ]
    assert "Successfully reset XBAR (private mode-0, 2-4)." in app.action_outputs[0]
    assert (
        "Successfully reset XBAR domain global offset"
        " (bit 1 slot 0 → 0; bit 1 slot 1 → 0)." in app.action_outputs[0]
    )


def test_vfcurve_curve_reset_routes_relation_bits_through_the_net_solve() -> None:
    """Resetting the XBAR curve zeroes the XBAR net and re-parks SYS/HOST at
    theirs (the two edges Ada's table declares). The old [bit1, bit3]
    footprint also wiped SYS's own offset, and left every domain riding XBAR
    dragged by the XBAR term."""
    app = FakeApp()
    app.overclock_controller = _adopt_relation(app, (1, 3), (1, 9))
    app.native.freq_domain_info_payload = {
        "controllable_mask": "0x3FF",
        "entries": [
            {"bit": 1, "values_kHz": [60_000]},  # XBAR +60 …
            {"bit": 3, "values_kHz": [0]},  # … SYS net +60 (own 0)
            {"bit": 9, "values_kHz": [20_000]},  # … HOST net +80 (own +20)
        ],
    }
    controller = VFCurveController(app)
    controller._curves = {
        "xbar": CurveData(
            "xbar",
            source="private",
            write_mode="private",
            bank=1,
            seg_start=2,
            seg_end=4,
            frequencies=[1000.0, 1100.0, 1200.0],
            defaults=[1000.0, 1100.0, 1200.0],
        )
    }
    controller._active_curve = "xbar"

    assert controller.handle_button("vf-reset") is True

    bits = {c[2]: c[3] for c in app.native.calls if c[0] == "set_clk_domain_offset"}
    assert bits[1] == 0  # XBAR net → 0
    assert bits[3] == 60_000  # net SYS +60 kept (own := −new own(XBAR))
    assert bits[9] == 80_000  # net HOST +80 kept
    out = app.action_outputs[0]
    assert "net Sys +60 MHz kept" in out
    assert "net Host +80 MHz kept" in out
    # Only the reset domain's own volt plane is cleared — the parked domains'
    # planes belong to those domains.
    volt = [
        c for c in app.native.calls if c[0] == "set_clk_domain_offset" and c[4] == 1
    ]
    assert [(c[2], c[3]) for c in volt] == [(1, 0)]


def test_vfcurve_curve_reset_refuses_when_the_relation_is_unknown() -> None:
    """Unknown relation: the curve reset for a fabric bit refuses (nothing is
    written — its global offset is a net that cannot be resolved), while a
    GPC curve keeps zeroing its global offset as it always did."""
    app = FakeApp()
    app.overclock_controller = OverclockController(app)  # nothing adopted yet
    app.native.freq_domain_info_payload = {
        "controllable_mask": "0x3FF",
        "entries": [{"bit": 1, "values_kHz": [60_000]}],
    }
    controller = VFCurveController(app)

    note = controller._domain_global_reset_note(app.native, "0x0000", "xbar")

    assert note.strip() == OverclockController._FABRIC_UNKNOWN_MSG
    assert not any(c[0] == "set_clk_domain_offset" for c in app.native.calls)

    gpc = controller._domain_global_reset_note(app.native, "0x0000", "gpc")

    assert gpc.strip() != OverclockController._FABRIC_UNKNOWN_MSG
    assert any(c[0] == "set_clk_domain_offset" for c in app.native.calls)

    # A curve the ordinal table could not name has no WRITE bit → no global
    # offset to zero.
    assert controller._domain_global_reset_note(app.native, "0x0000", "unknown1") == ""


def test_vfcurve_apply_adjustment_reports_success() -> None:
    app = FakeApp()
    app.widgets = {
        "#vf-range-start": SimpleNamespace(value="10"),
        "#vf-range-end": SimpleNamespace(value="5"),
        "#vf-delta": SimpleNamespace(value="125"),
    }
    controller = VFCurveController(app)
    controller._curves = {
        "gpc": CurveData(
            "gpc",
            write_mode="public",
            frequencies=[1800.0] * 11,
            defaults=[1785.0] * 11,
        )
    }

    assert controller.handle_button("vf-apply-adj") is True

    assert app.actions == ["apply VFP range delta"]
    assert app.action_outputs == [
        "Successfully applied 125 MHz VFP delta to points 5-10."
    ]
    assert app.logs == ["Successfully applied 125 MHz VFP delta to points 5-10."]
    assert app.native.calls == [("set_vfp_range_delta", "0x0000", 5, 10, 125000)]


def test_vfcurve_apply_private_mode0_then_raw_fallback() -> None:
    app = FakeApp()
    app.native.raise_on_set_vfp_point_private = RuntimeError("Argument range")
    app.widgets = {
        "#vf-range-start": SimpleNamespace(value="1"),
        "#vf-range-end": SimpleNamespace(value="2"),
        "#vf-delta": SimpleNamespace(value="100"),
    }
    controller = VFCurveController(app)
    controller._curves = {
        "xbar": CurveData(
            "xbar",
            source="private",
            write_mode="private",
            bank=1,
            seg_start=5,
            frequencies=[1000.0, 1100.0, 1200.0, 1300.0],
            defaults=[1000.0, 1100.0, 1200.0, 1300.0],
        )
    }
    controller._active_curve = "xbar"

    assert controller.handle_button("vf-apply-adj") is True

    # mode-0 attempted on the first point, rejected, then the whole range is
    # re-applied via the raw-converted path.
    assert app.native.calls[0] == (
        "set_vfp_point_private",
        "0x0000",
        1,
        6,
        100000,
        True,
    )
    assert ("clk_vf_delta_for_target_mhz", 1100, 100.0, "fabric") in app.native.calls
    assert ("clk_vf_delta_for_target_mhz", 1200, 100.0, "fabric") in app.native.calls
    range_call = app.native.calls[-1]
    assert range_call[0] == "set_vfp_range_per_point_private"
    assert range_call[1:5] == ("0x0000", 1, 6, 7)
    assert range_call[5] == [1000, 1000]  # (100 MHz target) * 10 per FakeNative
    assert (
        "Successfully applied private raw-converted offsets to XBAR (2 pts)."
        in app.action_outputs
    )


def test_vfcurve_apply_all_prog_never_touches_the_private_table() -> None:
    """Regression: a hybrid GPC curve (private segment + healthy public read)
    used to keep write_mode="private" from the segment build, so every apply
    went to the private table — whose offsets STACK on the public ones on Ada
    and are invisible in the public read, doubling the curve without warning.
    """
    app = FakeApp()
    app.widgets = {
        "#vf-range-start": SimpleNamespace(value="0"),
        "#vf-range-end": SimpleNamespace(value="2"),
        "#vf-delta": SimpleNamespace(value="25"),
    }
    controller = VFCurveController(app)
    controller._curves = {
        "gpc": CurveData(
            "gpc",
            source="hybrid",
            write_mode="public",
            public_writable=[True, True, True],
            bank=0,
            seg_start=0,
            seg_end=2,
            frequencies=[1800.0, 1900.0, 2000.0],
            defaults=[1780.0, 1880.0, 1980.0],
        )
    }

    assert controller.handle_button("vf-apply-adj") is True

    assert app.actions == ["apply VFP range delta"]
    assert app.native.calls == [("set_vfp_range_delta", "0x0000", 0, 2, 25000)]
    assert not [call for call in app.native.calls if "private" in str(call[0])], (
        "an all-prog GPC apply must never write the private table"
    )
    assert "Successfully applied 25 MHz VFP delta to points 0-2." in app.action_outputs


def test_vfcurve_apply_fixed_point_splits_the_range() -> None:
    # A Fixed point inside the selection is written privately — alone. The
    # public halves around it keep the grouped public path.
    app = FakeApp()
    app.widgets = {
        "#vf-range-start": SimpleNamespace(value="0"),
        "#vf-range-end": SimpleNamespace(value="3"),
        "#vf-delta": SimpleNamespace(value="50"),
    }
    controller = VFCurveController(app)
    controller._curves = {
        "gpc": CurveData(
            "gpc",
            source="hybrid",
            write_mode="public",
            public_writable=[True, True, False, True],
            bank=0,
            seg_start=10,
            seg_end=13,
            frequencies=[1800.0, 1900.0, 2000.0, 2100.0],
            defaults=[1780.0, 1880.0, 1980.0, 2080.0],
        )
    }

    assert controller.handle_button("vf-apply-adj") is True

    assert app.actions == ["apply VFP point deltas"]
    # seg_start offsets the visible index onto the private table (10 + 2).
    assert app.native.calls == [
        ("set_vfp_range_delta", "0x0000", 0, 1, 50000),
        ("set_vfp_point_private", "0x0000", 0, 12, 50000, True),
        ("set_vfp_range_delta", "0x0000", 3, 3, 50000),
    ]
    output = "\n".join(str(o) for o in app.action_outputs)
    assert "1/1 Fixed point(s) written on the private table (mode-0)" in output
    # mode-0 was accepted, so no raw-converted translation ran.
    assert "clk_vf_delta_for_target_mhz" not in str(app.native.calls)


def test_vfcurve_reset_splits_public_and_fixed_points() -> None:
    # A hybrid GPC curve holds offsets in BOTH tables (they stack): a reset
    # that clears only one leaves the curve displaced.
    app = FakeApp()
    controller = VFCurveController(app)
    controller._curves = {
        "gpc": CurveData(
            "gpc",
            source="hybrid",
            write_mode="public",
            public_writable=[True, False, True],
            bank=0,
            seg_start=20,
            seg_end=22,
            frequencies=[1800.0, 1900.0, 2000.0],
            defaults=[1780.0, 1880.0, 1980.0],
        )
    }

    assert controller.handle_button("vf-reset") is True

    assert app.actions == ["reset VFP deltas"]
    # The reset also clears the curve's ClkDomains GLOBAL offset (separate RM
    # storage — see _domain_global_reset_note).
    assert app.native.calls == [
        ("set_vfp_range_delta", "0x0000", 0, 0, 0),
        ("set_vfp_range_delta", "0x0000", 2, 2, 0),
        ("set_vfp_point_private", "0x0000", 0, 21, 0, True),
        ("set_clk_domain_offset", "0x0000", 0, 0, 0, None),
        ("set_clk_domain_offset", "0x0000", 0, 0, 1, None),
    ]
    output = "\n".join(str(o) for o in app.action_outputs)
    assert "Successfully reset GPC curve to default (0-2, public)." in output
    assert "1 Fixed point(s) cleared on the private table (mode-0, bank 0)" in output


class _FakePlt:
    def __init__(self) -> None:
        # scatter recording for live-point assertions (no-ops otherwise).
        self.scatter_calls: list[tuple] = []

    def clear_figure(self) -> None:
        pass

    def clear_data(self) -> None:
        pass

    def clear_color(self) -> None:
        pass

    def plot(self, *args, **kwargs) -> None:
        pass

    def scatter(self, *args, **kwargs) -> None:
        self.scatter_calls.append((args, kwargs))

    def vline(self, *args, **kwargs) -> None:
        pass

    def hline(self, *args, **kwargs) -> None:
        pass

    def text(self, *args, **kwargs) -> None:
        pass

    def xlim(self, *args, **kwargs) -> None:
        pass

    def ylim(self, *args, **kwargs) -> None:
        pass

    def title(self, *args, **kwargs) -> None:
        pass

    def xlabel(self, *args, **kwargs) -> None:
        pass

    def ylabel(self, *args, **kwargs) -> None:
        pass


def _plot_widget() -> SimpleNamespace:
    return SimpleNamespace(plt=_FakePlt(), refresh=lambda: None)


def _selector_widgets() -> dict[str, SimpleNamespace]:
    return {
        "#vf-plot": _plot_widget(),
        "#vf-active-curve": SimpleNamespace(
            value="gpc", set_options=lambda options: None, disabled=False
        ),
        "#vf-curve-gpc": SimpleNamespace(value=True, disabled=False),
        "#vf-curve-xbar": SimpleNamespace(value=True, disabled=False),
        "#vf-curve-msd": SimpleNamespace(value=True, disabled=False),
    }


def test_vfcurve_toggle_visibility_guards_last_visible_curve() -> None:
    app = FakeApp()
    app.widgets = _selector_widgets()
    controller = VFCurveController(app)
    controller._curves = {
        "gpc": CurveData("gpc", frequencies=[1800.0], defaults=[1785.0]),
        "xbar": CurveData("xbar", frequencies=[1200.0], defaults=[1200.0]),
    }
    controller._curve_visible = {"gpc": True, "xbar": True}
    gpc_checkbox = app.widgets["#vf-curve-gpc"]
    # Active falls back to xbar on hide → direct-read kick needs a queue.
    app.native_service.submit_query = lambda job: None

    # Hide GPC (active): allowed, active falls back to the other visible curve.
    controller._toggle_curve_visible("gpc", gpc_checkbox)
    assert controller._curve_visible == {"gpc": False, "xbar": True}
    assert controller._active_curve == "xbar"

    # Hide XBAR too (now the only visible curve): vetoed, checkbox snaps back.
    xbar_checkbox = app.widgets["#vf-curve-xbar"]
    controller._toggle_curve_visible("xbar", xbar_checkbox)
    assert controller._curve_visible == {"gpc": False, "xbar": True}
    assert xbar_checkbox.value is True


def test_vfcurve_sync_hides_absent_static_checkboxes() -> None:
    """P100 shape: gpc+mem only — the static XBAR/MSD checkboxes must hide.

    The sync loop once iterated only the DISCOVERED set, so an absent
    domain's static checkbox was never visited and stayed visible forever.
    """
    app = FakeApp()
    app.widgets = _selector_widgets()
    # the pane markup now carries a static MEM box too
    app.widgets["#vf-curve-mem"] = SimpleNamespace(value=True, disabled=False)
    controller = VFCurveController(app)
    controller._curves = {
        "gpc": CurveData("gpc", frequencies=[1800.0], defaults=[1785.0]),
        "mem": CurveData("mem", frequencies=[715.0], defaults=[715.0]),
    }
    controller._curve_visible = {"gpc": True, "mem": True}
    controller._active_curve = "gpc"

    controller._sync_curve_widgets()

    assert app.widgets["#vf-curve-gpc"].display is True
    assert app.widgets["#vf-curve-mem"].display is True
    assert app.widgets["#vf-curve-xbar"].display is False
    assert app.widgets["#vf-curve-msd"].display is False


def test_vfcurve_on_curve_loaded_builds_multi_curves() -> None:
    app = FakeApp()
    app.widgets = _selector_widgets()
    controller = VFCurveController(app)
    gpc_points = [
        {
            "index": 0,
            "voltage_uv": 800000,
            "frequency_khz": 1800000,
            "default_frequency_khz": 1785000,
        }
    ]
    clk_data = {
        "segments": [
            {
                "kind": "vf_curve",
                "domain": "xbar",
                "bank": 1,
                "start_index": 2,
                "end_index": 3,
            },
            {
                "kind": "pstate_bins",
                "domain": "unknown",
                "bank": 9,
                "start_index": 0,
                "end_index": 5,
            },
        ],
        "points": [
            {
                "bank": 1,
                "index": 2,
                "voltage_uV": 700000,
                "freq_current_mhz": 1200.0,
                "freq_default_mhz": 1200.0,
            },
            {
                "bank": 1,
                "index": 3,
                "voltage_uV": 750000,
                "freq_current_mhz": 1300.0,
                "freq_default_mhz": 1300.0,
            },
        ],
    }

    controller.on_curve_loaded(gpc_points, None, clk_data)

    assert set(controller._curves) == {"gpc", "xbar"}
    assert controller._curves["gpc"].write_mode == "public"
    assert controller._curves["xbar"].bank == 1
    assert controller._curves["xbar"].seg_start == 2
    assert controller._curves["xbar"].seg_end == 3
    assert app.cache.vf_curves is controller._curves
    assert app.cache.curve_visible == {"gpc": True, "xbar": True}


def test_vfcurve_direct_read_updates_live_point() -> None:
    app = FakeApp()
    app.widgets = _selector_widgets()
    controller = VFCurveController(app)
    controller._curves = {
        "xbar": CurveData(
            "xbar",
            voltages=[700.0, 750.0, 800.0],
            frequencies=[1200.0, 1300.0, 1400.0],
            defaults=[1200.0, 1300.0, 1400.0],
        )
    }
    controller._curve_visible = {"xbar": True}
    controller._active_curve = "xbar"
    scheduled: list[object] = []
    app.native_service.submit_query = lambda job: scheduled.append(job)
    app.native_service.query_private_freq_domain_status = (
        app.native.query_private_freq_domain_status
    )
    app.native.direct_freq_khz = 1350000

    controller._kick_direct_read("xbar")
    assert controller._direct_read_inflight is True
    assert len(scheduled) == 1

    # 1350 MHz → halfway between the 1300/1400 points → 775 mV.
    scheduled[0]()
    assert controller._direct_read_inflight is False
    assert app.cache.vf_live_point == (775.0, 1350.0)


def test_vfcurve_direct_read_prefers_rail_voltage() -> None:
    """Multi-rail part: the crosshair voltage is the secondary rail's live
    current (xbar on MSVDD/HBM parts), NOT the curve reverse lookup."""
    app = FakeApp()
    app.widgets = _selector_widgets()
    controller = VFCurveController(app)
    controller._curves = {
        "xbar": CurveData(
            "xbar",
            voltages=[700.0, 750.0, 800.0],
            frequencies=[1200.0, 1300.0, 1400.0],
            defaults=[1200.0, 1300.0, 1400.0],
        )
    }
    controller._curve_visible = {"xbar": True}
    controller._active_curve = "xbar"
    scheduled: list[object] = []
    app.native_service.submit_query = lambda job: scheduled.append(job)
    app.native_service.query_private_freq_domain_status = (
        app.native.query_private_freq_domain_status
    )
    app.native.direct_freq_khz = 1350000
    app.native_service.query_volt_rails = app.native.query_volt_rails
    # Two rails: primary (bit 0) 1050 mV, secondary (bit 1) 681.25 mV.
    app.native.volt_rails_payload = {
        "p0_rails": [
            {"rail_bit": 0, "current_uV": 1_050_000},
            {"rail_bit": 1, "current_uV": 681_250},
        ]
    }

    controller._kick_direct_read("xbar")
    scheduled[0]()

    # Reverse lookup would say 775 mV — the rail current must win.
    assert app.cache.vf_live_point == (681.25, 1350.0)


def test_vfcurve_direct_read_rail_failure_falls_back() -> None:
    """Volt-rails query failing/empty leaves the reverse lookup in charge."""
    app = FakeApp()
    app.widgets = _selector_widgets()
    controller = VFCurveController(app)
    controller._curves = {
        "xbar": CurveData(
            "xbar",
            voltages=[700.0, 750.0, 800.0],
            frequencies=[1200.0, 1300.0, 1400.0],
            defaults=[1200.0, 1300.0, 1400.0],
        )
    }
    controller._curve_visible = {"xbar": True}
    controller._active_curve = "xbar"
    scheduled: list[object] = []
    app.native_service.submit_query = lambda job: scheduled.append(job)
    app.native_service.query_private_freq_domain_status = (
        app.native.query_private_freq_domain_status
    )
    app.native.direct_freq_khz = 1350000
    app.native_service.query_volt_rails = app.native.query_volt_rails
    # Payload present but with no usable rails (empty p0_rails).
    app.native.volt_rails_payload = {"p0_rails": []}

    controller._kick_direct_read("xbar")
    scheduled[0]()

    assert app.cache.vf_live_point == (775.0, 1350.0)


def test_dashboard_rail_poll_labels_multi_rail_volt_line() -> None:
    """The status sweep piggybacks a volt-rails read; on a multi-rail HBM
    part the VOLT line goes per-rail (GPC | MEM), on an MSVDD part the
    second label is MSVDD."""
    app = FakeApp()
    app.widgets["#metrics"] = SimpleNamespace(update=lambda _v: None)
    controller = DashboardController(app)
    scheduled: list[object] = []
    app.native_service.submit_query = lambda job: scheduled.append(job)
    app.native_service.query_volt_rails = app.native.query_volt_rails

    # HBM part (P100): second rail is memory.
    app.cache.info = {"arch": "Pascal", "codename": "GP100", "name": "P100"}
    app.native.volt_rails_payload = {
        "p0_rails": [
            {"rail_bit": 0, "current_uV": 1_050_000},
            {"rail_bit": 1, "current_uV": 681_250},
        ]
    }
    controller.on_status_loaded(0, "", {"voltage_mv": 950})
    assert len(scheduled) == 1
    scheduled[0]()  # FakeApp.call_from_thread runs the callback inline
    assert app.cache.rail_volts == [("GPC", 1050.0), ("MEM", 681.25)]

    # MSVDD part (50-series): second rail is the fabric supply.
    app.cache.info = {"arch": "Blackwell", "codename": "GB205"}
    app.native.volt_rails_payload = {
        "p0_rails": [
            {"rail_bit": 0, "current_uV": 1_000_000},
            {"rail_bit": 1, "current_uV": 655_500},
        ]
    }
    controller.on_status_loaded(0, "", {"voltage_mv": 950})
    scheduled[1]()
    assert app.cache.rail_volts == [("GPC", 1000.0), ("MSVDD", 655.5)]

    # Hopper HBM parts (H100/H200/H800/H20/GH200 and the live GH100GL-A
    # short name) also label the second rail MEM.
    for codename, name in (
        ("GH100", "NVIDIA H100"),
        ("GH100GL-A", "NVIDIA H200"),
        ("", "NVIDIA H200 SXM"),
        ("", "NVIDIA H800 PCIe"),
        ("", "NVIDIA H20"),
        ("", "NVIDIA GH200 480GB"),
    ):
        app.cache.info = {"arch": "Hopper", "codename": codename, "name": name}
        app.native.volt_rails_payload = {
            "p0_rails": [
                {"rail_bit": 0, "current_uV": 1_050_000},
                {"rail_bit": 1, "current_uV": 681_250},
            ]
        }
        scheduled.clear()
        controller.on_status_loaded(0, "", {"voltage_mv": 950})
        assert len(scheduled) == 1
        scheduled[0]()
        assert app.cache.rail_volts == [("GPC", 1050.0), ("MEM", 681.25)], (
            codename,
            name,
        )


def test_dashboard_rail_poll_disables_after_failures() -> None:
    """A part without the volt-rails family must not burn an escape per
    tick forever — three consecutive failures disable the poll."""
    app = FakeApp()
    app.widgets["#metrics"] = SimpleNamespace(update=lambda _v: None)
    controller = DashboardController(app)
    scheduled: list[object] = []
    app.native_service.submit_query = lambda job: scheduled.append(job)
    # No query_volt_rails wiring → the worker's read raises → vr=None.

    for _ in range(3):
        controller.on_status_loaded(0, "", {"voltage_mv": 950})
        scheduled.pop()()
    assert controller._rail_poll_disabled is True

    # Disabled: no further polls are scheduled.
    controller.on_status_loaded(0, "", {"voltage_mv": 950})
    assert len(scheduled) == 0
    assert app.cache.rail_volts is None


class FakeToggle:
    """Minimal Button stand-in for the offset rows' MHz/mV unit toggles."""

    def __init__(self) -> None:
        self.label = "MHz"
        self.disabled = False
        self.classes: set[str] = set()

    def set_class(self, condition: bool, class_name: str) -> None:
        if condition:
            self.classes.add(class_name)
        else:
            self.classes.discard(class_name)


def _oc_app(**info: object) -> FakeApp:
    app = FakeApp()
    app.cache.info = dict(info)
    app.widgets = {
        "#oc-api": SimpleNamespace(value="nvapi"),
        "#power-api": SimpleNamespace(value="nvapi"),
        "#core-offset": SimpleNamespace(value="100"),
        "#mem-offset": SimpleNamespace(value="200"),
        "#xbar-offset": SimpleNamespace(value="60"),
        "#sys-offset": SimpleNamespace(value="30"),
        "#msd-offset": SimpleNamespace(value="20"),
        "#host-offset": SimpleNamespace(value="10"),
        "#power-limit": SimpleNamespace(value="110"),
        "#thermal-limit": SimpleNamespace(value="88"),
        "#voltage-boost": SimpleNamespace(value="25"),
        "#mobile-ppab": SimpleNamespace(value="on"),
        "#mobile-dnotifier": SimpleNamespace(value=3),
        "#mobile-tgp": SimpleNamespace(value="100"),
        "#mobile-target-temp": SimpleNamespace(value="85"),
        "#mobile-volt-limit": SimpleNamespace(value="1050"),
    }
    for name in ("core", "mem", "xbar", "sys", "msd", "host"):
        app.widgets[f"#{name}-unit"] = FakeToggle()
    return app


def _vftable_payload(*edges: tuple[int, int]) -> dict:
    """Minimal get-private-vftable payload carrying the fabric_relations
    block the driver-side table emits (edge = parent_bit, child_bit). Every
    edge the table declares is compensated — there is no verdict to carry."""
    return {
        "fabric_relations": {
            "source": "vftable-ext",
            "table_available": True,
            "roster": ["sys", "host"],
            "edges": [{"parent_bit": p, "child_bit": c} for p, c in edges],
        }
    }


def _adopt_relation(app, *edges, with_mask: bool = True) -> OverclockController:
    """Prime a controller the way a real prime does — get-private-vftable
    rides the mask poll — and hand it back with the driver's relation adopted.
    No edges = a relation that IS known and attaches nothing (Turing/Pascal):
    the fabric rows write raw, the plain per-bit writes the older tests pin.
    ``with_mask=False`` leaves the Sys/Msd/Host row gates unprimed (mask
    unknown), which is what the XBAR-only tests want."""
    controller = OverclockController(app)
    controller._on_clk_domain_mask_loaded(
        {"controllable_mask": "0x3FF"} if with_mask else None,
        "0x0000",
        _vftable_payload(*edges),
    )
    return controller


def test_overclock_apply_xbar_with_the_sys_edge_writes_bit3_cancel() -> None:
    """The driver's relation says SYS rides XBAR → an Xbar write must also park
    bit3 (net − f) so the SYS row lands where the box says. Stock bit3=0 → −f.
    (sys offset held at 0 so the Sys row itself doesn't write — see below.)"""
    app = _oc_app(xbar_supported=True)
    controller = _adopt_relation(app, (1, 3))
    app.widgets["#sys-offset"] = SimpleNamespace(value="0")

    controller.handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    bits = {c[2]: c[3] for c in clk_calls}
    assert bits.get(1) == 60000  # Xbar +60 MHz
    assert bits.get(3) == -60000  # SYS net +0 parked under the new XBAR term


def test_overclock_apply_xbar_cancel_preserves_existing_sys_offset() -> None:
    """The SYS park is an RMW against the live plane (net − f): a System offset
    already on bit3 survives. bit3 preloaded +30 MHz → Xbar +60 writes +30−60."""
    app = _oc_app(xbar_supported=True)
    controller = _adopt_relation(app, (1, 3))
    app.native.bit3_current_khz = 30000  # SYS net +30 already on bit3
    app.widgets["#sys-offset"] = SimpleNamespace(value="0")

    controller.handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    bits = {c[2]: c[3] for c in clk_calls}
    assert bits.get(3) == 30000 - 60000  # the +30 net preserved, −60 drift removed
    out = app.action_outputs[0]
    assert "bit3 +30 → -30 MHz" in out


def test_overclock_apply_xbar_pascal_direct_no_cancel() -> None:
    """A card whose relation attaches nothing to XBAR (Pascal/GTX16/RTX20):
    bit1 is pure Xbar → direct write, no bit3 park."""
    app = _oc_app(xbar_supported=True)
    controller = _adopt_relation(app)
    app.widgets["#sys-offset"] = SimpleNamespace(value="0")

    controller.handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    bits = {c[2]: c[3] for c in clk_calls}
    assert bits.get(1) == 60000
    assert -60000 not in bits.values()  # no SYS park without the edge


def test_overclock_apply_sys_writes_the_net_raw_without_an_edge() -> None:
    """The box holds the NET, not a delta: with no applied edge (10/16/20/
    Pascal) the Sys row IS its own record, so the box value lands raw —
    replacing a previously-applied offset rather than stacking on it."""
    app = _oc_app(xbar_supported=True)
    controller = _adopt_relation(app)
    app.native.bit3_current_khz = 10000  # +10 MHz already on bit3

    controller.handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    bit3 = next(c for c in clk_calls if c[2] == 3)
    assert bit3[3] == 30000  # the requested net, not current + requested
    out = app.action_outputs[0]
    assert "bit3 +10 → +30 MHz" in out
    assert "net SYS +30 MHz" in out


def test_overclock_apply_sys_resolves_the_net_against_its_parent() -> None:
    """With the driver's relation ({3: (1,)}) the Sys box value is a NET:
    own(bit3) := value − own(bit1), so +30 MHz with Xbar at +60 writes −30."""
    app = _oc_app(xbar_supported=True)
    controller = OverclockController(app)
    controller._on_clk_domain_mask_loaded(
        {"controllable_mask": "0x3FF"},
        "0x0000",
        _vftable_payload((1, 3)),
    )
    app.native.bit3_current_khz = 0
    app.widgets["#sys-offset"] = SimpleNamespace(value="30")

    controller.handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    bits = {c[2]: c[3] for c in clk_calls}
    assert bits.get(1) == 60000  # Xbar stays where the box says
    assert bits.get(3) == 30000 - 60000  # net SYS +30 resolved under XBAR +60
    assert "net SYS +30 MHz" in app.action_outputs[0]


def test_overclock_apply_host_resolves_the_net_against_its_parent() -> None:
    """The relation generalizes past bit3: once the payload says HOST rides
    XBAR (Ada's ext1), the Host box is a NET too — +50 MHz requested under
    Xbar +60 writes bit9 := −10, not +50. The edge comes off the payload:
    nothing about this card's generation is consulted."""
    app = _oc_app(xbar_supported=True)
    controller = OverclockController(app)
    controller._on_clk_domain_mask_loaded(
        {"controllable_mask": "0x3FF"},
        "0x0000",
        _vftable_payload((1, 9)),
    )
    app.widgets["#host-offset"] = SimpleNamespace(value="50")
    app.widgets["#sys-offset"] = SimpleNamespace(value="0")
    app.widgets["#msd-offset"] = SimpleNamespace(value="0")

    controller.handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    bits = {c[2]: c[3] for c in clk_calls}
    assert bits.get(1) == 60000  # Xbar stays where the box says
    assert bits.get(9) == 50000 - 60000  # net HOST +50 resolved under XBAR +60
    assert "net HOST +50 MHz" in app.action_outputs[0]


def test_overclock_fabric_relation_is_adopted_when_the_mask_read_fails() -> None:
    """The relation rides its own read: a mask poll that came back empty (a
    driver hiccup) must not throw the relation away with it."""
    app = _oc_app(xbar_supported=True)
    controller = OverclockController(app)

    controller._on_clk_domain_mask_loaded(None, "0x0000", _vftable_payload((1, 9)))

    assert controller._fabric_relation() == {9: (1,)}


def test_overclock_fabric_relation_read_off_another_card_is_not_used() -> None:
    """A relation describes the card it was read from: switch to a GPU the
    driver has not described (yet) and the relation goes back to UNKNOWN —
    the rows refuse to write — instead of carrying the old card's edges."""
    app = _oc_app(xbar_supported=True)
    controller = OverclockController(app)
    controller._on_clk_domain_mask_loaded(
        {"controllable_mask": "0x3FF"}, "0x0000", _vftable_payload((1, 9))
    )
    assert controller._fabric_relation() == {9: (1,)}

    app.selected_gpu_target = lambda: "0x0001"

    assert controller._fabric_relation() is None


def test_overclock_apply_refuses_the_rows_when_the_relation_is_unknown() -> None:
    """No answer for this card (an older pynvoc, a failed read): the fabric
    rows write NOTHING and say why. Their box values are NETS — written raw
    they would land each net a parent-term high, and there is no generation
    guess behind them any more. Core/mem are untouched by the relation and
    still apply."""
    app = _oc_app(xbar_supported=True)
    app.cache.clk_domain_mask = 0x3FF
    app.native.vftable_payload = None  # relation never arrived
    controller = OverclockController(app)

    controller.handle_button("oc-apply")

    assert not any(c[0] == "set_clk_domain_offset" for c in app.native.calls)
    assert OverclockController._FABRIC_UNKNOWN_MSG in app.action_outputs[0]
    assert any(c[0] == "set_clock_offset" for c in app.native.calls)  # core/mem


def test_overclock_reset_refuses_while_the_relation_is_unknown() -> None:
    """↺ drives the rows to net 0 — unresolved, it must not zero the raw bits
    (that is the drift the net model exists to prevent)."""
    app = _oc_app(xbar_supported=True)
    app.cache.clk_domain_mask = 0x3FF
    app.native.vftable_payload = None
    controller = OverclockController(app)

    assert (
        controller._reset_fabric_rows_action(app.native, "0x0000", {1: 0}, None)
        == OverclockController._FABRIC_UNKNOWN_MSG
    )
    assert not any(c[0] == "set_clk_domain_offset" for c in app.native.calls)

    # And the ↺ button routes there instead of the plain per-domain zeroing:
    # no frequency-plane write for a fabric bit, though the per-domain VOLT
    # planes (no parent term, not nets) still zero as they always did.
    controller.handle_button("oc-reset")

    freq = [
        c for c in app.native.calls if c[0] == "set_clk_domain_offset" and c[4] == 0
    ]
    assert not any(c[2] in (1, 3, 5, 9) for c in freq)
    assert any(
        OverclockController._FABRIC_UNKNOWN_MSG in out for out in app.action_outputs
    )
    # …and the rows keep their values: a reset that never reached the driver
    # must not make the boxes read 0.
    assert app.widgets["#xbar-offset"].value == "60"


def test_overclock_reset_oc_seeds_the_fabric_rows_it_reset() -> None:
    """↺ leaves the rows showing what the card now holds: the four fabric rows
    are readbacks (see _anchor_fabric_inputs), so the reset zeroes the boxes it
    just zeroed on the driver. A row parked on the mV plane is not a frequency
    target — its box shows the volt addend the same ↺ cleared. GUI parity:
    _reset_oc zeroes its page's widgets the same way."""
    app = _oc_app(xbar_supported=True)
    app.cache.clk_domain_mask = 0x3FF
    app.native.freq_domain_info_payload = {
        "controllable_mask": "0x3FF",
        "entries": [
            {"bit": 1, "value_modifiable": True, "values_kHz": [60000, 25000]},
            {"bit": 5, "value_modifiable": True, "values_kHz": [20000, 0]},
        ],
    }
    controller = _adopt_relation(app, (1, 3), (1, 5))
    controller._row_volt_mode["msd"] = True  # Msd row sits on the mV plane

    assert controller.handle_button("oc-reset") is True

    assert app.widgets["#xbar-offset"].value == "0"
    assert app.widgets["#sys-offset"].value == "0"
    assert app.widgets["#msd-offset"].value == "0.0"


def test_overclock_reset_one_fabric_row_parks_a_grandchild_at_its_net() -> None:
    """A domain riding the reset row is parked against the value that actually
    lands. Two levels down the solve must not subtract the parent term twice:
    resetting SYS (net 0, under XBAR +60) with MSD riding SYS keeps net SYS 0
    and net MSD 0 — bit5 := +60, not +120.
    (The single-row entry a VF-curve reset fires.)"""
    app = _oc_app(xbar_supported=True)
    app.native.freq_domain_info_payload = {
        "controllable_mask": "0x3FF",
        "entries": [
            {"bit": 1, "values_kHz": [60_000]},  # XBAR holds +60 …
            {"bit": 3, "values_kHz": [0]},  # … SYS own 0 (net +60)
            {"bit": 5, "values_kHz": [0]},  # … MSD own 0 (net +60 too)
        ],
    }

    msg = OverclockController._reset_fabric_row_action(
        app.native, "0x0000", "Sys", 3, {3: (1,), 5: (3,)}, 0, 1
    )

    freq = {
        c[2]: c[3]
        for c in app.native.calls
        if c[0] == "set_clk_domain_offset" and c[4] == 0  # frequency plane
    }
    assert freq[3] == -60_000  # net SYS := 0 while XBAR holds +60
    assert freq[5] == 60_000  # parked: own := net_old(MSD) − new own(SYS)
    assert "net Msd +0 MHz kept" in msg
    # Only the reset domain's own volt plane is cleared.
    volt = [
        c for c in app.native.calls if c[0] == "set_clk_domain_offset" and c[4] == 1
    ]
    assert [(c[2], c[3]) for c in volt] == [(3, 0)]


def test_overclock_apply_fabric_rows_are_idempotent() -> None:
    """Re-applying what the driver already holds writes nothing and says so:
    the rows are solved against the live plane, not blindly written."""
    app = _oc_app(xbar_supported=True)
    controller = _adopt_relation(app, (1, 3))
    app.native.freq_domain_info_payload = {
        "controllable_mask": "0x3FF",
        "entries": [
            {"bit": 1, "values_kHz": [60000]},  # XBAR +60 …
            {"bit": 3, "values_kHz": [-30000]},  # … with its SYS park in place
        ],
    }
    app.widgets["#msd-offset"] = SimpleNamespace(value="0")
    app.widgets["#host-offset"] = SimpleNamespace(value="0")

    controller.handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    assert not any(c[2] in (1, 3) for c in clk_calls)
    out = app.action_outputs[0]
    assert "Xbar net already +60 MHz — no write needed." in out
    assert "Sys net already +30 MHz — no write needed." in out


def test_overclock_apply_core_fallback_on_not_supported() -> None:
    """pstate20 returns -104 NotSupported → core offset falls back to
    ClkDomains bit0 (Gpc)."""
    app = _oc_app(xbar_supported=False)
    app.native.raise_on_set_clock = RuntimeError("NVAPI NotSupported -104")

    OverclockController(app).handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    # core → bit0, +100 MHz
    assert any(c[2] == 0 and c[3] == 100000 for c in clk_calls)
    assert "pstate20 -104 fallback bit0" in app.action_outputs[0]


def test_overclock_apply_mem_fallback_on_not_supported() -> None:
    """pstate20 -104 → mem offset falls back to ClkDomains bit2 (WRITE bit2 =
    显存 M, NOT the MEASURE bit2 which reads SYS)."""
    app = _oc_app(xbar_supported=False)
    app.native.raise_on_set_clock = RuntimeError("NVAPI NotSupported -104")

    OverclockController(app).handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    # mem → bit2, +200 MHz
    assert any(c[2] == 2 and c[3] == 200000 for c in clk_calls)
    assert "pstate20 -104 fallback bit2" in app.action_outputs[0]


def test_overclock_apply_msd_skipped_on_pascal() -> None:
    """Pascal: bit5 SET N/A → MSD row disabled even if the mask claims bit5."""
    app = _oc_app(
        xbar_supported=True,
        gpu_series="10 series desktop detected",
    )
    app.cache.clk_domain_mask = 0x3FF  # bit5 present in mask...

    ctrl = OverclockController(app)
    # Pascal MSD gate: mask has bit5 but _msd_supported() is False
    assert ctrl._msd_supported() is False

    ctrl.handle_button("oc-apply")
    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    # bit5 must NOT be written on Pascal
    assert not any(c[2] == 5 for c in clk_calls)


def test_overclock_apply_msd_written_on_non_pascal() -> None:
    """Non-Pascal with bit5 in mask → MSD offset writes bit5."""
    app = _oc_app(xbar_supported=True, gpu_series="40 series mobile detected")
    controller = _adopt_relation(app)
    app.cache.clk_domain_mask = 0x3FF

    controller.handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    assert any(c[2] == 5 and c[3] == 20000 for c in clk_calls)  # Msd +20 MHz


def test_overclock_apply_host_when_bit9_present() -> None:
    """Host offset writes bit9 when the controllable mask has bit9 (0x3FF)."""
    app = _oc_app(xbar_supported=True)
    controller = _adopt_relation(app)
    app.cache.clk_domain_mask = 0x3FF

    controller.handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    assert any(c[2] == 9 and c[3] == 10000 for c in clk_calls)  # Host +10 MHz


def test_overclock_apply_host_skipped_when_bit9_absent() -> None:
    """Mask 0xFF (no bit9) → Host offset skipped (bit9 not controllable)."""
    app = _oc_app(xbar_supported=True)
    controller = _adopt_relation(app)
    app.cache.clk_domain_mask = 0xFF

    controller.handle_button("oc-apply")

    clk_calls = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    assert not any(c[2] == 9 for c in clk_calls)


def test_overclock_apply_oc_includes_xbar_when_supported() -> None:
    app = _oc_app(xbar_supported=True)

    assert _adopt_relation(app, with_mask=False).handle_button("oc-apply") is True

    assert app.actions == ["apply overclock"]
    calls = app.native.calls
    assert calls == [
        ("set_clock_offset", "0x0000", "nvapi", "core", 100, "P0"),
        ("set_clock_offset", "0x0000", "nvapi", "memory", 200, "P0"),
        # The fabric rows are nets, so the apply snapshots the live plane once
        # before solving anything.
        ("query_private_freq_domain_info", "0x0000"),
        # Xbar write carries the explicit frequency-plane slot (10~40系 0).
        ("set_clk_domain_offset", "0x0000", 1, 60000, 0, None),
    ]
    out = app.action_outputs[0]
    assert "Successfully applied core offset 100 MHz." in out
    assert "Successfully applied memory offset 200 MHz." in out
    assert "Successfully applied Xbar offset +60 MHz" in out


def test_overclock_apply_oc_skips_xbar_when_unsupported() -> None:
    app = _oc_app(xbar_supported=False)

    OverclockController(app).handle_button("oc-apply")

    assert not any(c[0] == "set_clk_domain_offset" for c in app.native.calls)


def test_overclock_apply_oc_skips_xbar_under_nvml_backend() -> None:
    app = _oc_app(xbar_supported=True)
    app.widgets["#oc-api"] = SimpleNamespace(value="nvml")

    OverclockController(app).handle_button("oc-apply")

    assert not any(c[0] == "set_clk_domain_offset" for c in app.native.calls)


def test_overclock_xbar_supported_arch_heuristic() -> None:
    app = _oc_app(codename="AD107-B", gpu_architecture="Unknown:400:7:161")
    controller = OverclockController(app)
    assert controller.xbar_supported() is True

    # Pascal: live-verified Xbar offset target (2026-08-31) — now supported
    # via the chip code, the friendly name, and the marketing floor.
    app_gp = _oc_app(codename="GP104")
    assert OverclockController(app_gp).xbar_supported() is True
    app_pascal = _oc_app(gpu_architecture="Pascal")
    assert OverclockController(app_pascal).xbar_supported() is True
    app2 = _oc_app(gpu_name="NVIDIA GeForce GTX 1080")
    assert OverclockController(app2).xbar_supported() is True

    # Volta (server-card generation between P100 and T4) is allowed through.
    app_gv = _oc_app(codename="GV100")
    assert OverclockController(app_gv).xbar_supported() is True
    # Hopper (H100/H200/H800) is allowed through by chip code and friendly name.
    app_gh = _oc_app(codename="GH100")
    assert OverclockController(app_gh).xbar_supported() is True
    app_hopper = _oc_app(gpu_architecture="Hopper")
    assert OverclockController(app_hopper).xbar_supported() is True
    # 9-series and below stay hidden.
    app_980 = _oc_app(gpu_name="NVIDIA GeForce GTX 980")
    assert OverclockController(app_980).xbar_supported() is False

    app3 = _oc_app(gpu_name="NVIDIA GeForce RTX 4060 Laptop GPU")
    assert OverclockController(app3).xbar_supported() is True


def test_overclock_reset_oc_chain_resets_xbar_when_supported() -> None:
    app = _oc_app(xbar_supported=True)

    assert _adopt_relation(app, with_mask=False).handle_button("oc-reset") is True

    # MHz rows reset BOTH plane slots — no hidden volt offset survives.
    assert app.actions == [
        "reset core offset",
        "reset core volt offset",
        "reset memory offset",
        "reset memory volt offset",
        "reset xbar offset",
        "reset xbar volt offset",
    ]
    calls = app.native.calls
    assert ("set_clk_domain_offset", "0x0000", 1, 0, 0, None) in calls  # freq plane
    assert ("set_clk_domain_offset", "0x0000", 1, 0, 1, None) in calls  # volt plane
    assert ("set_clk_domain_offset", "0x0000", 0, 0, 1, None) in calls
    assert "Successfully applied Xbar offset +0 MHz" in "\n".join(app.logs)


def test_overclock_reset_oc_chain_skips_xbar_when_unsupported() -> None:
    app = _oc_app(xbar_supported=False)

    OverclockController(app).handle_button("oc-reset")

    assert app.actions == ["reset core offset", "reset memory offset"]
    assert not any(c[0] == "set_clk_domain_offset" for c in app.native.calls)


def test_overclock_reset_fabric_rows_reparks_a_child_left_off_the_plan() -> None:
    """↺ drives the MHz-plane rows to NET 0 in one joint plan. A related
    domain whose own row lives on the mV plane (Msd here) is NOT reset — so
    its record is re-parked at the net it was holding, instead of being
    dragged along by the XBAR write (the old write-0-to-every-coupling-bit
    reset did exactly that)."""
    app = _oc_app(xbar_supported=True)
    app.cache.clk_domain_mask = 0x3FF
    app.native.freq_domain_info_payload = {
        "controllable_mask": "0x3FF",
        "entries": [
            {"bit": 1, "values_kHz": [60000]},  # XBAR +60 …
            {"bit": 5, "values_kHz": [0]},  # … MSD riding it, own 0
        ],
    }
    controller = OverclockController(app)
    controller._on_clk_domain_mask_loaded(
        {"controllable_mask": "0x3FF"},
        "0x0000",
        _vftable_payload((1, 3), (1, 5)),
    )
    controller._row_volt_mode["msd"] = True  # Msd row is on the volt plane

    controller.handle_button("oc-reset")

    clk = [c for c in app.native.calls if c[0] == "set_clk_domain_offset"]
    freq = {c[2]: c[3] for c in clk if c[4] == 0}
    assert freq.get(1) == 0  # net XBAR → 0
    assert freq.get(3) == 0  # net SYS → 0
    assert freq.get(5) == 60000  # parked: own := net_old(MSD) − own(XBAR)
    assert "net MSD +60 MHz kept" in "\n".join(app.action_outputs)


def test_overclock_fabric_rows_anchor_at_the_drivers_nets_once_per_gpu() -> None:
    """Startup anchor (GUI parity): each row is seeded from the live plane as
    its NET — the domain's own record plus every parent's — exactly
    once per GPU, so a value typed before the next mask poll is never
    silently reverted."""
    app = _oc_app(xbar_supported=True)
    controller = OverclockController(app)
    relations = _vftable_payload((1, 3), (1, 9))
    data = {
        "controllable_mask": "0x3FF",
        "entries": [
            {"bit": 1, "values_kHz": [60000], "value_modifiable": True},
            {"bit": 3, "values_kHz": [-30000], "value_modifiable": True},
            {"bit": 9, "values_kHz": [-10000], "value_modifiable": True},
        ],
    }

    controller._on_clk_domain_mask_loaded(data, "0x0000", relations)

    assert app.widgets["#xbar-offset"].value == "60"
    assert app.widgets["#sys-offset"].value == "30"  # own −30 + XBAR +60
    assert app.widgets["#host-offset"].value == "50"  # own −10 + XBAR +60
    assert app.widgets["#msd-offset"].value == "20"  # no record → untouched

    app.widgets["#sys-offset"] = SimpleNamespace(value="77")
    controller._on_clk_domain_mask_loaded(data, "0x0000", relations)
    assert app.widgets["#sys-offset"].value == "77"  # anchored once per GPU


def test_overclock_unit_toggle_anchors_mv_at_live_plane_offset() -> None:
    """Toggling a row to mV seeds 0.0, then re-anchors at the record's live
    voltage-plane addend (values_kHz[volt_slot] is µV → 62500 µV = 62.5 mV)."""
    app = _oc_app(xbar_supported=True)
    app.cache.clk_domain_mask = 0x3FF
    app.native.freq_domain_info_payload = {
        "controllable_mask": "0x3FF",
        "entries": [
            {"bit": 0, "values_kHz": [15000, 62500]},  # slot0 kHz / slot1 µV
        ],
    }
    scheduled: list[object] = []
    app.native_service.submit_query = lambda job: scheduled.append(job)
    app.native_service.query_private_freq_domain_info = (
        app.native.query_private_freq_domain_info
    )
    controller = OverclockController(app)

    assert controller.handle_button("core-unit") is True

    toggle = app.widgets["#core-unit"]
    assert toggle.label == "mV"
    assert "volt" in toggle.classes
    assert app.widgets["#core-offset"].value == "0.0"  # seeded before anchor
    scheduled[0]()  # FakeApp.call_from_thread runs the callback inline
    assert app.widgets["#core-offset"].value == "62.5"

    # Toggling back: Core carries no frequency-plane anchor in this record
    # (its MHz source of truth is pstate20), so the MHz plane seeds 0. A
    # fabric row re-anchors at its live NET instead — see below.
    assert controller.handle_button("core-unit") is True
    assert toggle.label == "MHz"
    assert "volt" not in toggle.classes
    assert app.widgets["#core-offset"].value == "0"


def test_overclock_toggle_back_reanchors_a_fabric_row_at_the_drivers_net() -> None:
    """A fabric row's MHz value is a readback (see _anchor_fabric_inputs): the
    chip flip back from mV must land on the row's live NET, not 0 — a bare
    toggle-then-Apply that seeded 0 would write a net zero nobody asked for."""
    app = _oc_app(xbar_supported=True)
    app.cache.clk_domain_mask = 0x3FF
    app.native.freq_domain_info_payload = {
        "controllable_mask": "0x3FF",
        "entries": [
            # slot0 kHz / slot1 µV: XBAR +60, SYS's own record −20.
            {"bit": 1, "value_modifiable": True, "values_kHz": [60000, 0]},
            {"bit": 3, "value_modifiable": True, "values_kHz": [-20000, 0]},
        ],
    }
    scheduled: list[object] = []
    app.native_service.submit_query = lambda job: scheduled.append(job)
    app.native_service.query_private_freq_domain_info = (
        app.native.query_private_freq_domain_info
    )
    controller = _adopt_relation(app, (1, 3))  # SYS rides XBAR

    assert controller.handle_button("sys-unit") is True
    assert app.widgets["#sys-offset"].value == "0.0"  # seeded before the anchor
    scheduled[0]()  # FakeApp.call_from_thread runs the callback inline
    assert app.widgets["#sys-offset"].value == "0.0"  # volt slot is 0 µV

    assert controller.handle_button("sys-unit") is True
    assert app.widgets["#sys-offset"].value == "0"  # placeholder, not an anchor
    scheduled[1]()
    assert app.widgets["#sys-offset"].value == "40"  # own −20 + XBAR +60


def test_overclock_unit_toggle_ignores_stale_anchor_after_toggle_back() -> None:
    """An anchor readback in flight when the row toggles back to MHz must not
    overwrite the re-anchored input (epoch guard)."""
    app = _oc_app(xbar_supported=True)
    app.native.freq_domain_info_payload = {
        "controllable_mask": "0x3FF",
        "entries": [{"bit": 0, "values_kHz": [0, 62500]}],
    }
    scheduled: list[object] = []
    app.native_service.submit_query = lambda job: scheduled.append(job)
    app.native_service.query_private_freq_domain_info = (
        app.native.query_private_freq_domain_info
    )
    controller = OverclockController(app)

    controller.handle_button("core-unit")
    controller.handle_button("core-unit")  # back to MHz before the read lands
    scheduled[0]()

    assert app.widgets["#core-offset"].value == "0"


def test_overclock_apply_core_volt_plane_skips_pstate20() -> None:
    """mV mode is a DIRECT voltage-plane write: µV payload on the volt slot,
    no pstate20 path for that row (mem stays on the MHz path)."""
    app = _oc_app(xbar_supported=True)
    app.widgets["#core-offset"] = SimpleNamespace(value="12.5")
    controller = OverclockController(app)
    controller._row_volt_mode["core"] = True

    controller.handle_button("oc-apply")

    assert not any(
        c[0] == "set_clock_offset" and c[3] == "core" for c in app.native.calls
    )
    assert ("set_clk_domain_offset", "0x0000", 0, 12500, 1, None) in app.native.calls
    out = app.action_outputs[0]
    assert "Successfully applied Core volt offset +12.5 mV" in out
    assert "Successfully applied memory offset 200 MHz." in out


def test_overclock_apply_volt_blackwell_uses_shifted_slots() -> None:
    """Blackwell (GB*): the volt plane lives at slot 3 (freq moved to 2) —
    a slot-1 write there would land on the wrong record."""
    app = _oc_app(xbar_supported=True, codename="GB205")
    app.widgets["#core-offset"] = SimpleNamespace(value="-50")
    controller = OverclockController(app)
    controller._row_volt_mode["core"] = True

    controller.handle_button("oc-apply")

    assert ("set_clk_domain_offset", "0x0000", 0, -50000, 3, None) in app.native.calls
    assert controller._clk_volt_slot() == 3
    assert controller._clk_freq_slot() == 2


def test_overclock_apply_clamps_mv_into_plane_bounds() -> None:
    app = _oc_app(xbar_supported=True)
    app.widgets["#mem-offset"] = SimpleNamespace(value="9999")
    controller = OverclockController(app)
    controller._row_volt_mode["mem"] = True

    controller.handle_button("oc-apply")

    assert ("set_clk_domain_offset", "0x0000", 2, 300000, 1, None) in app.native.calls


def test_overclock_apply_rejects_invalid_mv_value() -> None:
    app = _oc_app(xbar_supported=True)
    app.widgets["#core-offset"] = SimpleNamespace(value="abc")
    controller = OverclockController(app)
    controller._row_volt_mode["core"] = True

    assert controller.handle_button("oc-apply") is True

    assert app.actions == []  # nothing dispatched
    assert any("Invalid core volt offset" in m for m in app.logs)


def test_overclock_reset_mixed_planes_footprint() -> None:
    """Reset OC with core on mV, everything else MHz: the mV row zeroes ONLY
    its volt plane (public pstate20 reset skipped); MHz rows zero both plane
    slots.

    The four fabric rows share one plan (they are nets of a related group),
    so they are dispatched — and labelled — as one action."""
    app = _oc_app(xbar_supported=True)
    app.cache.clk_domain_mask = 0x3FF
    controller = OverclockController(app)
    controller._row_volt_mode["core"] = True

    controller.handle_button("oc-reset")

    actions = app.actions
    assert "reset core volt offset" in actions
    assert "reset core offset" not in actions  # no public write for the mV row
    assert "reset memory offset" in actions
    assert "reset memory volt offset" in actions
    assert "reset xbar/sys/msd/host offset" in actions
    assert "reset xbar volt offset" in actions

    calls = app.native.calls
    assert not any(c[0] == "set_clock_offset" and c[3] == "core" for c in calls)
    clk = [c for c in calls if c[0] == "set_clk_domain_offset"]
    assert ("set_clk_domain_offset", "0x0000", 0, 0, 1, None) in clk  # core volt only
    assert not any(c[2] == 0 and c[4] == 0 for c in clk)  # core freq slot untouched
    # mem (MHz): public pstate20 reset covers the freq plane; volt zero rides.
    assert ("set_clock_offset", "0x0000", "nvapi", "memory", 0, "P0") in calls
    assert ("set_clk_domain_offset", "0x0000", 2, 0, 1, None) in clk


def test_overclock_unit_toggles_gated_on_capability_and_mask() -> None:
    """Toggles are capability-gated (Pascal+ for Core/Mem/Xbar) and mask-gated
    per row (Sys bit3 / Msd bit5 / Host bit9)."""
    app = _oc_app(gpu_name="NVIDIA GeForce GTX 980")  # pre-Pascal
    controller = OverclockController(app)
    controller._prime_unit_toggles()
    assert all(app.widgets[f"#{n}-unit"].disabled for n in controller._UNIT_ROWS)

    app2 = _oc_app(xbar_supported=True)
    app2.cache.clk_domain_mask = 0x2  # bit1 only — no Sys/Msd/Host
    controller2 = OverclockController(app2)
    controller2._prime_unit_toggles()
    assert app2.widgets["#core-unit"].disabled is False
    assert app2.widgets["#xbar-unit"].disabled is False
    assert app2.widgets["#sys-unit"].disabled is True
    assert app2.widgets["#msd-unit"].disabled is True
    assert app2.widgets["#host-unit"].disabled is True


def test_overclock_gpu_switch_drops_previous_part_state() -> None:
    """Maxwell → modern switch: the cached info/settings/ClkDomains mask and
    any standing mV plane mode from the old card must not leak into the new
    part's rows — on_gpu_changed clears them and re-primes at defaults."""
    app = _oc_app(xbar_supported=True, codename="GP104")
    app.cache.clk_domain_mask = 0x3FF
    app.cache.settings = {"core_clock_current": 150}
    app.widgets["#core-offset"] = SimpleNamespace(value="150")
    controller = OverclockController(app)
    controller._row_volt_mode["core"] = True
    app.widgets["#core-unit"].label = "mV"
    app.widgets["#core-unit"].classes.add("volt")

    controller.on_gpu_changed()

    assert app.cache.info == {}
    assert app.cache.settings == {}
    assert app.cache.clk_domain_mask is None
    assert not any(controller._row_volt_mode.values())
    toggle = app.widgets["#core-unit"]
    assert toggle.label == "MHz"
    assert "volt" not in toggle.classes
    # Re-primed from the cleared cache: the old card's +150 offset is gone.
    assert app.widgets["#core-offset"].value == "0"


def test_overclock_power_units_follow_backend_and_legacy() -> None:
    """Power pane unit labels: Power Limit follows #power-api (NVAPI % /
    NVML W), Thermal Limit is C, Voltage Boost is % on the modern boost
    path and mV on the legacy Overvolt delta path."""
    app = _oc_app()
    for uid in ("#power-limit-unit", "#thermal-limit-unit", "#voltage-boost-unit"):
        app.widgets[uid] = FakeLabel()
    controller = OverclockController(app)

    controller._prime_power_units()
    assert app.widgets["#power-limit-unit"].text == "%"
    assert app.widgets["#thermal-limit-unit"].text == "C"
    assert app.widgets["#voltage-boost-unit"].text == "%"

    controller.on_power_api_changed("nvml")
    assert app.widgets["#power-limit-unit"].text == "W"
    controller.on_power_api_changed("nvapi")
    assert app.widgets["#power-limit-unit"].text == "%"

    app.cache.info = {"is_legacy_voltage": True}
    controller._prime_power_units()
    assert app.widgets["#voltage-boost-unit"].text == "mV"


class FakeLabel:
    def __init__(self) -> None:
        self.text = ""

    def update(self, text: str) -> None:
        self.text = text


def test_overclock_apply_limits_routes_legacy_overvolt() -> None:
    app = _oc_app(is_legacy_voltage=True)

    assert OverclockController(app).handle_button("limits-apply") is True

    assert app.native.calls == [
        ("set_power_limit", "0x0000", "nvapi", 110),
        ("set_thermal_limit", "0x0000", 88),
        ("set_legacy_voltage_delta", "0x0000", 25000, "P0"),
    ]


def test_overclock_is_legacy_voltage_heuristic() -> None:
    app = _oc_app(gpu_name="NVIDIA GeForce GTX 970")
    assert OverclockController(app).is_legacy_voltage() is True

    app2 = _oc_app(gpu_name="NVIDIA GeForce RTX 4060 Laptop GPU")
    assert OverclockController(app2).is_legacy_voltage() is False

    app3 = _oc_app(codename="GM204")
    assert OverclockController(app3).is_legacy_voltage() is True


def test_overclock_mobile_limits_anchor_tgp_at_power_wall() -> None:
    """The TGP input anchors at the actually-effective power wall
    (power_limit_w = min of requested TGP and the active D-Notifier cap,
    nvidia-smi's PPAB Ceiling "Current") — not at the VBIOS default, which
    made the input jump to a value that is neither the old nor the new real
    wall after a D-Notifier apply/reset."""
    app = _oc_app(is_mobile=True)
    app.widgets["#mobile-dnotifier"] = SimpleNamespace(
        value=2, set_options=lambda _opts: None
    )
    controller = OverclockController(app)

    controller._on_mobile_limits(
        "0x0000",
        {
            "tgp": {
                "policy_index": 2,
                "min_watt": 5.0,
                "default_watt": 100.0,
                "max_watt": 140.0,
            },
            "dnotifier": {
                "active": "D2",
                "levels": [
                    {"level": "D1", "watts": None},
                    {"level": "D2", "watts": 55.0},
                ],
            },
            "temp_policies": [],
            "volt_rail": None,
            "power_limit_w": 55.0,
        },
    )

    assert app.widgets["#mobile-tgp"].value == "55"


def test_overclock_mobile_apply_includes_volt_limit() -> None:
    app = _oc_app(is_mobile=True)
    controller = OverclockController(app)
    controller._volt_limit_supported = True
    controller._volt_limit_range = (300.0, 1100.0)
    controller._volt_rail_bit = 0

    assert controller.handle_button("mobile-apply") is True

    assert ("set_volt_rail_target", "0x0000", 0, 1050.0, None) in app.native.calls
    assert "Successfully applied Volt Limit 1050 mV" in app.action_outputs[0]


def test_overclock_mobile_apply_clamps_volt_limit_to_walls() -> None:
    app = _oc_app(is_mobile=True)
    app.widgets["#mobile-volt-limit"] = SimpleNamespace(value="1500")
    controller = OverclockController(app)
    controller._volt_limit_supported = True
    controller._volt_limit_range = (300.0, 1100.0)

    controller.handle_button("mobile-apply")

    assert ("set_volt_rail_target", "0x0000", 0, 1100.0, None) in app.native.calls


def test_overclock_mobile_apply_skips_volt_limit_when_unavailable() -> None:
    app = _oc_app(is_mobile=True)
    controller = OverclockController(app)

    controller.handle_button("mobile-apply")

    assert not any(c[0] == "set_volt_rail_target" for c in app.native.calls)


def test_overclock_volt_limit_bounds_from_p0_walls() -> None:
    bounds = OverclockController._volt_limit_bounds_from_p0({
        "vbios_wall_uV": 1_085_000,
        "vrm_max_wall_uV": 1_100_000,
        "effective_wall_uV": 1_060_000,
    })
    # min(VBIOS, VRM) = 1085 mV snapped down to the 2.5 mV grid; position
    # 1060 mV is already on-grid.
    assert bounds == (300.0, 1085.0, 1060.0)

    # No walls reported → 1200 mV fallback; no effective wall → sit at max.
    assert OverclockController._volt_limit_bounds_from_p0({}) == (
        300.0,
        1200.0,
        1200.0,
    )


def test_overclock_resolve_volt_rail_bit() -> None:
    assert (
        OverclockController._resolve_volt_rail_bit({
            "rail_descriptors": [{"rail_bit": 2}],
        })
        == 2
    )
    assert OverclockController._resolve_volt_rail_bit({"rail_mask": "0x5"}) == 0
    assert OverclockController._resolve_volt_rail_bit({"rail_mask": "0x8"}) == 3
    assert OverclockController._resolve_volt_rail_bit({}) == 0


def test_overclock_format_volt_rail_result_messages() -> None:
    assert (
        OverclockController._format_volt_rail_result(
            1050.0, {"applied": True, "effective_wall_uV": 1_045_000}
        )
        == "Successfully applied Volt Limit 1050 mV (effective wall 1045 mV)."
    )
    assert (
        OverclockController._format_volt_rail_result(1050.0, {"supported": False})
        == "Volt-rail target not supported by this driver."
    )
    assert (
        OverclockController._format_volt_rail_result(1050.0, {"applied": True})
        == "Successfully applied Volt Limit 1050 mV."
    )


class _RecordingPlt(_FakePlt):
    """_FakePlt that records vline coordinates for assertion."""

    def __init__(self) -> None:
        super().__init__()
        self.vlines: list[float] = []
        self.texts: list[str] = []

    def vline(self, coordinate, color=None, xside=None) -> None:
        self.vlines.append(float(coordinate))

    def text(self, text, *args, **kwargs) -> None:
        self.texts.append(str(text))


def _vfcurve_controller_with_plot() -> tuple[VFCurveController, _RecordingPlt]:
    app = FakeApp()
    app.widgets = _selector_widgets()
    plt = _RecordingPlt()
    app.widgets["#vf-plot"] = SimpleNamespace(
        plt=plt, refresh=lambda: None, size=SimpleNamespace(width=100)
    )
    controller = VFCurveController(app)
    controller._curves = {
        "gpc": CurveData(
            "gpc",
            voltages=[700.0, 800.0, 900.0, 1000.0, 1100.0],
            frequencies=[1400.0, 1500.0, 1600.0, 1700.0, 1800.0],
            defaults=[1400.0, 1500.0, 1600.0, 1700.0, 1800.0],
        )
    }
    controller._curve_visible = {"gpc": True}
    controller._active_curve = "gpc"
    app.native_service.submit_query = lambda job: None
    return controller, plt


def test_vfcurve_render_plot_draws_p0_boundary_vlines() -> None:
    controller, plt = _vfcurve_controller_with_plot()
    # Inject cached P0 bounds directly (as if a query had landed).
    controller._p0_bounds = {
        "min_hold_uV": 625_000,
        "effective_wall_uV": 1_005_000,
        "vbios_wall_uV": 0,
        "vrm_max_wall_uV": 1_200_000,
    }

    controller.render_plot()

    # floor (625), ceiling (1200), effective (1005) — three vlines.
    assert 625.0 in plt.vlines
    assert 1200.0 in plt.vlines
    assert 1005.0 in plt.vlines
    assert len(plt.vlines) == 3
    # Blue workable-region bar: a full-block-only text on the bottom row.
    # Band 625→1200 mV over an x-range of ~700→1125 mV on a ~94-col plot
    # area ≈ 50+ columns.
    bars = [t for t in plt.texts if t and set(t) == {"█"}]
    assert len(bars) == 1
    assert len(bars[0]) >= 50


def test_vfcurve_render_plot_gpc_live_point_uses_rail_voltage() -> None:
    """GPC crosshair voltage is the rail current (dashboard sweep's
    rail_volts), NOT the status setpoint — one true source for every
    curve (status 900 mV pinned vs rail 915 mV live-observed)."""
    controller, plt = _vfcurve_controller_with_plot()
    controller.app.cache.status = {"voltage_mv": 900.0, "gpu_clock_mhz": 1600.0}
    controller.app.cache.rail_volts = [("GPC", 915.0), ("MSVDD", 655.5)]

    controller.render_plot()

    live = [call for call in plt.scatter_calls if call[1].get("label") == "Live Point"]
    assert len(live) == 1
    assert live[0][0][0] == [915.0]  # rail current, not the 900 setpoint


def test_vfcurve_render_plot_gpc_live_point_falls_back_to_status() -> None:
    """No rail reading yet (family absent / first tick) → status voltage."""
    controller, plt = _vfcurve_controller_with_plot()
    controller.app.cache.status = {"voltage_mv": 900.0, "gpu_clock_mhz": 1600.0}
    controller.app.cache.rail_volts = None

    controller.render_plot()

    live = [call for call in plt.scatter_calls if call[1].get("label") == "Live Point"]
    assert len(live) == 1
    assert live[0][0][0] == [900.0]


def test_vfcurve_render_plot_skips_p0_vlines_when_absent() -> None:
    controller, plt = _vfcurve_controller_with_plot()
    controller._p0_bounds = None

    controller.render_plot()

    # No P0 vlines (the live-point/lock vlines may still be present; the P0
    # set is empty here because no bounds are cached).
    assert 625.0 not in plt.vlines
    assert 1200.0 not in plt.vlines


def test_vfcurve_ensure_p0_bounds_caches_per_gpu() -> None:
    app = FakeApp()
    app.widgets = _selector_widgets()
    controller = VFCurveController(app)
    submitted: list[object] = []
    app.native_service.submit_query = lambda job: submitted.append(job)
    app.native_service.query_volt_rails = lambda gpu: {
        "p0": {
            "min_hold_uV": 625_000,
            "effective_wall_uV": 1_005_000,
            "vbios_wall_uV": 0,
            "vrm_max_wall_uV": 1_200_000,
        }
    }

    controller._ensure_p0_bounds("GPU0")
    assert len(submitted) == 1
    submitted[0]()  # run worker → _on_p0_bounds_loaded
    assert controller._p0_bounds is not None

    # Same GPU again → cache hit, no new submission.
    controller._ensure_p0_bounds("GPU0")
    assert len(submitted) == 1


# ── Fan pane verdict: fanless server cards (is_server + NVML count) ──


def _overclock_controller_with_fan_panes() -> tuple[OverclockController, FakeApp]:
    app = FakeApp()
    fan_controls = SimpleNamespace(disabled=False)
    fan_actions = SimpleNamespace(disabled=False)
    app.widgets["#fan-controls"] = fan_controls
    app.widgets["#fan-actions"] = fan_actions
    return OverclockController(app), app


def test_overclock_is_server_flag() -> None:
    controller, app = _overclock_controller_with_fan_panes()
    assert controller.is_server() is False
    app.cache.info["is_server"] = True
    assert controller.is_server() is True


def test_overclock_fan_surface_count_zero_disables_pane() -> None:
    controller, app = _overclock_controller_with_fan_panes()
    gpu = app.selected_gpu_target()  # FakeApp reports "0x0000"
    controller._on_fan_surface(gpu, {"count": 0})
    assert gpu in controller._fanless_gpus
    assert gpu not in controller._fanned_gpus
    assert app.widgets["#fan-controls"].disabled is True
    assert app.widgets["#fan-actions"].disabled is True


def test_overclock_fan_surface_count_positive_re_enables() -> None:
    """ServerLovelace L40/L4 carry fans: count ≥ 1 re-enables the pane and
    waives the is_server classification."""
    controller, app = _overclock_controller_with_fan_panes()
    gpu = app.selected_gpu_target()
    app.cache.info["is_server"] = True
    controller._on_fan_surface(gpu, {"count": 0})
    assert app.widgets["#fan-controls"].disabled is True

    controller._on_fan_surface(gpu, {"count": 2})
    assert gpu in controller._fanned_gpus
    assert gpu not in controller._fanless_gpus
    assert app.widgets["#fan-controls"].disabled is False


def test_overclock_prime_inputs_greys_pane_for_server_gpu() -> None:
    """The synchronous is_server classification greys the pane immediately,
    no fan query needed (the async load only refines it)."""
    controller, app = _overclock_controller_with_fan_panes()
    # Minimal input surface for prime_inputs (it seeds every field before the
    # fan-verdict block).
    for selector in (
        "#core-offset",
        "#mem-offset",
        "#power-limit",
        "#thermal-limit",
        "#voltage-boost",
        "#core-clock-min",
        "#core-clock-max",
        "#mem-clock-min",
        "#mem-clock-max",
    ):
        app.widgets.setdefault(selector, SimpleNamespace(value="0"))
    app.widgets.setdefault("#fan-level", SimpleNamespace(value="30"))
    app.cache.info["is_server"] = True

    controller.prime_inputs()

    assert app.widgets["#fan-controls"].disabled is True
    assert app.widgets["#fan-actions"].disabled is True


def test_overclock_fan_surface_stale_gpu_ignored() -> None:
    """A fan verdict landing after a GPU switch must not re-verdict the
    newly selected card."""
    controller, app = _overclock_controller_with_fan_panes()
    # FakeApp.selected_gpu_target returns "GPU0"; simulate the switch by
    # having the callback carry a different gpu.
    controller._on_fan_surface("GPU1", {"count": 0})
    assert "GPU1" not in controller._fanless_gpus
    assert app.widgets["#fan-controls"].disabled is False


# ── VF curve: per-curve VoltRails rail selection (P100 HBM / 50-series) ──


_P100_RAIL0 = {
    "rail_bit": 0,
    "current_uV": 675_000,
    "target_wall_uV": 1_131_250,
    "effective_wall_uV": 1_125_000,
    "vbios_wall_uV": 0,
    "vrm_max_wall_uV": 1_125_000,
    "min_hold_uV": 675_000,
}
_P100_RAIL1 = {
    "rail_bit": 1,
    "current_uV": 681_250,
    "target_wall_uV": 1_018_750,
    "effective_wall_uV": 1_018_750,
    "vbios_wall_uV": 0,
    "vrm_max_wall_uV": 1_125_000,
    "min_hold_uV": 681_250,
}


def test_vfcurve_multirail_mem_curve_uses_hbm_rail_vlines() -> None:
    controller, plt = _vfcurve_controller_with_plot()
    controller._p0_bounds = dict(_P100_RAIL0)
    controller._p0_bounds_by_rail = {0: _P100_RAIL0, 1: _P100_RAIL1}
    controller._active_curve = "mem"

    controller.render_plot()

    # floor 681.25 / ceiling 1125.0 / effective 1018.75 — all rail-1 (HBM).
    assert 681.25 in plt.vlines
    assert 1125.0 in plt.vlines
    assert 1018.75 in plt.vlines


def test_vfcurve_multirail_gpc_curve_uses_primary_rail_vlines() -> None:
    controller, plt = _vfcurve_controller_with_plot()
    controller._p0_bounds = dict(_P100_RAIL0)
    controller._p0_bounds_by_rail = {0: _P100_RAIL0, 1: _P100_RAIL1}
    controller._active_curve = "gpc"

    controller.render_plot()

    assert 675.0 in plt.vlines  # rail-0 floor
    assert 1125.0 in plt.vlines
    assert 1018.75 not in plt.vlines  # the MEM rail's effective stays hidden


def test_vfcurve_on_p0_bounds_loaded_builds_rail_map() -> None:
    app = FakeApp()
    app.widgets = _selector_widgets()
    controller = VFCurveController(app)
    controller._p0_bounds_gpu = "GPU0"
    controller._curves = {}
    app.widgets["#vf-plot"] = SimpleNamespace(plt=_RecordingPlt(), refresh=lambda: None)

    controller._on_p0_bounds_loaded(
        "GPU0", {"p0": _P100_RAIL0, "p0_rails": [_P100_RAIL0, _P100_RAIL1]}
    )

    assert controller._p0_bounds_by_rail.keys() == {0, 1}
    assert controller._active_p0_bounds()["min_hold_uV"] == 675_000
    controller._active_curve = "mem"
    assert controller._active_p0_bounds()["min_hold_uV"] == 681_250


def test_vfcurve_single_rail_falls_back_to_primary_for_mem() -> None:
    controller, plt = _vfcurve_controller_with_plot()
    single = {
        "rail_bit": 0,
        "min_hold_uV": 625_000,
        "effective_wall_uV": 1_005_000,
        "vbios_wall_uV": 0,
        "vrm_max_wall_uV": 1_200_000,
    }
    controller._p0_bounds = dict(single)
    controller._p0_bounds_by_rail = {0: single}
    controller._active_curve = "mem"

    assert controller._active_p0_bounds()["min_hold_uV"] == 625_000


class _FakeSelect:
    def __init__(self, value) -> None:
        self.value = value
        self.options: list | None = None

    def set_options(self, options) -> None:
        self.options = list(options)


def _overclock_controller_with_fan_selects() -> tuple[
    OverclockController, FakeApp, dict
]:
    controller, app = _overclock_controller_with_fan_panes()
    widgets = {
        "#fan-id": _FakeSelect("all"),
        "#fan-policy": _FakeSelect("continuous"),
        "#fan-level": _FakeSelect("60"),
    }
    app.widgets.update(widgets)
    return controller, app, widgets


def test_overclock_fan_surface_modern_keeps_continuous_policy() -> None:
    """Modern cards answer the NVAPI cooler family too (1650 Super / A4000
    count=1 live) — the policy dropdown must stay continuous/manual
    (regression: every fanned GPU was flagged legacy from the NVML count
    alone)."""
    controller, app, widgets = _overclock_controller_with_fan_selects()
    gpu = app.selected_gpu_target()
    controller._on_fan_surface(gpu, {"count": 1, "current_percent": 33}, {"count": 1})
    # Modern coolers ignore `manual` on the NVAPI path — continuous plus the
    # ClientFanPolicies curve mode.
    assert widgets["#fan-policy"].options == [
        ("contin.", "continuous"),
        ("curve", "curve"),
    ]
    assert widgets["#fan-policy"].value == "continuous"


def test_overclock_fan_surface_legacy_signature_restricts_policy() -> None:
    """GT730 signature: NVML sees the fan while the private NVAPI cooler
    family reports zero — policy dropdown restricted to default/manual and
    the continuous selection remapped to manual."""
    controller, app, widgets = _overclock_controller_with_fan_selects()
    gpu = app.selected_gpu_target()
    controller._on_fan_surface(gpu, {"count": 1, "current_percent": 40}, {"count": 0})
    assert widgets["#fan-policy"].options == [
        ("default", "default"),
        ("manual", "manual"),
    ]
    assert widgets["#fan-policy"].value == "manual"


def test_overclock_fan_surface_missing_nvapi_answer_counts_legacy() -> None:
    """No NVAPI cooler answer (old deployed pyd / transient error) is
    treated conservatively as legacy."""
    controller, app, widgets = _overclock_controller_with_fan_selects()
    gpu = app.selected_gpu_target()
    controller._on_fan_surface(gpu, {"count": 1, "current_percent": 40}, None)
    assert widgets["#fan-policy"].options == [
        ("default", "default"),
        ("manual", "manual"),
    ]
    assert widgets["#fan-policy"].value == "manual"


def test_overclock_fan_surface_verdict_flips_between_gpus() -> None:
    """The shared Fan pane must re-verdict BOTH ways on GPU switch: legacy
    card → modern card restores the continuous/manual policy list."""
    controller, app, widgets = _overclock_controller_with_fan_selects()
    gpu = app.selected_gpu_target()
    controller._on_fan_surface(gpu, {"count": 1, "current_percent": 40}, {"count": 0})
    assert widgets["#fan-policy"].value == "manual"
    controller._on_fan_surface(gpu, {"count": 1, "current_percent": 35}, {"count": 1})
    assert widgets["#fan-policy"].options == [
        ("contin.", "continuous"),
        ("curve", "curve"),
    ]
    # "manual" is not offered on modern NVAPI coolers — the carried-over
    # selection normalizes back to continuous.
    assert widgets["#fan-policy"].value == "continuous"


# ── Fan-curve editor (policy=curve) ────────────────────────────────────────


class _CurveEditorStub:
    """#fan-curve-editor stand-in: records TCSS visibility-class flips and
    the disabled cascade, mirroring FakePanel + the pane-grey path."""

    def __init__(self) -> None:
        self.classes: set[str] = set()
        self.disabled = False

    def add_class(self, class_name: str) -> None:
        self.classes.add(class_name)

    def remove_class(self, class_name: str) -> None:
        self.classes.discard(class_name)

    def has_class(self, class_name: str) -> bool:
        return class_name in self.classes


class _SlotLabelStub:
    def __init__(self) -> None:
        self.text: str | None = None

    def update(self, text: str) -> None:
        self.text = text


_FAN_CURVE_TABLE = {
    "curves": [
        {
            "index": 0,
            "points": [
                {"temp_c": 40, "rpm": 800},
                {"temp_c": 60, "rpm": 1600},
                {"temp_c": 75, "rpm": 2400},
            ],
        },
        {
            "index": 1,
            "points": [
                {"temp_c": 30, "rpm": 500},
                {"temp_c": 50, "rpm": 1200},
                {"temp_c": 80, "rpm": 3000},
            ],
        },
    ]
}


def _overclock_controller_with_curve_editor() -> tuple[
    OverclockController, FakeApp, dict
]:
    controller, app = _overclock_controller_with_fan_panes()
    editor = _CurveEditorStub()
    slot_label = _SlotLabelStub()
    stop_button = SimpleNamespace(label="Fan Stop: —")
    widgets: dict[str, object] = {
        "#fan-curve-editor": editor,
        "#fan-curve-slot": slot_label,
        "#fan-curve-stop": stop_button,
        "#fan-id": _FakeSelect("all"),
        "#fan-api": _FakeSelect("nvapi"),
        "#fan-level": _FakeSelect("60"),
        "#fan-policy": _FakeSelect("continuous"),
    }
    for i in range(3):
        widgets[f"#fan-curve-t{i}"] = SimpleNamespace(value="")
        widgets[f"#fan-curve-r{i}"] = SimpleNamespace(value="")
        widgets[f"#fan-curve-p{i}"] = SimpleNamespace(value="", disabled=False)
    app.widgets.update(widgets)
    # Readbacks (Set/Reset Curve tails, background reloads) answer with the
    # fixture table so the synchronous FakeApp flows stay deterministic.
    app.native.fan_curve_payload = _FAN_CURVE_TABLE
    app.native_service = SimpleNamespace(
        action_state=SimpleNamespace(running=False),
        query_fan_curve=lambda gpu: app.native.query_fan_curve(gpu),
    )
    return controller, app, widgets


def test_fan_curve_policy_change_toggles_editor_visibility() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    # Stub the background load so the visibility test stays synchronous.
    loads: list[bool] = []
    controller._load_fan_curve_table = lambda force=False: loads.append(force)  # type: ignore[method-assign]

    controller.on_fan_policy_changed("curve")
    assert app.widgets["#fan-curve-editor"].has_class("curve-visible")
    assert loads == [False]

    controller.on_fan_policy_changed("continuous")
    assert not app.widgets["#fan-curve-editor"].has_class("curve-visible")


def test_fan_curve_surface_verdict_retracts_editor_on_legacy() -> None:
    """A GPU switch to a legacy card drops `curve` from the policy options —
    the editor must retract even though the dropdown still carried curve."""
    controller, app, widgets = _overclock_controller_with_curve_editor()
    controller._show_curve_editor(True)
    assert app.widgets["#fan-curve-editor"].has_class("curve-visible")

    widgets["#fan-policy"].value = "curve"
    controller._on_fan_surface(
        app.selected_gpu_target(), {"count": 1, "current_percent": 40}, {"count": 0}
    )
    assert widgets["#fan-policy"].value == "manual"
    assert not app.widgets["#fan-curve-editor"].has_class("curve-visible")


def test_fan_curve_loaded_fills_table_and_pwm_mirror() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._cooler_max_rpm = 4000

    controller._on_fan_curve_loaded(app.selected_gpu_target(), _FAN_CURVE_TABLE)

    assert app.widgets["#fan-curve-t0"].value == "40"
    assert app.widgets["#fan-curve-r0"].value == "800"
    assert app.widgets["#fan-curve-p0"].value == "20"  # 800/4000
    assert app.widgets["#fan-curve-p2"].value == "60"  # 2400/4000
    assert app.widgets["#fan-curve-slot"].text == "Curve 0"
    assert app.widgets["#fan-curve-p0"].disabled is False


def test_fan_curve_loaded_na_when_surface_missing() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()

    controller._on_fan_curve_loaded(app.selected_gpu_target(), None)

    assert app.widgets["#fan-curve-t0"].value == ""
    assert app.widgets["#fan-curve-r0"].value == ""
    assert app.widgets["#fan-curve-p0"].value == "—"
    assert app.widgets["#fan-curve-p0"].disabled is True


def test_fan_curve_loaded_stale_gpu_ignored() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._on_fan_curve_loaded("GPU1", _FAN_CURVE_TABLE)
    # Nothing filled — the load raced a GPU switch.
    assert app.widgets["#fan-curve-t0"].value == ""
    assert controller._curve_loaded_gpu != "GPU1"


def test_fan_curve_set_button_parses_and_calls_native() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._cooler_max_rpm = 4000
    controller._on_fan_curve_loaded(app.selected_gpu_target(), _FAN_CURVE_TABLE)

    assert controller.handle_button("fan-curve-set") is True

    assert app.actions == ["set fan curve"]
    set_calls = [c for c in app.native.calls if c[0] == "set_fan_curve"]
    assert set_calls == [
        ("set_fan_curve", "0x0000", 0, [(40, 800), (60, 1600), (75, 2400)], True, None)
    ]
    # The readback refreshed the table from the driver (fan-stop state kept).
    assert app.widgets["#fan-curve-t0"].value == "40"


def test_fan_curve_set_rejects_non_monotonic_points() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._cooler_max_rpm = 4000
    controller._on_fan_curve_loaded(app.selected_gpu_target(), _FAN_CURVE_TABLE)
    # Second point below the first RPM → driver would answer -5.
    app.widgets["#fan-curve-r1"].value = "700"

    assert controller.handle_button("fan-curve-set") is True

    assert app.actions == []
    assert not any(call[0] == "set_fan_curve" for call in app.native.calls)
    assert any("strictly increasing" in line for line in app.logs)


def test_fan_curve_set_rejects_non_integer_input() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._on_fan_curve_loaded(app.selected_gpu_target(), _FAN_CURVE_TABLE)
    app.widgets["#fan-curve-t2"].value = "abc"

    assert controller.handle_button("fan-curve-set") is True

    assert app.actions == []
    assert any("must be integers" in line for line in app.logs)


def test_fan_curve_set_passes_fan_id_scoping() -> None:
    """The fan dropdown scopes the policy switch / pin clear (the curve
    table itself is per-GPU)."""
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._cooler_max_rpm = 4000
    controller._on_fan_curve_loaded(app.selected_gpu_target(), _FAN_CURVE_TABLE)
    app.widgets["#fan-id"].value = "1"

    controller.handle_button("fan-curve-set")

    set_calls = [c for c in app.native.calls if c[0] == "set_fan_curve"]
    assert set_calls == [
        ("set_fan_curve", "0x0000", 0, [(40, 800), (60, 1600), (75, 2400)], True, "1")
    ]


def test_fan_curve_next_cycles_slot_and_reloads() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    loads: list[bool] = []
    controller._load_fan_curve_table = lambda force=False: loads.append(force)  # type: ignore[method-assign]

    controller.handle_button("fan-curve-next")

    assert controller._curve_slot == 1
    assert app.widgets["#fan-curve-slot"].text == "Curve 1"
    assert loads == [True]

    controller._curve_slot = 3
    controller.handle_button("fan-curve-next")
    assert controller._curve_slot == 0


def test_fan_curve_next_reloads_driver_points() -> None:
    """The fill path keys off the active slot: after Next Curve the slot-1
    points land in the inputs (the button test covers cycling + reload
    scheduling; this pins the content without racing the worker thread)."""
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._cooler_max_rpm = 4000
    gpu = app.selected_gpu_target()
    controller._on_fan_curve_loaded(gpu, _FAN_CURVE_TABLE)

    controller._curve_slot = 1
    controller._on_fan_curve_loaded(gpu, _FAN_CURVE_TABLE)

    assert app.widgets["#fan-curve-t0"].value == "30"
    assert app.widgets["#fan-curve-r0"].value == "500"
    assert app.widgets["#fan-curve-p0"].value == "12"  # 500/4000 (round-half-even)
    assert app.widgets["#fan-curve-slot"].text == "Curve 1"


def test_fan_curve_reset_calls_native_and_reloads() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._cooler_max_rpm = 4000
    controller._on_fan_curve_loaded(app.selected_gpu_target(), _FAN_CURVE_TABLE)
    app.widgets["#fan-curve-t0"].value = "999"

    controller.handle_button("fan-curve-reset")

    assert ("reset_fan_curve", "0x0000", 0) in app.native.calls
    assert app.actions == ["reset fan curve"]
    # The in-action readback restored the driver's table over the edit.
    assert app.widgets["#fan-curve-t0"].value == "40"


def test_fan_curve_stop_toggles_and_labels() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()

    controller.handle_button("fan-curve-stop")

    assert ("set_fanstop_status", "0x0000", True, 0) in app.native.calls
    assert app.widgets["#fan-curve-stop"].label == "Fan Stop: on"
    assert controller._fan_stop is True

    controller.handle_button("fan-curve-stop")
    assert ("set_fanstop_status", "0x0000", False, 0) in app.native.calls
    assert app.widgets["#fan-curve-stop"].label == "Fan Stop: off"


def test_fan_curve_fan_apply_routes_to_curve_path() -> None:
    controller, app, widgets = _overclock_controller_with_curve_editor()
    controller._cooler_max_rpm = 4000
    controller._on_fan_curve_loaded(app.selected_gpu_target(), _FAN_CURVE_TABLE)
    widgets["#fan-policy"].value = "curve"

    controller.handle_button("fan-apply")

    assert app.actions == ["set fan curve"]
    assert any(c[0] == "set_fan_curve" for c in app.native.calls)


def test_fan_curve_input_submitted_mirrors_rpm_to_pwm() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._cooler_max_rpm = 4000
    app.widgets["#fan-curve-r1"].value = "2000"

    controller.on_curve_input_submitted("fan-curve-r1", "2000")

    assert app.widgets["#fan-curve-r1"].value == "2000"
    assert app.widgets["#fan-curve-p1"].value == "50"  # 2000/4000
    assert app.widgets["#fan-curve-p1"].disabled is False


def test_fan_curve_input_submitted_mirrors_pwm_to_rpm() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._cooler_max_rpm = 4000

    controller.on_curve_input_submitted("fan-curve-p2", "50")

    assert app.widgets["#fan-curve-p2"].value == "50"
    assert app.widgets["#fan-curve-r2"].value == "2000"


def test_fan_curve_input_submitted_garbage_ignored() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._cooler_max_rpm = 4000
    app.widgets["#fan-curve-r0"].value = "800"

    controller.on_curve_input_submitted("fan-curve-r0", "abc")

    assert app.widgets["#fan-curve-r0"].value == "800"
    assert app.widgets["#fan-curve-p0"].value == ""


def test_fan_curve_fanless_gpu_disables_editor() -> None:
    controller, app, _ = _overclock_controller_with_curve_editor()
    controller._on_fan_curve_loaded(app.selected_gpu_target(), _FAN_CURVE_TABLE)

    controller._on_fan_surface(app.selected_gpu_target(), {"count": 0})

    assert app.widgets["#fan-curve-editor"].disabled is True


def test_fan_curve_loaded_without_max_rpm_disables_pwm() -> None:
    """No cooler max-RPM readout → the PWM column flips to a disabled N/A
    instead of a wrong conversion."""
    controller, app, _ = _overclock_controller_with_curve_editor()

    controller._on_fan_curve_loaded(app.selected_gpu_target(), _FAN_CURVE_TABLE)

    assert controller._cooler_max_rpm is None
    assert app.widgets["#fan-curve-p0"].value == "—"
    assert app.widgets["#fan-curve-p0"].disabled is True
    # RPM column still carries the driver truth.
    assert app.widgets["#fan-curve-r0"].value == "800"


def _plot_marker_env(monkeypatch, term: str, tty_name: str | None = None) -> None:
    monkeypatch.delenv("NVOC_TUI_PLOT_MARKER", raising=False)
    monkeypatch.setenv("TERM", term)
    monkeypatch.setattr(vfcurve.sys, "__stdin__", SimpleNamespace(fileno=lambda: 0))
    if tty_name is not None:
        monkeypatch.setattr(vfcurve.os, "ttyname", lambda fd: tty_name, raising=False)


def test_plot_marker_keeps_braille_on_pty(monkeypatch) -> None:
    _plot_marker_env(monkeypatch, "xterm-256color", "/dev/pts/3")

    assert plot_marker() == "braille"


def test_plot_marker_falls_back_on_linux_console_term(monkeypatch) -> None:
    _plot_marker_env(monkeypatch, "linux")

    assert plot_marker() == "*"


def test_plot_marker_falls_back_on_kernel_vt_stdin(monkeypatch) -> None:
    _plot_marker_env(monkeypatch, "xterm-256color", "/dev/tty1")

    assert plot_marker() == "*"


def test_plot_marker_env_override_wins(monkeypatch) -> None:
    _plot_marker_env(monkeypatch, "linux", "/dev/tty1")

    monkeypatch.setenv("NVOC_TUI_PLOT_MARKER", "braille")
    assert plot_marker() == "braille"

    monkeypatch.setenv("NVOC_TUI_PLOT_MARKER", "ascii")
    assert plot_marker() == "*"


def test_plot_marker_survives_missing_ttyname(monkeypatch) -> None:
    _plot_marker_env(monkeypatch, "xterm-256color")

    def _no_tty(fd: int) -> str:
        raise OSError("no tty")

    monkeypatch.setattr(vfcurve.os, "ttyname", _no_tty, raising=False)

    assert plot_marker() == "braille"
