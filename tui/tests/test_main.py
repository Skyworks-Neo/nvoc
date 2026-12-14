from __future__ import annotations

import importlib
import os
import sys

from nvoc_tui import __main__


BLAS_THREAD_ENV_VARS = (
    "OPENBLAS_NUM_THREADS",
    "OMP_NUM_THREADS",
    "MKL_NUM_THREADS",
)

BOTHER = 0x1000  # termios speed value Python reports for a custom baud rate
B38400 = 15


class _FakeStdin:
    def fileno(self) -> int:
        return 0


class _FakeTermios:
    TCSANOW = 0
    B38400 = B38400

    class error(Exception):
        pass

    def __init__(self, speed: int) -> None:
        self.speed = speed
        self.writes: list[tuple[int, int]] = []

    def tcgetattr(self, fd: int) -> list:
        return [0, 0, 0, 0, self.speed, self.speed, b"\x00" * 32]

    def tcsetattr(self, fd: int, when: int, attrs: list) -> None:
        # A legacy-ABI Python (conda) feeds tcgetattr()'s BOTHER value
        # (4096) back through cfsetispeed()/cfsetospeed(), which glibc
        # rejects with EINVAL before any TCSETS ioctl.
        if attrs[4] == BOTHER or attrs[5] == BOTHER:
            raise self.error(22, "Invalid argument")
        self.writes.append((attrs[4], attrs[5]))
        self.speed = attrs[4]


def _patch_terminal(monkeypatch, fake: _FakeTermios, tty_name: str = "/dev/pts/3"):
    monkeypatch.setattr(sys, "platform", "linux")
    monkeypatch.setitem(sys.modules, "termios", fake)
    monkeypatch.setattr(sys, "__stdin__", _FakeStdin())
    monkeypatch.setattr(__main__.os, "isatty", lambda fd: True)
    # os.ttyname is POSIX-only; create it on Windows for the fake platform.
    monkeypatch.setattr(__main__.os, "ttyname", lambda fd: tty_name, raising=False)


def test_main_caps_unconfigured_blas_thread_pools(monkeypatch) -> None:
    for name in BLAS_THREAD_ENV_VARS:
        monkeypatch.delenv(name, raising=False)

    importlib.reload(__main__)

    assert {name: os.environ[name] for name in BLAS_THREAD_ENV_VARS} == {
        name: "1" for name in BLAS_THREAD_ENV_VARS
    }


def test_main_preserves_explicit_blas_thread_configuration(monkeypatch) -> None:
    for name in BLAS_THREAD_ENV_VARS:
        monkeypatch.setenv(name, "4")

    importlib.reload(__main__)

    assert {name: os.environ[name] for name in BLAS_THREAD_ENV_VARS} == {
        name: "4" for name in BLAS_THREAD_ENV_VARS
    }


def test_prepare_terminal_leaves_standard_pty_alone(monkeypatch) -> None:
    fake = _FakeTermios(speed=B38400)
    _patch_terminal(monkeypatch, fake)

    assert __main__._prepare_terminal() is None
    assert fake.writes == [(B38400, B38400)]  # only the NOP probe


def test_prepare_terminal_normalizes_nonstandard_pty_speed(monkeypatch) -> None:
    fake = _FakeTermios(speed=BOTHER)
    _patch_terminal(monkeypatch, fake)

    assert __main__._prepare_terminal() is None
    assert fake.writes == [(B38400, B38400)] * 2  # normalize + re-probe
    assert fake.speed == B38400


def test_prepare_terminal_does_not_touch_real_serial_console(monkeypatch) -> None:
    fake = _FakeTermios(speed=BOTHER)
    _patch_terminal(monkeypatch, fake, tty_name="/dev/ttyS0")

    problem = __main__._prepare_terminal()

    assert problem is not None and "not a pty" in problem
    assert fake.writes == []


def test_prepare_terminal_skips_non_tty_stdin(monkeypatch) -> None:
    fake = _FakeTermios(speed=BOTHER)
    _patch_terminal(monkeypatch, fake)
    monkeypatch.setattr(__main__.os, "isatty", lambda fd: False)

    assert __main__._prepare_terminal() is None
    assert fake.writes == []


def test_prepare_terminal_leaves_roundtrippable_custom_speed_alone(monkeypatch) -> None:
    # A distro Python with the new speed ABI reads the numeric 14400 back
    # and writes it unchanged; the preflight must not rewrite it.
    fake = _FakeTermios(speed=14400)
    _patch_terminal(monkeypatch, fake)

    assert __main__._prepare_terminal() is None
    assert fake.writes == [(14400, 14400)]  # only the NOP probe
