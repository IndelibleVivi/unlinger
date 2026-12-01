# Unlinger — Repo Contract

## Authority & Scope

- `docs/SPEC.md` owns the 0.1 product/safety contract (changes to meaning, thresholds, supported families, or order require owner decision). `docs/IMPLEMENTATION_PLAN.md` owns tranche coverage. `docs/current-state.md` owns volatile source, candidate, installed generation, field-verified, and release status.
- Origin conversations/exports are private provenance only — never copy, stage, commit, or quote them here.
- **Licensing (`LICENSING.md`):** SUL-1.0 for functional software; CC BY-NC-SA 4.0 for documentation, diagrams (`docs/architecture.mmd` -> `docs/architecture.svg`), and project images. Preserve upstream terms and do not reopen settled licensing choices during routine work.

## Canonical Layout & Compatibility Policy

- `crates/unlinger-core`: platform-independent identity, incident graph, frozen cleanup plans, executor.
- `crates/unlinger-protocol`: current frontend schema-v5 / operator-v1 DTOs & fixture decoders (no lifecycle commands).
- `crates/unlinger-rules`, `rules/*.toml`: embedded signature packs (parameterized data; every eligibility expansion needs a positive fixture + nearest normal counterexample).
- `crates/unlinger-macos`: Darwin `libproc`/`sysctl`/vnode identity, exact Chrome clone scanner, native signals (never `/bin/ps`, process-name kills, or broad PGID kills).
- `crates/unlinger-daemon`, `crates/unlinger-cli`: scheduler, SQLite v14 store, IPC server, transactional `unlinger service` lifecycle, `task run`, optional `session run` (`docs/TASKS.md`, `docs/IPC.md`).
- `apps/UnlingerApp`: thin SwiftPM menu-bar client (`BrowserOverviewSnapshot` / `BrowserHistoryMapper` present daemon-owned authority; `StablePopUpButton` + eager Home `VStack`; `Contract/v5` fixture source only).
- `fixtures/macos`: unmistakably synthetic/redacted topologies only.
- **Current compatibility policy:** Create/reopen SQLite v14 only (reject older/newer nonempty stores unchanged; never restore pre-v14 migration ladders). Serve frontend v5 and operator v1 only (reject retired v2/v3/v4 with typed `unsupported_schema`). `HistoryStore` clones share one mutex-owned connection with independent per-operation transactions (never restore idle-keeper + per-op connections or contention retry workarounds). Retention must preserve terminal cleanup events referenced by active retry blocks.

## Hard Safety, Privacy & Lifecycle Boundaries

- **Report-only & DAP disabled:** Daemon default is `report-only`. Every source/installed pack keeps `devtools_active_port = false` — do not admit/delete browser profiles or runtime artifacts without an explicit new owner decision resolving the known P2 quarantine/TOCTOU residuals.
- **Scoring & protection:** A score explains/ranks; it never authorizes cleanup. Standard profiles, headed/manual sessions, attached CDP browsers, persistent/shared profiles, other users, system processes, Unlinger, and its ancestors are protected. Keep full argv/paths out of persisted history; runtime has no telemetry, account, or cloud sync.
- **Managed lifecycle & anti-self-lock:** Inspect `unlinger service status` and use the transactional `unlinger service` CLI rather than ad-hoc `launchctl` or manual plist/binary copies. Managed `Failed` is terminal (a passing scan never rehabilitates it). When the user authorizes repairing/restoring the installed service, that grant covers the necessary transactional recovery/replacement and restoring its existing policy — **do not re-request permission merely because docs mention an older generation**.
- **No blind IPC retry:** IPC clients make one bounded attempt (15s client / 3s server); never auto-resend a timed-out mutation or lifecycle command — read back state instead.

## Verification

Run the narrow checks first, then the workspace checks before claiming source completion:
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
cargo run -p unlinger-cli -- doctor --source-only --json
cargo run -p unlinger-cli -- scan --dry-run --json
swift test --package-path apps/UnlingerApp
apps/UnlingerApp/scripts/bundle.sh
apps/UnlingerApp/scripts/pre-v0.1-smoke.sh
apps/UnlingerApp/scripts/accessibility-memory-smoke.sh
```
- Daemon/IPC tests must use explicit temporary DB/socket paths and stay report-only (only isolated `/bin/sleep` owned-child signaling). Never touch default `~/Library` dogfood paths during smoke tests.
- `crates/unlinger-daemon/tests/{cft_fieldlab,managed_cft_fieldlab}.rs` (`--ignored`) require explicit owner approval and acknowledgement env vars (`UNLINGER_FIELDLAB_CFT_APP`, `UNLINGER_FIELDLAB_MANAGED_ACK`, `UNLINGER_FIELDLAB_FULL_TIMING=1`).

## Documentation Triggers

- Keep `README.md` and `README.zh-CN.md` aligned with `docs/GETTING_STARTED.md`; update `docs/current-state.md` whenever source, candidate, installed generation, or field status changes; update `docs/{IPC,SAFETY,SIGNATURES,PRIVACY}.md` with contract changes. Keep private continuity outside Git.
