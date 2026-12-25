# Unlinger

**The work ended. Its processes should too.**

[简体中文](README.zh-CN.md) · [Getting started](docs/GETTING_STARTED.md) · [How it works](docs/ARCHITECTURE.md)

Unlinger maintains abandoned automation resources on macOS: verified browser-process leftovers, exact Chrome clone residue, and specifically admitted rebuildable tool caches. A native menu-bar App shows what is running, why a session is protected, and what cleanup actually achieved.

**Experimental developer preview, built from source.** The daemon defaults to **report-only**. Automatic cleanup requires a separately enabled service and every safety gate. There is no signed/notarized download, multi-day reliability claim, or general integration with every AI-agent task.

## What you can do

- **Maintain uv caches automatically.** Source supports native `uv 0.11.20..=0.20.x cache prune` for the default `~/.cache/uv`, including uv-owned cached execution environments. The producer's lock protects active uv work; a busy cache is deferred for 15 minutes. Healthy enforce mode schedules ordinary upkeep weekly, while process observation continues on its own schedule. App/CLI show independent availability and durable native results. The reference installation includes this capability; [current state](docs/current-state.md) records its bounded field evidence and remaining reliability limits. It does not upgrade uv, adopt custom cache locations, or clean project `.venv` directories and user artifacts.

- **Maintain the default Node compile cache automatically.** Source admits Node `26.7.0+` (`v26.x`) on Apple Silicon, at the current user's Darwin default temp location and exact producer-version/V8-tag bucket. Healthy enforce mode performs weekly maintenance without task registration. Unlinger validates the Node file format and frozen file identities, records PREPARED, and removes only admitted regular files; directories, custom locations, unknown content and project/user artifacts remain protected. Safe native temporary files remain untouched while validated final files are maintained independently; newly published final files defer the frozen plan. Pause cancels the exact attempt even if Resume follows immediately. App/CLI show this result separately from uv and browser impact, with Unlinger's file counts and logical-size estimates. The reference installation includes this family. [Cache safety](docs/SAFETY.md#node-compile-cache-exception) explains the concurrency boundary; [current state](docs/current-state.md) owns installation and actual automatic results.

- **Notice when automatic maintenance has stopped.** A live daemon that reports terminal Failed produces a persistent Home warning and a red menu-bar indicator, independently of OS notification permission. Pause, observe-only mode and loss of connection retain their own meaning.
- **Keep observing while cleanup finishes.** The source daemon continues monitoring sessions and owner lifetimes while a process cleanup waits for exit and revival checks. It runs one process cleanup at a time, honours intervening protection or Pause, and keeps the cleanup in progress until its actual result is settled.
- **See browser leftovers and their explanation.** Native snapshots, explicit compatibility, protection reasons and redacted local history.
- **Track a command's browser lifetime.** `unlinger task run -- COMMAND` registers an exact command owner. Its compatible Playwright CLI sessions become candidates after the task ends; release alone never authorizes cleanup.
- **Explain ordinary Playwright protection precisely.** Source recognizes the evaluated `playwright-core` `1.62.0..=1.80.9999` daemon shape (including pre-release builds). Without exact lifetime evidence from a supported host adapter, the App says that explicitly and leaves the session untouched. Operator schema v1 and `unlinger session` provide the adapter primitive; no Codex adapter drives it automatically yet.
- **See actual process cleanup.** Completed receipts with a durable delivered signal drive reclaimed-session/process counts and estimated memory impact. A tree that ends without a signal remains visible as ended without intervention. Repeated observations are compressed; they are not counted as cleanup.
- **Inspect and safely clean one exact disk-residue family.** Chrome code-sign clone count and logical size are visible. The source daemon leaves them unchanged in its default report-only mode; valid enforce mode evaluates each exact candidate independently and removes only candidates that were unchanged across two observations and have no executable, absolute-argument or matching cleanup-helper reference. A live candidate stays protected without blocking stable unreferenced siblings. Ordinary Chrome and Chrome Helpers running outside candidate directories do not block stale-clone cleanup. Current source durably records every attempted removal as a path-free outcome with aggregate counts, reports an interrupted attempt as delivery-unknown instead of inferring success from a later smaller count, and presents that result in the source App. Profiles, browser data and runtime artifacts remain outside this path. The reference installation has durable clone-result authority; an earlier generation supplied one bounded field result: with ordinary Chrome continuously open, eight stable stale clones were removed and its one live clone remained protected. This is not multi-day evidence, and logical bytes are not guaranteed physical APFS reclaim.

| Surface | Current boundary |
| --- | --- |
| Platform | macOS 14+; Apple silicon verified; Intel/universal unverified |
| Browser | Chrome for Testing and bare `chrome-headless-shell` in bounded range `143.0.0.0..=180.0.0.0` |
| Command-owned integration | Playwright CLI from `playwright-core` `1.62.0..=1.80.9999` (including pre-release tags), with the issued session inherited unchanged |
| Optional existing-session integration | Ordinary Playwright CLI from `playwright-core` `1.62.0..=1.80.9999` (including pre-release tags), only with an exact host owner lease; source primitive and tests exist, automatic host adapter and field evidence do not |
| Other recognized families | agent-browser and Puppeteer; automatic eligibility requires a controllerless tree and every hard gate; no controlled field evidence for these families |
| Always protected | Ordinary Chrome, headed/manual or attached sessions, standard/shared/persistent profiles, unverified controllers and incomplete identity |

[Support truth](docs/SUPPORT.md) distinguishes recognition, automatic eligibility and field evidence.

npm `11.19.0` / cacache `20.0.4` verification is retired after an exact concurrency counterexample; [npm evidence](docs/SAFETY.md#why-npm-verification-is-retired) also demonstrates why zero native counters do not prove no side effects. pnpm `11.21.0` is excluded from unattended cache maintenance: a controlled native-prune test interrupted an active Git dependency installation. The [cache safety guide](docs/SAFETY.md#why-pnpm-11210-is-not-admitted) includes the exact boundary and an isolated reproducer.

## Try it without installing a service

You need Rust **1.98.0**, macOS command-line developer tools and Git. The App additionally needs **Swift 6.0+**; its bundle verification uses Python 3 (no ripgrep dependency).

```bash
git clone https://github.com/IndelibleVivi/unlinger.git
cd unlinger
cargo build --locked --release --workspace
./target/release/unlinger doctor --source-only
./target/release/unlinger scan --dry-run
./scripts/preview.sh
```

`preview.sh` runs one report-only reconciliation with its own temporary database, socket and lock, prints a redacted receipt, then removes only that temporary state. It does not install a LaunchAgent or send cleanup signals. Only protected sessions is an expected result when no verified abandoned session exists.

This preview serves frontend schema v5 and operator v1, and creates/opens SQLite
v14. Older nonempty database schemas are refused unchanged; automatic historical
migration and v3/v4 frontend compatibility have been retired. Preserve existing
state and follow the [installed runbook](docs/INSTALLED_DOGFOOD.md) for replacement
and rollback.

The [getting-started guide](docs/GETTING_STARTED.md) continues with an interactive isolated daemon, an executable command-lifetime example, optional service installation and uninstall. The [task guide](docs/TASKS.md) gives the exact browser configuration and integration contract.

## How cleanup earns permission

![Unlinger process-cleanup architecture](docs/architecture.svg)

The daemon owns classification, durable task/optional-host lifetime evidence and cleanup authority. It checks exact process identity, browser and controller versions, ownership, active clients and profile protections, then requires the ordinary age/stability/abandonment gates. A detached ordinary Playwright controller with no exact host lifetime remains protected; age, PPID 1 and an idle socket do not substitute for intent. Enforcement also needs explicit mode authorization. Each signal is journalled and revalidated; a terminal receipt follows absence and revival checks. Separately, the Chrome clone path uses per-candidate identity across two 15-minute storage observations, complete native candidate-reference proof and no-follow descriptor-relative deletion of only the eligible subset, followed by an immediate rescan. The App displays daemon-owned results and never initiates deletion.

The [architecture guide](docs/ARCHITECTURE.md) explains these boundaries in English and Chinese and links the editable diagram source.

## Native App

```bash
swift test --package-path apps/UnlingerApp
apps/UnlingerApp/scripts/bundle.sh
open apps/UnlingerApp/build/Unlinger.app
```

The App connects to the separately installed daemon. Without one, it reports unavailable. The generated bundle is locally ad-hoc signed; it is not a distributable notarized release. It supports English and Simplified Chinese, a menu-bar popover and an ordinary Dock window. Quitting the App leaves an installed daemon running. See the [App guide](apps/UnlingerApp/README.md) for development previews and notification limits.

## Evidence and limits

The maintainer's reference installation has controlled task-owned CfT-152 cleanup receipts: two deliberately created sessions, 16 processes reclaimed, and matching App impact. Isolated full-timing task tests cover both exact CfT versions. These prove those cases; they do not establish unattended multi-day safety or broad browser support. [Current state](docs/current-state.md) separates source, CI, installed runtime and field evidence, including unresolved issues in the disabled artifact engine.

Normal runtime is local-only: no account, telemetry, cloud sync or normal-operation network calls. Raw process arguments and browser/profile paths remain transient; persisted history and diagnostic exports use typed redacted records. Building downloads dependencies. See [privacy](docs/PRIVACY.md) and [safety](docs/SAFETY.md).

## Documentation

| Reader's question | Guide |
| --- | --- |
| How do I try, install or remove it? | [Getting started](docs/GETTING_STARTED.md) |
| How does my script participate? | [Task-owned sessions](docs/TASKS.md) |
| How can a host provide exact lifetime evidence? | [Operator IPC](docs/IPC.md#optional-host-session-owner-commands) |
| Why is a session protected? | [Support](docs/SUPPORT.md), [signature packs](docs/SIGNATURES.md), [safety](docs/SAFETY.md) |
| Which component owns the result? | [Architecture](docs/ARCHITECTURE.md), [IPC](docs/IPC.md), [App contract](apps/UnlingerApp/Contract/README.md) |
| What was actually verified? | [Current state](docs/current-state.md), [acceptance levels](docs/PRE_V0_1_ACCEPTANCE.md), [Field Lab](docs/FIELDLAB.md) |
| How do managed upgrades and rollback work? | [Installed-service runbook](docs/INSTALLED_DOGFOOD.md) |
| What is the longer product contract? | [Working specification](docs/SPEC.md), [implementation coverage](docs/IMPLEMENTATION_PLAN.md) |

## Licensing and provenance

Software, scripts, rules and functional fixtures use [SUL-1.0](LICENSE). Documentation, architecture diagrams and project image assets use [CC BY-NC-SA 4.0](LICENSE-DOCUMENTATION.md). This is **source-available**, not OSI open source: SUL allows personal/noncommercial and internal business use, while distribution or provision to others must be free of charge and noncommercial. See [the scope map](LICENSING.md) and [material provenance](docs/PROVENANCE.md).
