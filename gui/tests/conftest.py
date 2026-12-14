from __future__ import annotations

import os
import sys
from pathlib import Path

import pytest

GUI_ROOT = Path(__file__).resolve().parents[1]
if str(GUI_ROOT) not in sys.path:
    sys.path.insert(0, str(GUI_ROOT))


def _dir_with(marker: str, roots: list[Path]) -> str | None:
    """First directory under any root that contains `marker` — searched
    directly, then one level down, covering both the ``<prefix>/tcl`` data
    layout (python-build-standalone / official Windows installs) and
    ``<prefix>/lib`` (POSIX layouts)."""
    for root in roots:
        if not root.is_dir():
            continue
        if (root / marker).exists():
            return str(root)
        for child in sorted(root.iterdir()):
            if (child / marker).exists():
                return str(child)
    return None


def _repair_tcl_env() -> bool:
    """Pin TCL_LIBRARY/TK_LIBRARY to the interpreter's shipped Tcl/Tk data
    directories; return whether both were found.

    uv-managed CPython (python-build-standalone) relocates the install into
    a per-user cache on every machine, and tkinter's baked-in discovery can
    intermittently fail there with ``Can't find a usable tk.tcl`` — the
    flaky-on-Windows GUI gate. Pointing the env vars at the actual data dirs
    makes every later ``tkinter.Tk()`` in this process deterministic."""
    bases = {Path(sys.base_prefix), Path(sys.prefix), Path(sys.executable).parent}
    bases.update(b.parent for b in list(bases))
    roots = [b / "tcl" for b in bases] + [b / "lib" for b in bases] + list(bases)
    tcl = _dir_with("init.tcl", roots)
    tk = _dir_with("tk.tcl", roots)
    if tcl:
        os.environ["TCL_LIBRARY"] = tcl
    if tk:
        os.environ["TK_LIBRARY"] = tk
    return bool(tcl and tk)


def _ensure_tk_usable() -> None:
    """Probe Tk once at conftest import time; on a tk.tcl discovery failure,
    pin the env vars from the base install and retry once. Real-widget test
    modules gate themselves with a module-level ``tkinter.Tk()`` probe that
    runs AFTER conftest imports — so repairing here fixes every suite in the
    package. Machines where Tk is genuinely unavailable (no display, headless
    CI) keep their clean module-level skips."""
    try:
        import tkinter as tk
    except Exception:  # _tkinter missing entirely: nothing to repair
        return
    try:
        tk.Tk().destroy()
        return
    except Exception:
        pass
    if _repair_tcl_env():
        try:
            tk.Tk().destroy()
        except Exception:
            pass


def _harden_tk_init() -> None:
    """Retry tkinter.Tk creation through the uv-python Tcl transient.

    Fixing discovery (above) is not enough: on python-build-standalone the
    SECOND and later Tk interpreters in one process can still fail re-sourcing
    init.tcl with ``couldn't read file ...: No error`` — a transient Windows
    read failure (errno 0) observed on roughly every other full-suite run, and
    only there: solo module runs create 1-2 interpreters and never trip it,
    while pytest's collection pass instantiates every module's Tk probe in one
    process. Same root count, different outcome = transient, so a short
    backoff-and-retry makes creation deterministic. Errors that do not mention
    the Tcl data files (no display, headless CI) re-raise immediately so the
    module-level clean skips keep working."""
    import time
    import tkinter

    if getattr(tkinter.Tk.__init__, "_nvoc_retrying", False):
        return
    orig = tkinter.Tk.__init__

    def retrying_init(self, *args, **kwargs):
        last: Exception | None = None
        for attempt in range(4):
            try:
                orig(self, *args, **kwargs)
                return
            except tkinter.TclError as err:
                if "init.tcl" not in str(err) and "tk.tcl" not in str(err):
                    raise
                last = err
                time.sleep(0.15 * (attempt + 1))
        assert last is not None
        raise last

    retrying_init._nvoc_retrying = True  # type: ignore[attr-defined]
    tkinter.Tk.__init__ = retrying_init  # type: ignore[method-assign]


_ensure_tk_usable()
_harden_tk_init()


@pytest.fixture(autouse=True)
def _close_matplotlib_figures():
    """Chart tests build real Agg figures through pyplot and never revisit
    them; without an explicit close they accumulate across the session until
    matplotlib's 20-open-figures RuntimeWarning fires on every later test."""
    yield
    import matplotlib.pyplot as plt

    plt.close("all")
