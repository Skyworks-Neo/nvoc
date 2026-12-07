# Copyright (C) 2026 Ajax Dong
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     https://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

import argparse
import os
import sys
import time

# Cap BLAS/OpenMP thread pools before numpy loads through textual-plotext. The
# TUI does no matrix math, so per-core worker pools only reserve excess memory.
for _var in ("OPENBLAS_NUM_THREADS", "OMP_NUM_THREADS", "MKL_NUM_THREADS"):
    os.environ.setdefault(_var, "1")

_T0 = time.perf_counter()


def _boot_marker(label: str) -> None:
    """Startup phase decomposition into the support log (millisecond wall
    stamps + relative elapsed), so slow-disk vs slow-CPU shares of a slow
    start are separable without attaching a debugger to the terminal."""
    try:
        base = os.environ.get("LOCALAPPDATA") or os.path.expanduser("~")
        log_dir = os.path.join(base, "nvoc-tui")
        os.makedirs(log_dir, exist_ok=True)
        now = time.time()
        stamp = f"{time.strftime('%H:%M:%S')}.{int(now * 1000) % 1000:03d}"
        with open(os.path.join(log_dir, "boot.log"), "a", encoding="utf-8") as file:
            file.write(
                f"{stamp} [boot +{time.perf_counter() - _T0:7.3f}s] {label}" + chr(10)
            )
    except OSError:
        pass


_boot_marker("main entered (textual/plotext/pynvoc import pending)")

if __package__:
    from .app import NVOCApp
    from .ghelper_guard import run_guard
    from .native import apply_native_paths
else:
    from nvoc_tui.app import NVOCApp
    from nvoc_tui.ghelper_guard import run_guard
    from nvoc_tui.native import apply_native_paths

_boot_marker("imports done (textual+plotext+pynvoc)")


def _support_log_line(text: str) -> None:
    """Append a plain (non-boot-marker) line to the support log, best effort."""
    try:
        base = os.environ.get("LOCALAPPDATA") or os.path.expanduser("~")
        log_dir = os.path.join(base, "nvoc-tui")
        os.makedirs(log_dir, exist_ok=True)
        stamp = time.strftime("%H:%M:%S")
        with open(os.path.join(log_dir, "boot.log"), "a", encoding="utf-8") as file:
            file.write(f"{stamp} {text}\n")
    except OSError:
        pass


def _run_ghelper_guard() -> None:
    """Neutralize G-Helper's persisted GPU OC before the first GPU call.

    Windows-only inside ghelper_guard.run_guard; every line lands on stderr
    and in the support boot.log so the strip stays auditable after the fact.
    """
    if sys.platform != "win32":
        return
    report = run_guard()
    for line in report.lines:
        print(line, file=sys.stderr)
        _support_log_line(line)


def _prepare_terminal() -> str | None:
    """Normalize a pty speed that would make Textual's driver bail out.

    Textual's LinuxDriver validates the tty with a NOP
    ``tcsetattr(fd, TCSANOW, tcgetattr(fd))`` and silently returns from
    ``start_application_mode()`` — before creating its writer thread — when
    that raises ``termios.error``. The app then paints nothing and looks
    hung until Ctrl-C, where the "Driver must be in application mode"
    assertion cascade appears.

    A pty whose speed was set to a nonstandard rate (``BOTHER`` — e.g. a
    server's serial/SOL console baud such as 14400 leaking into the login
    session) is reported differently depending on the glibc speed ABI the
    Python build uses. A build linked against the legacy interface (conda's
    Python) reads the ``BOTHER`` constant (4096) back and
    ``cfsetispeed()`` / ``cfsetospeed()`` reject it with EINVAL before any
    ``TCSETS`` ioctl; a distro Python using the new interface reads 14400
    and round-trips fine. Only the legacy build hung here. A pty's line
    speed has no effect on I/O, so normalize it to a standard rate. A real
    serial console keeps its speed — changing it would break the console —
    so report the failure and let main() exit with a message instead of
    hanging.
    """
    if not sys.platform.startswith("linux"):
        return None
    try:
        import termios
    except ImportError:
        return None
    try:
        fd = sys.__stdin__.fileno()
    except (AttributeError, ValueError, OSError):
        return None
    if not os.isatty(fd):
        return None

    try:
        attrs = list(termios.tcgetattr(fd))
    except termios.error as exc:
        return (
            f"cannot read terminal attributes ({exc}); "
            "run nvoc-tui under tmux or a fresh SSH session"
        )
    try:
        # Exactly the probe LinuxDriver.start_application_mode() runs.
        termios.tcsetattr(fd, termios.TCSANOW, attrs)
        return None
    except termios.error:
        pass

    try:
        tty_name = os.ttyname(fd)
    except OSError:
        tty_name = ""
    if not tty_name.startswith("/dev/pts/"):
        return (
            "terminal rejects its termios and it is not a pty; "
            "run nvoc-tui over SSH/tmux or use a standard baud rate"
        )

    attrs[4] = attrs[5] = termios.B38400
    try:
        termios.tcsetattr(fd, termios.TCSANOW, attrs)
        # Textual will run this same probe; fail now instead of hanging.
        termios.tcsetattr(fd, termios.TCSANOW, termios.tcgetattr(fd))
    except termios.error as exc:
        return (
            f"cannot normalize pty speed ({exc}); "
            "run nvoc-tui under tmux or a fresh SSH session"
        )
    return None


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="nvoc-tui",
        description="NVOC TUI — NVIDIA GPU monitoring / overclocking terminal UI.",
    )
    parser.add_argument(
        "--nvapi-path",
        default=None,
        metavar="DIR_OR_FILE",
        help=(
            "NVAPI library override (env NVOC_NVAPI_PATH). Windows: the "
            "directory holding nvapi64.dll, or the DLL path itself. Linux: the "
            "directory holding libnvidia-api.so.1 (SONAME joined automatically), "
            "or the .so path directly (must carry that SONAME, else a warning "
            "prints and the system copy loads). Must precede the first GPU call."
        ),
    )
    parser.add_argument(
        "--nvml-path",
        default=None,
        metavar="FILE_OR_DIR",
        help=(
            "NVML library override (env NVOC_NVML_PATH). Path to nvml.dll / "
            "libnvidia-ml.so.1; Linux also accepts a directory (SONAME joined "
            "automatically). A wrong path fails NVML init loudly instead of "
            "silently falling back. Must precede the first GPU call."
        ),
    )
    return parser


def main() -> int:
    args = _build_parser().parse_args()
    apply_native_paths(args.nvapi_path, args.nvml_path, override=True)
    _run_ghelper_guard()
    terminal_problem = _prepare_terminal()
    if terminal_problem:
        print(f"nvoc-tui: {terminal_problem}", file=sys.stderr)
        _support_log_line(terminal_problem)
        return 2
    _boot_marker("terminal preflight ok")
    app = NVOCApp()
    _boot_marker("NVOCApp constructed")
    app.run()
    _boot_marker("run() returned")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
