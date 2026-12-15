# NVOC-AUTOSTART

Boot-time application of a saved NVOC overclock profile. The heavy lifting
stays in `nvoc-core`/`nvoc-cli`; this crate only installs and supervises the
one-shot boot hook.

```
nvoc-autostart install   --profile daily [--scheduler systemd|cron] [--trigger startup|logon] [--dry-run]
nvoc-autostart uninstall [--scheduler systemd|cron] [--dry-run]
nvoc-autostart status
nvoc-autostart run       --profile daily [--dry-run]   # what the hook invokes
nvoc-autostart healthy                                 # 10 minutes after boot
nvoc-autostart reset                                   # after manual recovery
```

`--dry-run` is available on every mutating command: `install` prints the
generated units/tasks, `uninstall` lists what would be removed, and `run`
prints the resolved paths, the crash-loop verdict and the exact child command
without spawning anything or writing state. The same dry-run works on both
platforms, so a profile can be validated before the first reboot.

## What gets installed

| Host | Artifacts |
|---|---|
| Linux, `--scheduler systemd` (default) | `nvoc-profile-boot.service` (oneshot) driven by `nvoc-profile-boot.timer` (`OnBootSec=30s`), plus `nvoc-profile-healthy.{service,timer}` (`OnBootSec=10min`) |
| Linux, `--scheduler cron` | a marked block in root's crontab: `@reboot ... run ...` + `@reboot sleep 600; ... healthy` |
| Windows, `--trigger startup` (default) | `\NVOC\ProfileBoot` (BootTrigger, 30 s delay, SYSTEM, highest privileges) + `\NVOC\ProfileHealthy` (BootTrigger, 10 min) |
| Windows, `--trigger logon` | the same two tasks, `LogonTrigger` as the interactive user (for Fast Startup / hibernate-resume hosts) |

All installers support `--dry-run`, which prints the generated unit/task
without touching the system.

## Multi-GPU semantics

The hook never passes `--gpu`. `nvoc-cli profile-apply NAME --skip-missing
--require-success` fans out over every discovered GPU, and each card resolves
`NAME` in its own UUID-keyed directory:

```
/etc/nvoc/profiles/<uuid-a>/daily.json   # RTX 4090 tuning
/etc/nvoc/profiles/<uuid-b>/daily.json   # RTX 5090 tuning
```

Different cards may hold completely different content under the same slot
name. A card without the slot is logged and skipped; if **no** card has it,
the run fails. One card failing does not undo the others, and
`--require-success` makes any rollback exit non-zero.

## Safety model

- **Readiness wait** — up to `--wait-secs` (default 180) for
  `nvoc-cli get-gpu-list` to answer, so a half-initialized driver is not
  mistaken for a missing GPU.
- **Child-process apply** — a stale NVML handle can segfault; the supervisor
  survives and records the failure.
- **Pre-spawn state write** — the attempt lands in
  `state.json` before `nvoc-cli` starts, so even a hard crash leaves evidence.
- **Crash-loop guard** — only the 10-minute `healthy` marker clears
  `boots_since_healthy`. After `--max-boots` (default 3) consecutive unhealthy
  boots the hook skips the apply and says so in the log. Counters older than
  24 hours decay. Recover with `nvoc-autostart reset`.
- **No `--rebase`** — an identity refusal after a VBIOS flash must stop and
  wait for a human.

State and logs:

| Host | State | Log |
|---|---|---|
| Linux systemd | `/var/lib/nvoc/autostart/state.json` | journald (`journalctl -u nvoc-profile-boot -b`) |
| Linux cron | `/var/lib/nvoc/autostart/state.json` | `/var/log/nvoc/autostart.log` |
| Windows | `%PROGRAMDATA%\nvoc\autostart\state.json` | `%PROGRAMDATA%\nvoc\logs\nvoc-autostart.log` |

## Caveats

- If `nvoc-srv` also manages fans, save the boot slot without the `fan`
  domain (`profile-save daily --domains ...`), or the two controllers fight.
- The `power` domain is captured as a percentage and percentage writes are
  not read back; prefer a `watts` profile when verification matters.
- Windows Fast Startup turns "shutdown" into hibernate, so a boot trigger
  does not fire — use `--trigger logon` there.
- An eGPU that is absent at boot is never discovered (`--skip-missing` cannot
  help); suspend/resume replay is not covered.

See `docs/wiki/Profiles.md` for the profile store and apply pipeline.
