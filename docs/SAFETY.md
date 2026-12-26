# Safety model

Unlinger treats process termination as a deterministic authorization problem, not a stale-process score.

## Automatic-cleanup gate

An incident may enter a frozen cleanup plan only when all gates are true:

```text
same_user
AND strong_automation_provenance
AND confirmed_abandonment
AND isolated_session
AND stable_across_two_observations
AND process_identity_unchanged
AND no_protection_rule
```

`confirmed_abandonment` is durable history, not a synonym for orphan PPID. A redacted SQLite cooling record must retain the same tracking key, root identity, and member fingerprint for the 90-second grace. Changed identity/membership, a non-COOLING state, or a continuity gap longer than 120 seconds resets it. Two observations separated by 15 seconds independently prove short-term stability.

## Hard protections

Unlinger rejects another user, UID 0, system/root processes, itself or its ancestors, ordinary browsers and standard profiles, headed/manual automation, attached CDP browsers, persistent or shared profiles, and any process whose graph, arguments, executable identity, or birth identity is incomplete or contradictory. One macOS exception is explicitly proved rather than guessed: a PID whose `KERN_PROC_PID` status is `SZOMB` is an exited zombie and therefore gone for live-identity purposes. It is omitted from the snapshot/lookup instead of poisoning coverage as an unreadable live process; every other unexplained read failure remains fail closed.

On macOS, executable dev/inode identity comes from the vnode already mapped by the running process through `PROC_PIDREGIONPATHINFO`; the returned vnode path must equal `pidpath` and the kernel response must contain a successful regular-file vnode stat. The sampler does not reopen that pathname, because it may now name a replacement file rather than the process image and a pathname open on a removable or stalled filesystem can block reconciliation indefinitely. Missing region data, ABI-size mismatch, non-regular or absent vnode stat, path mismatch, invalid size or any native lookup failure leaves executable identity incomplete and therefore cannot authorize a signal. One narrow non-signaling observation distinction is recorded separately: when `proc_pidpath` explicitly returns `(0, ENOENT)` and `PROC_PIDREGIONPATHINFO` returns a regular mapped vnode with `vst_nlink == 0`, the process stays ineligible for `signal_exact` (`executable_path = None`, `executable = default`), while unrelated Chrome clone-reference checks and 14-day absence retirement may proceed when `arguments` remain intact. If that unlinked process is itself Chrome-like, references a candidate path, or matches a blocked/protected root identity via its mapped `(dev, ino)`, it continues to protect that target.

Pressure, CPU, RSS, age, orphan PPID, names, and flags may affect scan urgency or explanation. They never remove a protection or satisfy a missing hard gate.

Task ownership follows [TASKS.md](TASKS.md). The daemon verifies the exact peer-owned gated child before activation, tracks PID/birth/UID across exec, and releases only on native owner absence. Wrapper death alone is insufficient. A stale reserved-state observation cannot release a concurrently activated task. Release is immutable; new session-name reuse after its birth cutoff stays protected. Native client visibility, named Unix connections and surviving non-browser task work are rechecked before signal delivery. Verified same-bundle/version Crashpad helpers are excluded only from active-work blocking, not admitted as additional signal targets. Task release does not change mode, arm an epoch, reset a protection or increment impact.

An ordinary Playwright CLI controller is more ambiguous: in the evaluated `1.62+` runtime, the detached daemon persists between one-shot clients, so PPID 1, an old registry timestamp, temporary socket idleness or a 90-second quiet interval cannot distinguish abandonment from a live task that may call again. Source therefore keeps such a controller protected unless an optional host adapter supplies a durable exact owner lifecycle. The source `0.7.0` Playwright pack additionally requires controller version within `1.62.0..=1.80.9999` (including pre-release tags); a lease and process merely agreeing with each other outside that range is insufficient. Selector fingerprint, unchanged session name, version, UID, exact executable/birth identity and activation/release window must all match. Active owner, live client, incomplete visibility, controller reuse, a new lease over an older controller, unsupported version, absent adapter or any mismatch preserves protection. Released ownership is abandonment evidence only and never a signal target, mode change, cooling shortcut or cleanup result. Controllerless exact orphan handling remains independent of host integration.

## Frozen execution

The cleanup engine freezes exact targets and evidence from a CONFIRMED report. Before each signal stage it captures a fresh native snapshot, rebuilds classification, verifies that the incident has not acquired a protection or new member, and resolves every surviving target by PID, start microseconds, executable device, and executable inode. It durably commits a PREPARED action before every possible signal delivery. A restart converts any prepared-but-unfinished delivery into `delivery_unknown`, blocks automatic retry and managed arming, and never resends it without an explicit incident retry authorization.

Execution order is controller/root TERM, bounded grace, remaining-member TERM, bounded grace, then KILL only for exact survivors that already received TERM. The implementation never uses `killall`, process-name `pkill`, or a broad process-group kill. A fresh post-KILL scan is required before CLEARED. Terminal receipts are rebuilt from canonical durable action rows rather than trusting caller-supplied action data.

Revival checks occur at 15 and 60 seconds. A matching session becomes REVIVED and stops; no automatic kill/revival loop is permitted. Runtime failures after a delivered signal retain the actions in a terminal FAILED receipt before the daemon reports unhealthy.

A terminal receipt does not let artifact outcome erase process outcome. Once exact liveness and all revival checks prove the tree gone, an artifact refusal with a known no-removal disposition (`unsafe`, `referenced`, `identity_mismatch`, or `rejected`) projects `process_outcome = cleared`, `artifact_outcome = residue`, and `overall_outcome = cleared_with_residue`. The whole-plan incident state remains FAILED and keeps its named attention/retry block, but that known residue alone does not fail the entire managed daemon closed. Any signal/artifact `delivery_unknown`, open PREPARED action, or failure after a delivered side effect whose terminal result cannot be proved still triggers global fail-close.

SIGTERM/SIGINT request a graceful daemon shutdown. A requested shutdown prevents a new cleanup from starting after observation; an already-started attempt either completes its terminal receipt or records the exact pre-delivery cancellation/interruption state. The IPC server uses its exact owned socket as a blocking wake source and removes that socket on clean exit. Raw OS-signal shutdown does not masquerade as an explicit service drain: a same-generation replacement may carry only the durable requested-enforce intent, starts effective report-only, completes recovery and a signal-free first scan, and then creates a fresh enforcement epoch only when no open-attempt or delivery-unknown blocker exists. `Disarm`, `BeginDrain`, managed failure, and a generation change clear that intent.

`Failed` is terminal for the current managed instance. A later successful scan cannot treat it as FirstScanReportOnly or mark it ready. `Disarm` may retry and persist the fail-close but preserves Failed/unhealthy/not-ready; a service transaction may continue only through exact generation/instance validation, `BeginDrain`, captured-process bootout, and a fresh replacement. The same coordinated drain is permitted for an unhealthy, non-ready, non-draining `FirstScanReportOnly` instance only when durable transaction state proves that exact generation/instance is the transaction-owned candidate or prior selection being rolled back. Ordinary install and uninstall still require their stable ready or terminal-failed contract. Stable report-only acceptance requires both scan and cleanup activity to be false. Arm checks the volatile lifecycle phase as well as durable generation/epoch state, so stale ReadyEnforce storage cannot reopen a live signal gate after a fail-close.

Pause/resume, named retry and exact protection changes are evaluated through one shared public-action policy. For schema-v3/v4/v5 frontend mutations, the durable state change, typed mutation receipt and durable cleanup-policy revision advance in one immediate SQLite transaction while the ControlPlane lifecycle/status gate is held; the in-memory revision is only a post-commit mirror. Exact receipt replay occurs before current lifecycle policy and never advances state or revision again. Transaction failure advances nothing. Schema-v1 CLI/service compatibility remains separate.

Source SQLite v11 treats cleanup impact and Chrome clone cleanup results as independent durable authorities rather than reconstructing them from bounded observation history or a later smaller directory count. It retains the v9 action-attribution correction, v8 task ownership and v7 impact/span invariants, composes the v10 private optional session-owner leases, and adds one storage PREPARED row before deletion plus an atomic terminal-result/latest-observation commit. Process cleanup and its impact row retain their existing atomic recovery invariant. A storage attempt left PREPARED becomes `delivery_unknown`; recovery must succeed before another due storage cycle may reach deletion. Only measurement-complete proved process reclaim contributes memory totals, and exact cleanup event identity resolves recent process settlement even when a later failure exists. Equivalent observations coalesce into bounded spans, but neither observation age nor count retention may evict the lifetime aggregate or cleanup detail before its separate minimum window.

The App writes namespace, mutation UUID and canonical intent to an owner-private crash-durable journal before any socket byte. Any post-send untrusted response remains delivery-uncertain; App restart and “check again” use only read-only mutation status and never resend the original command. A receipt can be absent conclusively only while the same receipt-authority namespace remains current. Authority loss retains the unresolved lock. A UI capability or visual dismissal never authorizes or erases a mutation.

A cycle must observe the same cleanup-policy revision and enforcement epoch again immediately before opening a cleanup attempt and before every signal. In particular, a retry committed after confirmation invalidates that cycle, clears only the named block/cooling candidate, and requires fresh cooling; it is not an immediate resend authorization.

History retention must preserve the terminal event and public token referenced by
an active retry block, including after the ordinary 14-day cleanup-detail window.
Pruning is not retry authorization. After an explicit named retry or the existing
proved-absence retirement removes that block, ordinary detail expiry resumes
without changing the independent lifetime aggregate. A missing historical receipt
must not be invented or relabelled successful to recover a failed service.

Native process-exit, wake, and memory-pressure events are bounded scheduling hints. They never authorize cleanup or weaken the age, version, cooling, identity, or protection gates, and a failed event source falls back to periodic reconciliation. The product has no admitted threshold for notifying on an ambiguous incident under sustained pressure; an aggregate ambiguous count is not notification authority. Native App notifications derive only from trusted typed event/storage/daemon facts, baseline retained tokens on first refresh, and use durable claim-before-schedule duplicate avoidance. App mutation uncertainty is not a backend cleanup notification.

After the exact tree is gone and both revival checks pass, the cleanup engine can evaluate at most one admitted `DevToolsActivePort` file. The current process-only policies do not reach that path: every source and installed pack sets `devtools_active_port = false`, the analyzer emits no runtime-artifact candidate, and both receipt and durable journal must contain zero artifact actions. Profiles, browser data, sockets, PID files, and runtime directories are never automatically deleted.

The source Chrome code-sign clone path reads only the exact current-user temporary clone root, accepts the upstream `.app.bundle` and feature-disabled `.app` directory spellings, opens descendants relative to held directory descriptors without following symlinks, counts only regular-file logical bytes, treats descendant symlinks as leaves, and rejects symlink roots, unsupported nodes and incomplete traversal. Logical bytes remain an APFS accounting observation rather than promised physical reclaim.

Deletion is a distinct enforce-only gate inside that canonical path. Each exact candidate identity must appear unchanged in two consecutive 15-minute storage observations. A complete canonical native process snapshot then decides references per candidate: an executable or absolute argv path within that candidate, or a bundle-confirmed clone-cleanup helper carrying its exact six-character suffix, protects that candidate while stable unreferenced siblings remain eligible. Ordinary Chrome main, renderer, GPU and utility processes outside candidates do not block; a valid unrelated helper suffix also does not block another candidate. A Chrome-looking process with insufficient bundle/path/argv facts, a clone-cleanup helper with a missing, malformed or ambiguous suffix, or incomplete process coverage fails closed for every candidate. One observed upstream shape is narrower: an exact non-cleanup `Google Chrome` main executable already proved inside a scanner-admitted candidate may lack generic app-bundle facts because its container is named `.app.bundle`. The executable path itself protects that candidate; it cannot make that candidate eligible and does not excuse missing facts for Helpers, cleanup-type arguments, argv-only references or processes outside candidates. Report-only, pause, drain, startup/recovery, non-ready state, overlapping storage-cleanup state or unexpected filesystem shape prevents mutation; a new or changed candidate waits without resetting unchanged siblings.

Current source commits PREPARED and publishes one exact token/epoch storage owner under the lifecycle lock, then runs the scan/deletion/rescan cycle on one single-flight background worker after releasing that lock. Status, Pause and ordinary process reconciliation therefore continue while storage work is active. Pause, Disarm, BeginDrain and fail-close latch cancellation; Resume cannot clear it. The remover checks the exact lease before each new candidate and recursive directory entry, so a transition prevents later bounded segments while any earlier effect is retained for immediate rescan. Cancellation or removal failure settles `failed` with the actual after-counts rather than inventing clear. A worker unwind releases only its exact volatile owner, recovers an open durable attempt to `delivery_unknown` and fails the daemon closed, preventing a stale `cleanup_in_progress` projection from blocking transactional replacement indefinitely.

Eligible-subset deletion remains descriptor-relative and no-follow, stays beneath scanner-validated candidate directories, rechecks each identity and immediately rescans before persisting public state. Failure retains detected or unavailable truth rather than inventing clear. Raw root/child paths never enter SQLite, IPC, logs or public DTOs; only previous candidate identities are retained in memory, so daemon restart restarts every stability window. This boundary protects ordinary user-computer concurrency; it does not claim a hostile same-UID race-resistant filesystem sandbox. The first installed per-candidate candidate failed closed on the live `.app.bundle` main. Generation 34 contains the narrow correction and supplied one bounded production-timing result: eight stable unreferenced clones were removed while the continuously running ordinary Chrome candidate remained protected. The background-worker/cancellation correction is retained in generation 45; its current-generation clone-deletion field result remains unverified.

The dormant DAP path brackets a targeted Darwin `proc_listpidspath` query for the exact canonical pathname with frozen parent/file identity checks, completes a current-user argv scan, writes a durable PREPARED artifact row, atomically renames the exact entry to an exclusive same-directory quarantine name, repeats the targeted query against that actual pathname, and revalidates before unlink. Any incomplete query, process metadata, argv, ownership, type, device/inode/mode/link, parent, or pathname identity returns a non-removal disposition.

Two artifact P2s remain open and are not hidden by the fail-closed source tests or the historical controlled removals. A daemon crash after canonical-to-quarantine rename can strand the exact quarantine entry because restart recovery does not yet journal/reconcile its private random name. A same-UID adversary can still target the final interval between pathname `fstatat` revalidation and `unlinkat`. Generation 9 and generation 13 each removed one live DAP inside a controlled managed harness; those point results do not resolve the source-level residuals or authorize re-enabling artifact eligibility.

## Activation boundary

These paths have synthetic/owned-child verification, historical owner-approved full-timing Chrome-for-Testing enforcement results, and an opt-in fast Field Lab result. The harness admits exact identities only from its unique test profile tree and rejects every out-of-scope signal before the macOS adapter.

The ordinary daemon default remains report-only. The accepted reference installation is generation 45: Playwright `0.6.0`, other packs `0.4.0`, SQLite v14, frontend schema v5, the unchanged per-candidate clone gate, bounded native uv maintenance and the exact Node compile-cache exception. Generation 44 passed restart/App socket checks and really rolled back to generation 41 reopening its restored v13 database; the unchanged artifact was freshly installed as 45, repeated restart/socket checks and was accepted before restoration of the existing enforce policy. The matching Node-aware App passes installed resource verification and socket compatibility. Earlier resource-repair startup/RSS evidence is dated; current ordinary-window visual/AX acceptance is incomplete despite an unlocked console, and notification authorization remains denied. The same-day native uv completion belongs to recovered generation 39. No new process or clone deletion is claimed for this upgrade. [Current state](current-state.md) owns exact activation and Node automatic-result evidence. These bounded results do not establish multi-day safety, ordinary ambient process cleanup, broad family/version support, physical APFS reclaim or release readiness.

A candidate retains rollback material until acceptance. `DatabaseBackedUp` is a conservative restore boundary; durable `RollbackInProgress` makes physical restoration replayable across transaction-owned selection states. `AcceptanceInProgress` recovers to the prior state; only durable `Accepted` retires the lease. Each replacement needs its own applicable install/restart/rollback evidence.

### Native artifact-reference verification gap

On 2026-09-08, parallel native tests intermittently returned no pathname reference despite an owned open ordinary or `O_EVTONLY` descriptor. The same exact tests passed serially; the cause is unresolved. Current packs disable all artifact admission, and process cleanup does not call this pathname query. Resolve this discrepancy before treating the dormant artifact engine as deletion-ready; the existing quarantine/crash and final-path-swap residuals remain separate.


## Observation and attribution candidate (2026-09-09)

The FD-count read from process metadata is only a sizing hint. The native
sampler retries a saturated descriptor list with bounded additional capacity;
errors, repeated saturation, and the capacity ceiling retain incomplete
visibility. An unsaturated enumeration is a bounded point observation, not an
atomic guarantee against later connection or process-identity changes. Existing
per-signal fresh snapshots, identity checks, arming, and client protections stay
in place; no browser versions or artifact admission flags are expanded.

A complete empty classification can support a clear overview. Missing process,
argument, or classification identity facts produce an unknown empty overview;
a known positive report is still shown. Unrelated socket visibility alone does
not turn an otherwise complete empty classification into a global failure.

`cleanup.tree_gone_without_signal` means the process tree was confirmed absent
without a delivered Unlinger signal. Another actor may have ended it; no natural
exit cause is asserted. It remains a terminal absence record, contributes no
reclaimed-session/process/memory impact, and sends no reclaim notification in
the candidate App. Signal attribution is a necessary condition for reclaim
accounting, not proof of exclusive causation. Memory impact remains an RSS-based
estimate, not a physical-memory measurement.

SQLite v9 preserves the original aggregate in `impact_attribution_legacy`, then
rebuilds the public proved-reclaim contribution from retained durable action
evidence in the same transaction. Incomplete retained history is labeled partial;
raw receipts, task authority, pause and protection are not reset. Managed upgrade
and report-only rollback must retain their exact prior-schema backup contract.

## Native tool-cache maintenance

The active source adapter uses exact `uv 0.11.20 cache prune` on the default
`~/.cache/uv`. Native reference rules decide archive removal; native policy also
removes obsolete source-distribution revisions, outdated cache buckets and
uv-owned cached execution environments. The
owner admitted those rebuildable environments explicitly. Project `.venv` and
user artifacts are outside this operation. No force, CI retention, whole-cache
purge, project script, network request or tool upgrade is part of maintenance.
Other uv versions are unsupported; `0.11.19` predates the upstream symlink fix.

The producer's shared/exclusive cache lock protects cooperating uv operations.
A native exit-2 lock timeout with the in-use warning and no mutation-start marker
is `busy`, with a 15-minute retry
opportunity. Busy is distinct from unknown delivery. A nonzero exit after native
work may mean partial changes; cancellation, timeout or unparsed output carries
no reclaim credit. Ordinary attempts use a weekly clock, including failures and
unknown delivery. Report-only only observes. PREPARED commits before spawning,
and result plus latest availability settle atomically. No restart or lower cache
size can turn uncertainty into success.

One background worker owns the cache cycle; process observation continues.
Lifecycle status includes cache activity, while browser phase describes browser
work. PREPARED commits before the parent creates the launch capability. That
private inherited pipe carries the exact attempt token, enforcement epoch,
proved cache-root device/inode and producer binding; the old raw hidden argv
entry is refused. The supervisor also inherits the already-open no-follow root
directory descriptor, revalidates both identities and checks for a live parent
before native spawn. It binds the native child's working directory with
`fchdir` and passes relative `--cache-dir .`, so replacing the root pathname
cannot redirect that run. The producer pathname receives a final binding check
immediately before spawn.

The supervisor in the same daemon executable owns the native child and reaps it
on parent-pipe closure or cancellation. Nonblocking parent/stderr reads share
one loop; no watcher thread can outlive the child. The native budget is 120
seconds, its lock wait is 15 seconds, and captured native stderr is capped at
64 KiB (the supervisor result at 16 KiB). Native output stays transient.
Successful counts describe uv's human summary (files, or directories
when there are no files), with rounded logical bytes; they are not physical APFS
reclaim and zero does not mean no side effects. Cache-root and producer identities
are revalidated; unexpected linked mutation roots are refused. The capability
is a structural accidental-bypass boundary tied to durable authority, not a
same-UID secret or authentication token. The final producer check still ends in
a pathname-based `exec`; this is not a claim to resist a deliberately hostile
same-UID race.

The producer contract is described in [uv caching](https://docs.astral.sh/uv/concepts/cache/)
and the exact 0.11.20 implementations of [cache pruning](https://github.com/astral-sh/uv/blob/0.11.20/crates/uv-cache/src/lib.rs)
and [source-revision pruning](https://github.com/astral-sh/uv/blob/0.11.20/crates/uv-distribution/src/source/mod.rs).
The latter traverses without following directory symlinks; cache bucket roots,
ancestors and producer marker/lock shapes are checked before native mutation.
The owned, single-link regular `.lock` admits uv's intentional `0666` mode;
[uv-fs sets it explicitly](https://github.com/astral-sh/uv/blob/0.11.20/crates/uv-fs/src/locked_file.rs),
overriding umask. Its directory must still be owned and not group/world writable,
and symlinked or hardlinked locks remain refused. The other marker files retain
the non-group/world-writable requirement.
All mutation tests create their own caches and canaries; never point validation
at a user's existing cache. The active adapter and native test lane are under
`crates/unlinger-daemon/src/tool_cache.rs` and `tool_cache_tests.rs`.

The explicit native lane checks real removal and retained references, cached
package usability before/after native pruning, shared-holder busy deferral,
installed `0.11.19` shared-lock interoperability, reverse exclusive-lock blocking
of ordinary operations in both versions, external symlink canaries and the built
daemon's authorized capability, raw-hidden-entry refusal, root pathname swaps,
producer swaps and pre-spawn/in-flight parent-EOF supervisor paths. It does not
upgrade either tool or accept a caller-supplied cache root:

```bash
cargo build -p unlinger-daemon --bin unlingerd
UNLINGER_UV_BINARY=/absolute/path/to/staged-uv-0.11.20 \
UNLINGER_UV_INSTALLED_BINARY=/absolute/path/to/uv-0.11.19 \
UNLINGER_UV_TEST_PYTHON=/absolute/path/to/python3 \
UNLINGER_UV_SUPERVISOR_BIN="$PWD/target/debug/unlingerd" \
  cargo test -p unlinger-daemon --lib tool_cache::tests -- --ignored --test-threads=1
```

### Why npm verification is retired

Exact npm `11.19.0` / bundled cacache `20.0.4` verification removes the entire
`_cacache/tmp` tree without a producer-wide exclusion lock. The bundled Git
fetcher uses that same tree while an installation is active. The isolated
[concurrency probe](../scripts/npm-cache-concurrency-probe.py) pauses a real local
Git clone after it succeeds: the control completes (exit 0); interleaved native
verify succeeds with all three counters zero, removes the live tree, and the
resumed install fails with `ENOENT` (exit 254). It uses no network packages and
changes neither npm nor cacache. The old runtime adapter and driver are removed.
Stored v12 results remain separate historical evidence and are never uv credit.
Legacy `no_op` is presented as completed maintenance, since those counters cover
content GC and do not prove that tmp/index work had no effects.

```bash
python3 scripts/npm-cache-concurrency-probe.py \
  --node /path/to/node --npm /path/to/npm/bin/npm-cli.js \
  --cacache /path/to/npm/node_modules/cacache --git /usr/bin/git
```

The probe requires Python 3.9+, Node `26.7.0`, npm `11.19.0`, and cacache `20.0.4`.
Exit 0 means the negative admission evidence reproduced, not that maintenance
is safe. By default it removes only its own fixtures; `--evidence-dir` must name
a new directory and retains test fixtures/logs there for inspection.

### Why pnpm 11.21.0 is not admitted

The native `store prune` command does not satisfy the concurrent-use requirement
for unattended maintenance. In the inspected 11.21.0 distribution,
`storeController/prune` unconditionally removes `storeDir/tmp`, while
`createCafsStore.tempDir` allocates active Git-fetch directories there. The Git
fetcher still needs that directory for checkout and package import after clone.
No shared exclusion protects this interval from a separate prune process.

The [isolated concurrency probe](../scripts/pnpm-prune-concurrency-probe.py)
reproduces this using an unmodified pnpm distribution and a local Git dependency.
A test-owned Git wrapper pauses after the real clone succeeds, before returning
to pnpm. The control resumes immediately and installs successfully. The second
case runs native prune against the same test-owned store before resuming:

| Case | Active temporary directory | Prune exit | Install exit |
| --- | --- | --- | --- |
| Control, no prune | retained | not run | 0 |
| Prune during the paused fetch | deleted | 0 | 1 (`ENOENT`, checkout cwd missing) |

Prune even reports zero removed files/packages in this second case: those
counters do not account for the active temporary tree it removed. A successful
prune or a successful probabilistic install/prune race is therefore insufficient
admission evidence. This proves one failed concurrent installation, not loss of
existing project content or a defect in every pnpm version.

Run the opt-in probe with Python 3.9+, Git, Node and an existing pnpm 11.21.0
JavaScript CLI entry (it installs no tool and downloads no package):

```bash
python3 scripts/pnpm-prune-concurrency-probe.py \
  --node /path/to/node --pnpm /path/to/pnpm/bin/pnpm.mjs
```

Exit zero means **the expected admission blocker was reproduced**, not that
maintenance is safe. The probe uses fresh isolated home/cache/config/data/store
directories, local `git+file:` input and disabled package scripts. It removes
only its own disposable fixture tree. `--evidence-dir /path/to/new-directory`
instead retains those fixtures and logs; an existing directory is refused.

The native command also reaches global virtual-store and dlx/global-install
cleanup; its complete scope needs separate admission proof. Checking that no
pnpm process or temporary directory exists before launching prune cannot prevent
a new installation from starting afterwards. Reconsider this family only with a
producer-supported concurrency/containment mechanism and fresh counterexample
tests. Do not substitute process-name checks, custom recursive deletion, or
require every task to register around the missing mechanism.

## Node compile-cache exception

The owner approved this exception to producer-native maintenance on 2026-10-09.
Only Node `26.7.0` on Apple Silicon is admitted. Discovery uses the current user's
Darwin default temporary directory and the exact Node version/architecture/V8
tag/UID bucket beneath `node-compile-cache`; it does not consume `TMPDIR`,
`NODE_COMPILE_CACHE`, custom cache configuration or project paths as authority.
Other buckets and every directory remain untouched. The producer is selected
from fixed installation locations, bound by file identity, and queried with a
cleared environment and fixed version/built-in arguments only; queries inherit
the daemon working directory and never load project input.

The pinned [Node implementation](https://github.com/nodejs/node/blob/v26.7.0/src/compile_cache.cc)
and [header indices](https://github.com/nodejs/node/blob/v26.7.0/src/compile_cache.h)
define the file format and atomic temporary-file publication. Node treats a
missing compile-cache file as a cache miss and can rebuild it; this disposable
semantics permits normal concurrent Node execution without an open-file or
process-age heuristic. Safe owned single-link regular files with Node's exact
temporary-name shape remain untouched outside the frozen plan. They do not block
maintenance of validated final files. A temporary name does not exempt symlinks,
directories, hard links or writable/foreign objects from whole-bucket refusal.
The scanner requires current-user-owned, single-link regular files, eight
lower-case hex names, the five-word header, exact payload length and payload
CRC. Symlinks, hard links, subdirectories, foreign contents, writable shapes,
unsupported versions and incomplete validation prevent deletion. Inspection is
bounded to 65,536 directory entries, 2 GiB of validated final-file bytes and
120 seconds per scan. Payload CRC is
validated with a fixed 64 KiB buffer, including larger native files; every file
must fit in the remaining whole-scan byte budget.

A descriptor-held frozen plan is rescanned before the first effect. PREPARED
commits before execution; the exact token/epoch lease is checked before each
file removal. Producer/root/bucket/file identity is revalidated, and `unlinkat`
is relative to the proved bucket descriptor with no recursive operation.
Pause, Disarm, Drain and fail-close cancel that lease permanently; Resume does
not restore it. A pre-effect changed final-file plan may return `busy`
and wait 15 minutes. Other completed/failed attempts retain the weekly clock.
Unknown delivery or an interrupted PREPARED action fails the daemon closed,
with no success counts inferred from later observations.

This is an ordinary producer-concurrency boundary, not a hostile same-UID
filesystem sandbox. A normal atomic producer replacement can occur between
the last pathname validation and `unlinkat`; that name remains disposable
compile cache, while logical-byte accounting uses the validated file length.
Successful results count completed unlinks, including an explicit zero, and
estimate logical bytes. They do not claim inode-atomic accounting or measured
physical APFS reclaim. Partial/failed/unknown results receive no removal credit.
SQLite v14 keeps Node authority separate from uv and retired npm evidence;
App/CLI present its optional v5 result separately from browser impact.

The real-producer test deletes only a test-created cache, retains its exact
Node child, checks a subsequent import in that same process and checks offline
regeneration in a fresh child. It never uses the user's default cache:

```bash
UNLINGER_NODE_TEST_BIN=/absolute/path/to/node-26.7.0 \
  cargo test -p unlinger-daemon --lib \
    real_node_cache_survives_concurrent_import_and_regenerates_offline \
    -- --ignored --nocapture --test-threads=1
```
