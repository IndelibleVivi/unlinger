# Installed report-only dogfood runbook

This runbook advances only acceptance level 3. It installs the exact source candidate and packaged App for private report-only observation and proves that candidate's own rollback lease. The runbook itself grants no authority to accept or arm a candidate or run a signal harness. Apply the current owner authorization: an explicit installed upgrade and field-use request may already cover acceptance and restoration of the existing enforcement policy after the transaction checks. The 2026-09-04 generation-16→15→17 execution completed this level-3 lane for schema v5/SQLite v7. The 2026-09-08 observer repair repeated it as generation 18→17→19 while retaining the unchanged schema-v5 App. The corrected task-lifetime backend repeated the rollback/reinstall path as generation 22→19/v7→23/v8 with the same schema-v5 App. On 2026-09-15 the SQLite-v10/Playwright-0.6.0 candidate and matching App repeated the full lane as generation 24→23/v8→25/v10: generation 24 passed App/socket checks before and after restart, really rolled back to the old generation-23 daemon reopening v8, and fresh generation 25 repeated the checks before separate owner-authorized acceptance and arm. The first Chrome-clone cleanup candidate repeated the transactional proof on 2026-09-16 as generation 26→25→27; generation 27 was separately accepted and armed. On 2026-09-17 the mapped-vnode/recovery candidate repeated it as generation 29→27→30, the per-candidate clone candidate as generation 31→30→32, and the `.app.bundle` correction as generation 33→32→34. Each candidate generation passed restart and App/socket checks, really rolled back to its recorded prior generation, and was freshly reinstalled before separate acceptance and explicit arm. Acceptance and arm remain separately authorized actions.

## Preconditions

Current source creates/opens only SQLite v14 and serves frontend v5/operator v1.
The sole dogfood baseline is already v14/v5. Older nonempty stores are refused
unchanged; historical pre-v14 migration results below are dated evidence, not a
current automatic upgrade promise. Retain the exact current-generation snapshot
and binary for transactional rollback; do not replace that proof with a generic
SQLite reader or reset a database to bypass version refusal.

- The source commit is pushed and exact-head macOS CI is green.
- `cargo test --workspace`, the Swift suite, release build and bundle gate pass at that commit.
- Inspect the exact current service before replacement. A healthy service must be quiescent; a terminal `Failed` instance is also admitted by the transactional `StableOrFailed` recovery path. Preserve its error evidence and do not treat a later scan as rehabilitation. An existing enforce service requires owner-authorized replacement; the transaction disarms/drains the exact prior instance and records a report-only rollback floor.
- Record the current `active_generation`, `cli_path`, database schema and service-status output before mutation. For a failed instance, also retain operator `status.first_failure` when present and the local first-failure stderr record; later status reads or successful scans do not prove the original cause or rehabilitate the instance.
- Build candidate binaries with `cargo build --release --workspace`; build the App with `apps/UnlingerApp/scripts/bundle.sh`.
- Stage a byte-identical candidate CLI in a private directory on the macOS startup volume and run the complete install/restart/rollback/reinstall transaction from that copy. A prior installed daemon may still derive process identity by reopening the transaction CLI pathname; executing that CLI from a removable build volume can deadlock first-scan readiness and rollback. Verify the copy with `cmp` and strict `codesign` before use, retain it through the mandatory rollback proof, and remove only that exact task-owned staging directory after the transaction is accepted or rolled back.

For SQLite I/O failure, preserve the instance's first-failure timestamp and
extended code, then compare the corresponding kernel/filesystem error window.
Current source can additionally retain `os_errno` from the failed SQLite
connection setup when the live handle provides it; older installed binaries
may not include that fact. An absent errno is unknown, not zero or a diagnosis.
`SQLITE_IOERR_SHMOPEN` (4618) or `SQLITE_IOERR_SHMSIZE` (4874) alone does not prove
disk exhaustion; the October-21 incident has matching kernel ENOSPC evidence for
the same daemon and `-shm` sidecar at 11:48. A later 18:40 SHMSIZE event observed
on October 25 has no matching retained kernel evidence and must not inherit that
cause. Restored free space or a healthy generic SQLite
reader does not rehabilitate a terminal Failed instance. After the underlying
host condition permits writes, use the exact installed CLI's transactional
`service set-mode report-only` recovery, verify healthy/quiescent readiness, then restore
an enforce policy only within the existing owner authorization.

The source store shares one active serialized connection through its last clone, so
committed data may remain in a live WAL between operations. Keep the existing
SQLite-consistent `VACUUM INTO` backup and exact drain/process-exit boundary
before restoring files; copying the main `.sqlite3` file alone is not a live
backup. The shared lifetime permits checkpoints and does not change the current-schema,
rollback or acceptance requirements below.

## Candidate install

Run the startup-volume copy of the candidate CLI so the copied CLI and daemon
still come from one release build:

```bash
candidate_stage="$(mktemp -d "${TMPDIR%/}/unlinger-candidate.XXXXXX")"
cp target/release/unlinger "$candidate_stage/unlinger"
cmp target/release/unlinger "$candidate_stage/unlinger"
codesign --verify --strict "$candidate_stage/unlinger"

"$candidate_stage/unlinger" service install \
  --daemon target/release/unlingerd \
  --mode report-only \
  --json
```

Confirm that `candidate_stage` is on the startup volume before starting the
transaction. Do not rebuild or replace either staged candidate binary while a
candidate or restored prior daemon is completing its first scan.

A successful install must report all of the following at the same readback:

- exact launchd, IPC, generation and executable identity;
- `ReadyReportOnly`, requested/effective `report_only`, no armed generation and no enforcement epoch;
- no scan or cleanup in progress;
- acceptance phase `candidate_ready_report_only`;
- `rollback_available: true`, with the prior generation named and the SQLite backup present.

While that lease is pending, ordinary install, uninstall and `set-mode` remain blocked. `service restart-report-only` is the only acceptance restart command; it keeps the lease and re-establishes an exact fresh report-only instance. Its preflight requires the exact selected candidate, a report-only active manifest and executable rollback material, so it can recover an unloaded, PID-less, scanning or terminal-failed candidate instead of requiring that the broken instance already be healthy. Acceptance remains separate and requires a healthy, quiescent exact ReadyReportOnly projection with no arm/enforcement authority.

## Installed App and restart checks

When the App changes, install the verified ad-hoc bundle at the owner-local application target, preserving any prior bundle as a recoverable sibling until the new App has launched. For a backend-only candidate whose frontend contract is unchanged, retain the existing App and verify it against the new daemon. The packaged executable’s loader and active resource lookup must not require the source/build volume. Bundling must pass the relocated `--verify-bundle-resources` executable gate before installation; packaged resources cannot fall back to an old build directory. A clean launch must not request removable-volume access. Run the opt-in `LiveSocketTests` (serial functional checks with fresh mutation UUIDs per run) against the installed service socket, launch the packaged App, and verify that status/history/roster/detail/diagnostics and ordinary mutation reconciliation use the candidate's current frontend schema. The current source line serves only frontend v5 and operator v1; retired v2/v3/v4 receive typed refusal, and the App must never silently downgrade. The regular Dock/window route must remain available independently of status-item discovery by any external menu host. Restart the daemon with:

```bash
"$candidate_stage/unlinger" service restart-report-only --json
```

Then recreate the App/client state and repeat the current-schema read/reconciliation checks. Notification authorization and final visual behavior remain owner-observed macOS UI gates.

## Mandatory rollback proof

Before retaining the candidate for dogfood, exercise the lease rather than merely inspecting its files:

```bash
"$candidate_stage/unlinger" service rollback-candidate --json
<recorded-prior-cli-path> service status --json
```

The restored status must identify the prior generation, return healthy and quiescent `ReadyReportOnly`, remain unarmed, and report the prior SQLite schema. This exact prior CLI/daemon open is the required old-binary proof; a generic SQLite reader is not a substitute. If the prior daemon supports only an older frontend schema, the preserved prior App bundle is the rollback client; the current App failing closed as incompatible is expected and must not be bypassed with a downgrade.

Reinstall the same exact-head candidate as a fresh generation and fresh acceptance transaction, repeat current-schema App and report-only restart checks, and retain the second candidate at `candidate_ready_report_only` unless current owner authorization already covers acceptance. Record the fresh transaction separately; the first candidate's real rollback proves the same unchanged artifact's rollback path, while the retained candidate still needs its own restart, App and healthy/quiescent checks.

## Acceptance and rollback

During dogfood:

```bash
<startup-volume-candidate-cli-path> service status --json
<startup-volume-candidate-cli-path> service rollback-candidate --json
```

Only after the owner accepts the observed candidate may the retained prior generation and database backup be retired:

```bash
<startup-volume-candidate-cli-path> service accept-candidate --json
```

`accept-candidate` is the durable linearization point. A crash before durable `accepted` restores the prior report-only generation; a crash after it finishes cleanup and must not reinterpret the candidate as rollback-eligible. Acceptance also updates an existing managed `~/.local/bin/unlinger` symlink pointing into `generations/`. When no transaction lease or rollback database backup remains and the managed service is healthy, `unlinger service prune-generations --keep 3 --json` unseals and removes older retired generations and older failed-generation snapshots.

## Claim boundary

Passing this runbook permits only **pre-v0.1 installed report-only candidate**. It does not by itself authorize process enforcement or artifact cleanup. A later process-only field lane is the ordinary prerequisite for a Level-4 claim. On 2026-09-04 the owner separately directed generation 17 into live private enforcement after this Level-3 transaction without running the candidate-specific signal harness; that exceptional activation is historical dogfood evidence, not generation-17 or CfT-152 Level-4 evidence. The 2026-09-08 audit found terminal `Failed`; owner-authorized exact-instance recovery and explicit re-arm restored healthy `ReadyEnforce`, followed by the observer-repair transaction and generation-19 acceptance/arm. See [`current-state.md`](current-state.md) for current runtime and candidate truth. Multi-day dogfood, an ambient eligible incident, artifact re-enable, universal binaries, Developer ID signing/notarization, distribution and public release remain separate gates.
