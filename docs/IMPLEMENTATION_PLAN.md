# Unlinger 0.1 implementation plan

## 当前建设主线（2026-10-25 校准）

项目的主线仍是 **integration-independent ambient cleanup**：工作消失后，让已被证明
无主且隔离的 automation 残留自然退出，让用户不必逐次判断、包装命令或维护 hooks。
SPEC 的 install-and-forget 与安全条件继续成立。任务 wrapper、host-owner primitive、
菜单栏与 cache adapters 分别提供已有价值，不能据此宣布普通 agent browser 的
zero-touch 问题已经解决。

目前是具备较深安全执行能力的 developer preview，Phase 2 尚未退出。浏览器 process
路径已经贯通 native observation、deterministic gates、精确 signal、durable receipt
和 App impact，但 controller-bearing 普通会话缺乏可证明的真实 task terminal 事件，
且浏览器/控制器只接纳已验证的精确版本。CACHE-01/03 与 Chrome clone 是已经接通的
独立维护路径；它们也共同依赖一个能持续工作、能拒绝不确定副作用的 daemon。

连续建设按以下结果推进；这次请求授权重新安排建设顺序，没有放宽任何 cleanup gate：

1. **先完成长期驻留的存储与失败边界。** 先前 idle WAL lifetime 减少了 last-close
   checkpoint/sidecar 重建；真实 generation-49 field 又暴露 cleanup action PREPARED
   的 `SQLITE_BUSY`。当前 source 收敛为 clones 共享一个 active connection mutex，
   每次短 operation 独立 transaction，guard 不跨 native/signal/grace。保留 FULL、
   组件/path identity、PREPARED、unknown-delivery 与 terminal Failed；外部 writer
   仍有原两秒 timeout。同步移除 pre-v14 migration ladder 和 v3/v4 frontend projections，
   直接 create/open v14、只服务 frontend5/operator1。Process cleanup 继续 single-flight，
   与 observation/owner reconciliation 贯通。Native deleted-executable 已得到 owned-child
   反例验证；它保持 incomplete/protected，不能以任意 mapped region 替代 executable proof。

2. **以实际可用的 integration-independent lane 推进 browser admission 与验收。**
   Controllerless core 不等待 Codex adapter。下一次接纳版本必须针对当前真实 producer
   组合，包含 positive fixture、nearest normal counterexample 和精确 owned-browser
   production-timing 验证，再独立完成安装与自然使用观察。精确版本策略是当前安全
   手段，长期需要可重复的兼容性维护；不能把扩展 allowlist 当成无须证据的常规升级。
3. **把真实使用、恢复与 distribution 连起来。** 安装后的正常使用应持续得到可解释的
   automatic result，sleep/wake、故障、资源压力与升级不丢失权限边界。控制实验、
   bounded observation 与 multi-day ambient acceptance 分别记录。等这些证据成立后
   再推进 signing、universal build 和更新发布；不以更多 UI 状态代替可靠性与覆盖。

Host-native adapter 仍是值得继续的增强：宿主必须在 controller 创建与真实 task terminal
边界提供 exact binding；外部观察者无法从同一个仍然活着的 detached controller 判断
“用户稍后还会调用”还是“任务已经结束”。因此 HOST-01 继续保留，既不成为 core 的
强制依赖，也不伪装成已实现的 Codex integration。DAP、pnpm/npm 及未接纳 families
保持既有边界，不能为追求覆盖绕过已发现的反例。

**当前安装与验收边界（2026-12-26）：** 已从 `5f3e1f9`（继 `b8abdb0` + `05dafa0` 后）升级至 **accepted generation 62**（`ReadyEnforce`，`problem_count: 0`，SQLite v14 / frontend v5 / operator v1 / `devtools_active_port = false` 不变）。本轮修复了 generation 60 过夜观测暴露的 `StorageWorker` 与主循环 `scan_in_progress` / `cache_activity` 同刻度自撞竞态（`ipc.rs` 按 lane 解耦并发门禁并保留 `has_unattributed_cleanup_flag()` 与 operator 静止语义），新增 `unlinger service prune-generations --keep 3 --json` 并在 `accept-candidate` 与 prune 时自动同步已存在的 `~/.local/bin/unlinger` 托管软链接。已完成 `60 -> 61 -> rollback 60 -> 62` 事务验证与两轮 `7 + restart + 7`，实机 prune 回收 59 个旧 generation 与 31 个旧失败快照（814,327,602 逻辑字节；`generations` `670M -> 36M`、`failed-generations` `121M -> 416K`），并刷新安装且拉起了最新 `Unlinger.app`。运行约 21 分钟后，generation 62 已自动完成一次无引用 Chrome 克隆清理（`9 -> 1` 候选、`17,262,762,007 -> 1,575,835,626` 逻辑字节，保留 1 个正在被 Chrome 引用的活跃克隆），系统盘 `/` 可用空间从 `4.6Gi` 回升到 `10Gi`；持续运行 4 小时 20 分钟保持健康 `ready_enforce`、`phase: "clear"`、零报错、零新误报观测（尚无新的浏览器进程回收回执）。前序 `b8abdb0` + `05dafa0` / generation 60 的 Wave 1 + Wave 2 解锁与 42 天告警清除证据详见 [current-state](current-state.md)。

**历史安装与验收边界（2026-11-14）：** 52 因14天历史清理删除仍被 retry block
引用的终态事件，于11月8日进入 Failed；SQLite结构完整性检查正常。已保全证据，
owner明确批准仅释放旧受控测试的block，并将验证后的52作为report-only过渡点。
一次operator retry之后，旧实例仍Failed；事务重启恢复fresh52，socket与App检查通过后，
52已按明确授权接受为report-only过渡点。source f4d5fdb及exact-source CI43520496029通过。
旧49在真实快照的隔离probe中也会再次触发同一retention缺口，不能冒称当前rollback健康。
修复版53已通过7+restart+7，真实rollback52由旧daemon重开restored v14健康静止；
同artifact fresh54已安装。54严格串行首轮7通过，
重启后的两项写入检查返回store_error；同期系统卷降至125MiB且shell实际ENOSPC，
但两项mutation的底层SQLite原因未暴露。先前协调器重启重叠导致的一轮失败不计通过。
host写余量恢复后，两分钟write/fsync观察与54完整7+restart+7通过，54已accept且PATH已54。
当前App已安装、旧包保留，Home/History/Settings/native popup/真实失败detail通过；早先GUI
导出面板Save禁用，后续新面板已完成真实导出，JSON/0600/脱敏检查通过，旧面板原因未证实。
CLI脱敏0600导出也已通过。54production-timing
field在pre-signal相关事实完整性核验失败，零process/artifact actions；guard已恢复健康
静止report-only。path-free精确诊断及FAILED receipt误等timeout的harness修正已source完成，
fmt/strict clippy/464 Rust/131 Swift/release/bundle/隔离7+restart+7通过。source576fc19及
exact-source CI43531658142通过；已完成55→真实旧54/v14重开→fresh56，各候选均完成
严格串行7+restart+7与App读回后accept56。56production-timing managed field在378.89秒
通过：8个测试进程清空、9条process actions、两次revival、zero artifacts、同代重启后不重发，
普通Chrome原root身份保留。guard收容后已恢复原enforce，PATH56、无lease、健康静止。
旧54失败block保留且原因未回溯确定；该受控pass不是ambient或multi-day验收。
另一次52 registry目录open卡住经事务重启恢复，OS原因未证实。原51→49→52及其7+restart+7为
10月25日历史证据。精确状态由[current-state](current-state.md)维护。

**本轮发现与修正：** 原49 production field 在 action PREPARED 遇 BUSY/5，零 process/
artifact actions；source 收敛为 shared active connection。26b400d 的 candidate50 暴露
uv released metadata parser 错误及旧固定 socket mutation IDs 的 replay 问题，已在
f45778e 修正。原50并发 socket timeout 的唯一原因仍未证明；没有扩大server上限或重发
不确定 mutation。旧49的后续 DiskFull/13 来自本轮实际磁盘满，不能与旧 SHMSIZE 混因。

**Historical installed baseline (2026-09-21):** generation 39 / SQLite v13 is accepted and
healthy `ReadyEnforce`; the matching schema-v5 App is installed. Both are built
from `89001f5`.
Exact uv/uvx 0.11.20 is installed. Generation 38 of the same artifact passed
App/socket checks and restart, really rolled back to generation 36 reopening
v11, then fresh generation 39 repeated the checks before acceptance and arm.
The native-lock 0666 admission correction passed 405 Rust tests, 11 real uv
isolated tests, 104 Swift tests, bundling, Accessibility and exact-head CI.
[Current state](current-state.md) owns live-cache results and unresolved field
issues. Current enforcement retains the process and clone gates; runtime
artifacts remain disabled. Earlier controlled browser/clone receipts are
historical evidence, not generation-39 or multi-day acceptance.

**Historical installed checkpoint (2026-10-09):** accepted generation 45 / SQLite
v14 is healthy `ReadyEnforce`; PATH resolves to its exact CLI and the Node-aware,
resource-repaired schema-v5 App is installed. Final artifact `346daa9` passes
[exact-head CI](https://github.com/IndelibleVivi/unlinger/actions/runs/37890561746).
Generation 44 passed restart/socket checks, really rolled back to the old
41/v13 daemon, then the unchanged artifact freshly installed as 45 and repeated
checks before acceptance and restoration of the existing enforce policy.
The earlier recovery checkpoint was 40→39/v13→41; recovered generation 39's
normal uv result is 20,267 entries / 399,402,598 logical bytes. Generation 45's
normal Node result is 26,090 files / 343,549,504 validated logical bytes, with
SQLite/v5/CLI agreement and 88 healthy/enforce readbacks across 17m31s. Source history
Accessibility passed 463 traversals; that checkpoint’s ordinary-window visual/AX,
notification delivery and ad-hoc login-item acceptance remain incomplete.
The owner-approved Node exception is tracked as CACHE-03 below.

**Historical installed repair checkpoint (2026-10-20):** the exact failed generation-45
instance was transactionally replaced and its existing enforce policy restored.
The repaired source retains safe native Node temporary files outside the frozen
final-file plan, preserves first-failure diagnostics, uses daemon same-millisecond
history order and gives terminal failure a persistent Home/status-item indication.
It passes 438 Rust tests (16 opt-in ignored), 131 Swift tests /19 suites, relocated
bundling, 11 verifier tests, isolated socket 7 + restart + 7, and both default
history and service-failed Home Accessibility/RSS lanes. Artifact `e8faf7a` passes [exact-head CI](https://github.com/IndelibleVivi/unlinger/actions/runs/39448729783). Generation 46 passed socket/restart checks, actually rolled back to healthy old 45/v14, then the unchanged artifact freshly installed as 47 and repeated checks before acceptance and restoration of enforce. The matching App passed Home/History/Settings and native-popup interaction; current-state owns normal maintenance and runtime evidence.

**October-21 operational checkpoint:** generation 47 completed normal Node
maintenance (3,833 files / 26,612,788 validated logical bytes) at 01:05:30 +08.
At 11:48:56 a later SQLite shared-memory I/O error failed the instance closed;
kernel records for that exact sidecar show ENOSPC. Transactional same-generation
replacement restored healthy `ReadyEnforce` and the original policy. The source
artifact is unchanged; storage pressure remains a host constraint.

## Authority and status language

- Product/technical scope: [`SPEC.md`](SPEC.md), still a working draft.
- This file owns implementation coverage and tranche status; it may change technique, not product meaning or safety thresholds.
- Volatile source/installed/field/release truth: [`current-state.md`](current-state.md).
- Claim levels: [`PRE_V0_1_ACCEPTANCE.md`](PRE_V0_1_ACCEPTANCE.md).
- Exact support/evidence vocabulary: [`SUPPORT.md`](SUPPORT.md) and Rust-validated [`support-matrix.v1.json`](support-matrix.v1.json).

`implemented` means the canonical source path exists with focused evidence. `verified` names the exact gate that passed. Source-complete, isolated, installed, activated, field-accepted and released are separate states.

## Coverage ledger

| ID | Intended outcome | Current implementation/evidence | Remaining boundary | Status |
| --- | --- | --- | --- | --- |
| CACHE-01 | automatic upkeep of rebuildable tool caches using native retention, without task registration | exact uv 0.11.20 native prune and producer lock; owner-approved cached environments; owned background worker/supervisor; SQLite-v13 PREPARED/result/recovery plus isolated retired npm evidence; source supervisor launch requires a private PREPARED token/epoch/root/producer capability, an inherited proved root descriptor and a live parent before native spawn; raw hidden argv is refused; additive v5 App/CLI projection; busy deferral | source distinguishes transient unavailability from proved unsupported producers; host storage pressure; sustained ambient evidence; npm verify retired after exact concurrency failure | accepted56/enforce reports available; scheduled native uv maintenance completed during its armed field window with zero native counters, which do not establish no effects; see current-state for the dated result |
| CACHE-02 | extend native upkeep to pnpm stores without task registration | exact 11.21.0 source inspection and an isolated local-Git control/interleaving probe | native prune deletes an active Git-fetch temp directory and makes install fail; a producer-supported concurrent-use and containment mechanism is required before adapter/integration work | blocked on producer behavior; no pnpm runtime adapter, schema migration or installed change |
| CACHE-03 | automatic default Node compile-cache maintenance without task registration | owner-approved native-command exception; exact Node 26.7.0/Apple-Silicon producer/default Darwin bucket, header/length/CRC validation, safe temporary entries retained outside the frozen final-file plan, SQLite-v14 independent PREPARED/result/recovery, shared worker with sticky lease cancellation, optional v5 App/CLI own accounting | sustained ambient evidence; host storage pressure | accepted56/enforce reports available; scheduled Node maintenance during its armed field window completed 2,833 validated final-file unlinks /21,114,444 logical bytes; earlier results retain their original dates |
| DET-01..03 | deterministic evidence, hard gates and confidence states | native/redacted fixture corpus, shared rule-pack sessionizer, exact CfT allowlist (`151.0.7922.34`, `152.0.7977.42`), controller fail-closed, two observations and durable abandonment grace | broader real corpus and controller/version evidence; exact task-owned CfT 151/152 controlled points are verified | source implemented; fixture verified |
| RUN-01 | startup/periodic/exit/wake/pressure observation | coalesced native hints plus periodic fallback; each trigger begins with a fresh snapshot; pressure never lowers gates; source process cleanup, storage and cache work have independent single-flight owners; process grace/revival waits and recursive storage deletion do not suspend ordinary observation/owner reconciliation; process completion wakes a fresh cycle and shutdown joins the exact worker | real sleep/wake, sustained pressure and watched-exit field evidence | accepted56 retains separate process/storage/cache/observation owners and shared active-store serialization; source cancellation/join tests, installed restart and current-generation managed cleanup pass; real sleep/wake and sustained-pressure acceptance remain open |
| RUN-02 | frozen TERM→rescan→exact KILL→postscan→revival | exact identity revalidation, PREPARED-before-signal journal, delivery-unknown recovery, owned-child tests, historical generation-9/13 points, and generation-15 process-only full-timing pass | ambient real eligible incident, broader families and chaos; generation 23 adds a task-owned CfT-152 controlled point | source mechanics and generation56 production-timing managed cleanup/revival/restart pass; ordinary ambient evidence remains open |
| RUN-03 | remove only admitted low-risk artifact | exact DAP engine, targeted pathname-reference + complete argv proof, quarantine and durable artifact journal remain tested but dormant; source and installed packs disable admission | crash-after-quarantine and final same-UID swap P2s; sockets/PID files; explicit future re-enable decision | implemented capability, disabled by source and installed policy |
| STORE-01 | bounded redacted durable authority | source v14 uses one shared active serialized connection and direct bootstrap; previous accepted49 had the earlier idle keeper and has exposed action-PREPARED BUSY; path-free SQLite-handle errno remains available during configuration; source and installed v14 retain independent Node and uv cache authority plus the SQLite-v11 chrome code-sign-clone cleanup attempt/result authority (PREPARED before deletion, terminal result committed with the latest residue observation, recovery to `delivery_unknown`) on top of v10 session-owner leases, v9 action-attribution repair, v8 task ownership, v7 observation spans/independent impact and the retained event/recovery/mutation authority | long-running retention and a real current-generation clone result; historical SQLite I/O causes remain distinct and partly unproved | shared-connection/path-identity and active-retry retention regressions pass; 55→exact old54/v14→fresh56 rollback/open, repeated socket/restart and current-generation durable process-action field pass |
| IPC-01 | local single-shot operator + App protocols | schema v1 operator/lifecycle preserved; schema v5 strict App surface adds impact/residue/span facts plus an additive optional latest storage cleanup-result summary (typed outcome, timestamps and aggregate counts only); installed App decodes and presents that optional field; source serves only frontend v5/operator v1 and rejects retired v2/v3/v4 before dispatch; bounded 0600 socket/eight workers; shared action policy | broader dogfood observation and a fresh current-generation clone result | single-contract source/isolated checks and installed55/56 each 7+restart+7 pass using fresh mutation IDs; no legacy endpoint remains active in source or accepted56 |
| APP-01 | trustworthy private native client | strict v5 DTOs, packaged localization/fixture ownership in Contents/Resources and relocated executable verification, cancellable phase-aware transport, pre-send durable journal, no-resend reconciliation, stored snapshot/history presentation rebuilt once per state transition and published only on value change, exact snapshot coherence, product/version-aware browser phases/session/coverage/settlement plus durable impact, typed storage-residue status/eligibility and path-free storage-cleanup-result presentation, cleanup-outcome history index with observation evidence anchored at terminal cleanup, server-owned observation spans in detail, eager bounded Home sections, stable SwiftUI identity, one outer Accessibility element per history link, bilingual VoiceOver copy, native stable popup controls, transient popover root lifetime, direct closed-window host detachment and one 340×420 content contract across hosts | multi-day App dogfood; packaged notification delivery; external menu-host placement; unresolved historical intermittent layout trigger | current source passes 131 Swift tests /19 suites, verifier/resource/bundle gates; matching single-v5 App installed, prior bundle retained, ordinary Home/History/Settings/native-popup and GUI diagnostic export verified, with fresh56 reconnection/Home. Earlier fixture AX/RSS measurements retain their date/artifact scope |
| APP-02 | bounded local notifications and routing | off/attention/attention-and-reclaims, first-refresh baseline, seen suppression, durable claim-before-schedule, health episodes, current OS permission, reusable AppKit window with its own router, independent popover router and consuming menu-to-window route handoff | best-effort bounded polling is not gap-free; packaged notification observation | installed; host isolation/notification routing/window host source tests pass, but current OS authorization is denied and delivery remains unverified |
| APP-03 | basic private usability | Settings/About, App and connected daemon versions, explicit quit semantics, `SMAppService.mainApp` menu-client login item with typed failures | ad-hoc login-item behavior may depend on macOS bundle policy; owner observation | source implemented |
| DIST-01 | transactional install/update/rollback and release | immutable generations plus acceptance-scoped prior manifest/plist/database lease; durable crash-replayable rollback intent; schema-preserving cross-generation containment; executable-material validation; recoverable report-only restart; redacted public service JSON; real generation-9, generation-14→13, generation-16→15, generation-18→17, generation-24→23, generation-28→27, generation-29→27, generation-31→30, generation-33→32 and generation-35→34 rollback/open | sustained dogfood, universal, signing/notarization, packaging/update | accepted56 is healthy ReadyEnforce with no lease after exact55→old54/v14→56 rollback/open, both candidates’ restart/socket checks, App readbacks and managed field acceptance |
| PRIV-01 | local/private and truthful publication boundary | no runtime account/network/telemetry; redacted IPC/store; owner-private App state; public-safe notification routes; private continuity outside Git | repeat the boundary review before any future visibility change | implemented; tracked candidate/diff scan verified |
| TEST-01 | executable pre-v0.1 contract | Rust current-v14 bootstrap/reopen/refusal, policy/IPC/service-lease fixtures; Swift transport/state/browser-projection/impact/residue/history/detail/notification/settings/router/AppKit-host tests; 50-incident fixture plus real Accessibility-tree external-RSS gate; one current v5 fixture bundle gate; isolated and installed report-only live-socket checks | packaged notification, multi-day and release gates | source576fc19 and CI43531658142 pass; 464 Rust/16 opt-in ignored (local RUST_TEST_THREADS=2), strict fmt/clippy/release/doctor/dry-run, Swift131/19, bundle and isolated7+restart+7 pass. Installed55/56 each pass serial7+restart+7;56 full-timing managed field passes in378.89s |
| BGX-01 | browser-ghost product surface without changing daemon authority | canonical Swift browser overview projection, phase/session/coverage/settlement/detail UI, accessibility copy and rendered fixture QA | superseded by the installed BGX-2 atomic daemon projection | historical source tranche; installed successor active |
| BGX-02 | daemon-owned atomic browser truth and generated compatibility support | schema-v4 contract, v3 transition endpoint, atomic overview, typed compatibility, rule-generated catalog, v4 App and CLI projection | broader dogfood observation | historical installed baseline on generation15; sole schema-v5 successor is accepted/activated on56, with current socket/restart and installed App Home/History/Settings/resource/export checks |
| IMPACT-01 | make completed work visible without trusting noisy history | SQLite v7 independent impact rows/aggregate, exact recent-settlement lookup, observation spans, cleanup-only App history, v5 impact UI and partial-backfill disclosure | longer retention; installed task cleanup now projects actual impact | source/isolated verified; generation-23 cleanup receipt and live App impact readback agree |
| RESIDUE-01 | identify and automatically clean exact Chrome code-sign clone residue without widening deletion | bounded exact-root scanner; per-candidate identity across two consecutive 15-minute observations; canonical complete snapshot with executable/absolute-argv and exact cleanup-helper reference gates; a referenced candidate remains protected without blocking stable unreferenced siblings; enforce-only descriptor-relative no-follow eligible-subset deletion, immediate truthful rescan, typed aggregate reference/eligibility and APFS caveat; no path persistence or App deletion command; durable attempt authority — PREPARED before deletion, terminal result plus real latest residue observation in one transaction, `delivery_unknown` recovery that never infers attribution from a later lower count, and a public summary with no path, candidate or attempt identity; current source runs the cycle on one background worker with exact token/epoch cancellation before each new candidate/entry and exact-owner unwind release | longer ambient evidence, additional upstream clone shapes, physical-reclaim observation and one real current-generation clone deletion/result; installed worker/cancellation mechanics lack a new current-generation clone-deletion field point | historical generation 34 completed one production-timing result with ordinary Chrome continuously open: 9→1 candidates and 13,273,958,043→1,474,884,227 logical bytes; the live candidate remained referenced and protected. Generation56 retains the durable result authority without widening deletion. Focused tests prove prompt Pause, sticky cancel, truthful partial counts, main-lane progress and panic fail-close; no new generation56 clone-deletion result is claimed |
| ENF-01 | current process-only enforcement policy | installed Playwright `0.6.0` plus `0.4.0` agent-browser/Puppeteer; exact CfT 151/152 with zero artifact admission/actions | multi-day dogfood, ordinary ambient eligible process incident and recurring host storage pressure | accepted56 has restored the original enforce policy; its own production-timing managed field proves eight test-tree members absent, two revival checks, zero runtime-artifact actions, exact ordinary Chrome root preservation and restart without resend |
| TASK-01 | command-lifetime browser cleanup with real impact | gated task run preserving inherited descriptors, the SQLite-v8 task authority retained by source and installed v14, exact native CLI registry/socket verification, active client/work protection, immutable release and existing journal/impact; isolated CfT 151/152 and historical installed CfT-152 cleanup | host-specific multi-call adapters and manual App task action; ordinary ambient/multi-day evidence | foundation retained in accepted56/enforce and current v14/v5; installed socket/restart/rollback proof passes; the new managed controllerless field is not a new task-owned or host-owned receipt or an automatic host adapter |
| HOST-01 | optional exact lifetime evidence for an existing ordinary Playwright session name | SQLite-v10 lease generations retained by source and installed v14, path-free registry selector, same-user peer and exact-child owner activation, `session run` host-command wrapper, exact native controller binding, immutable release, client/visibility guards, Playwright `0.6.0` exact ordinary controller version `1.62.1`, and explicit App protection copy | a zero-touch Codex adapter requires host-native task/thread lifecycle plus a trustworthy thread-to-controller/session binding; a later hook/observer, turn-level `Stop` event or shell wrapper cannot adopt an existing controller under the current exact-owner contract, and a reused long-lived controller cannot be rebound into a fresh owner generation | foundation retained in accepted56/enforce and current v14/v5; installed socket/restart/rollback proof passes; the new managed controllerless field is not a new task-owned or host-owned receipt or an automatic host adapter |
| DOG-01 | Phase-2 zero-touch ambient proof and ordinary daily usefulness | controllerless exact orphan path, scheduler, daemon, receipts and installed generation56 process-only policy exist; HOST-01 generic ownership and the per-candidate clone gate remain installed; historical bounded ordinary-machine clone cleanup retained | ordinary integration-independent eligible process cleanup and multi-day evidence; host-owned acceptance separately requires host-native reserve/activate/release; continue native-coverage and clone/result observations across natural activity | accepted56/enforce has its own successful production-timing managed controllerless cleanup/restart proof and bounded healthy observation; ordinary ambient and multi-day acceptance remain open |
| BGX-03 | owner-triggered App task-finished action | command-owned CLI integration now has persisted report-only semantics through TASK-01; a separate manual App action is not implemented | host task identity must be supplied rather than inferred from an App click | not implemented as an App action |
| BGX-04 | distributable private/public alpha | current ad-hoc private bundle only | universal build, signing, notarization, packaging, update and binary-publication gates | source-preview licensing selected; binary release work remains planned and separate |


## Tranche coverage and dated implementation evidence

1. **Protocol/authority fence — implemented:** source server accepts only operator v1 and frontend v5; retired frontend v2/v3/v4 and unknown schemas receive typed refusal before dispatch; lifecycle remains v1-only.
2. **SQLite v7 authority — implemented:** v6 authority plus observation spans, independent cleanup impact/detail, lifetime aggregates, typed storage-residue observation and atomic migration/backfill.
3. **Shared policy and control linearization — implemented:** projection and current frontend commit call the same policy under the lifecycle/status serialization boundary; replay precedes current lifecycle denial.
4. **Strict Swift transport/state — implemented:** exact DTOs, phase-aware uncertainty, pre-send journal, status-only restart reconciliation and concurrency generations.
5. **Browser-first UI/notifications/usability — implemented:** one daemon-owned atomic browser projection, presentation-only Swift mapping cached once per state transition, truthful readiness/freshness, typed session compatibility/coverage/settlement/detail copy, stable identity, bilingual accessibility, independent per-host navigation with consuming handoff, bounded notifications/routing and menu-client login item.
6. **Contracts/support — implemented:** one active v5 contract/fixture path, with retired schema refusal, acceptance levels, source/evidence support matrix, and separate volatile installed truth.
7. **Source + isolated gate — BGX-2 verified locally and at exact remote head:** full Rust/Swift/build/bundle/doctor/dry-run passed; the same isolated report-only database passed seven live-socket tests before and after daemon restart. Exact-head macOS `backend` run `33608082841` repeated the repository format/lint/test/release/frontend/bundle gate for implementation head `19c58e5`.
8. **Installed migration lane — verified historically:** exact-head CI, real generation-9 v5 rollback/open, generation-12 reinstall, installed App and daemon/App restart reconciliation passed. Generation 12 was accepted; generation 13 was later installed and accepted, but its own lease was not executed before acceptance.
9. **BGX-2 atomic product contract — installed:** frontend schema v4 preserves the transitional v3 endpoint, moves browser phase/compatibility/coverage/settlement authority into one daemon snapshot, generates the support catalog from embedded rules, and powers the installed App plus `unlinger browser status`.
10. **Process-only activation — level 4 complete:** exact-head CI; generation-14 report-only install/restart and real rollback to generation 13; generation-15 fresh reinstall/restart/App checks/accept; full-timing managed process-only cleanup with zero artifact actions; final containment; explicit arm; later stable sweep.
11. **Impact + residue source tranche — source-complete and isolated verified:** v5/v7 makes successful work durable and visible, admits exact CfT 152 in source, compresses observation noise, and detects the exact Chrome code-sign clone family as observe-only. Full local source/build/bundle, two-pass isolated v5 socket and final exact-source 456-probe Accessibility/RSS gates passed; implementation head `53142bd` also passed exact-head macOS CI run `33872302035`.
12. **Impact + residue installed lane — Level 3 complete, recovery verified:** generation 16 installed/restarted report-only, passed v5 App checks and really rolled back to generation 15/v6; generation 17 freshly reinstalled, repeated v5 App/restart checks, was accepted, explicitly armed and stayed healthy through a later sweep. The 2026-09-08 terminal Failed/report-only incident was recovered through exact-instance restart, fresh readiness and explicit re-arm. The real-clone observer fix then passed generation-18 install/restart/App/real rollback to 17, followed by generation-19 reinstall/restart/App/live-observation/accept/arm. This is not a generation-19 controlled signal or CfT-152 field result.
13. **Task lifetime — implemented and installed:** TASK-01 records actual command lifetime and preserves all cleanup gates. Generation 23 supplied the controlled task-owned terminal cleanup and visible App impact; generation 47 retains the same task contract on installed SQLite v14; its October-25 readback is terminal Failed/effective report-only. There is no new process-cleanup receipt. Host-specific multi-call adapters and a generic manual App action remain unimplemented.
14. **Observation truth — installed:** SQLite v9 action attribution, bounded descriptor enumeration and honest no-intervention/empty-overview presentation are active inside generation 47; focused/full source gates and historical v10→v11 migration, rollback and App/socket checks pass. No new terminal process cleanup has exercised action attribution in the installed generation.
15. **Ordinary host ownership — installed foundation:** exact Playwright `1.62.1` discovery and optional session-owner lifecycle add evidence without changing session names, browser/product allowlists, default mode or signal gates. Source and installed migration/App/socket/activation gates pass. A bounded Codex feasibility review established that external hooks cannot adopt an already-existing controller under the exact-child registrar contract and that turn-level `Stop` or thread-close hints do not carry the required exact controller/session binding. A real zero-touch adapter therefore needs Codex host support at controller start and task terminal points; the adapter and an ordinary owner-bound field receipt remain open.
16. **Installed dogfood lane — fresh transaction and activation complete:** generation 24 installed report-only, restarted, migrated v8→v10 and really rolled back to the old generation-23 daemon reopening v8. Fresh generation 25 repeated migration/restart/App checks and was accepted/armed; generation 27 later repeated its own transaction and was accepted/armed. After generation-28 recovery, generation 29 installed the mapped-vnode/recovery candidate, passed restart and App/socket checks, really rolled back to generation 27, and the exact artifact was freshly installed, accepted and armed as generation 30. Generation 31 then installed `c272942`, passed restart and App/socket checks, really rolled back to generation 30, and the exact artifact was freshly installed, accepted and armed as generation 32. Generation 33 repeated the lane for `a8aed45`, really rolled back to generation 32, and the exact artifact was freshly installed, accepted and armed as generation 34. Generation 35 then installed `a9355fa`, migrated v10→v11, passed restart/App checks and really rolled back to generation 34 reopening v10; the same exact backend artifact was freshly installed, accepted and armed as generation 36.
17. **Chrome clone automatic cleanup — installed and bounded field-verified:** the exact scanner retains each prior candidate identity independently. A complete native snapshot protects only the candidate referenced by an executable/absolute argv path or matching-suffix cleanup helper, while incomplete global proof protects every candidate. A healthy ready unpaused enforce daemon may remove only stable unreferenced candidates through descriptor-relative no-follow deletion followed by an immediate truthful rescan. Report-only can project a mixed referenced-plus-eligible aggregate without mutation. Generation 32 first exposed the live `.app.bundle` missing-fact case and safely made no mutation. Generation 34 installed the narrow exact-main correction; two production-interval observations with ordinary Chrome continuously open removed eight stable stale candidates, retained the one live candidate and reduced observed logical bytes from 13,273,958,043 to 1,474,884,227. Eighteen focused tests, complete local gates and exact-head CI pass. Longer ambient evidence and physical-reclaim observation remain open.
18. **Phase-2 dogfood exit — integration-independent core first:** validate the admitted controllerless path on the current candidate with production timing, then obtain ordinary integration-independent cleanup and multi-day ambient observation with zero ordinary-browser terminations. Core acceptance does not wait for a Codex adapter. The host-owned lane has its own additional gate: a supported host must drive exact owner/controller binding at creation and real task termination before its ordinary-session field receipt can be accepted. A hook, observer or command wrapper is not accepted as zero-touch evidence for that host integration; neither a harness-created incident nor its receipt establishes ambient acceptance.
19. **BGX-4 distribution — future lane:** universal build, signing, notarization, packaging and updating remain distinct owner-controlled gates after product/field acceptance.

## Scope/order notes

- **Tool-cache upkeep is owner-approved parallel scope (2026-09-20).** CACHE-01 uses producer-native reference/retention rules without per-task registration. The owner approved CACHE-03 on 2026-10-09 as the exact Node compile-cache exception, including transactional installation and automatic activation. It does not wait for a Codex browser owner adapter or enable runtime artifacts. SPEC §7.6 owns both accepted scopes.

- **Historical frontend contracts are retired.** The sole dogfood baseline is v14/v5. v2/v3/v4 fixtures and compatibility projections have been removed from the current tree; Git retains their history, and requests receive typed refusal.
- **Frontend receipt authority is App-scoped.** Current schema-v5 mutation behavior retains the durable receipt contract; schema-v1 CLI/service ordinary behavior remains compatible; lifecycle commands never enter frontend schemas.
- **Notifications are bounded and best-effort.** Duplicate avoidance is preferred: durable claim occurs before one OS schedule attempt. A mode change never replays suppressed history. Ambiguous count/CPU/RSS/age/pressure has no notification authority.
- **BGX-1 changed presentation only and is now historical source groundwork.** BGX-2 is the authorized successor source tranche: it may change the frontend protocol and rule-derived public projection, but it must not widen detection or cleanup admission, replace the installed service, or change report-only mode.
- **One current frontend boundary.** The source App and ordinary public DTOs use v5; only operator v1 can carry lifecycle commands. Do not reintroduce multi-version branches without an actual supported caller and owner decision.
- **Task release and activation remain separate.** TASK-01 records command lifetime through operator IPC; the frontend overview still contains no task/lifecycle mutation or activation authority.
- **Optional host ownership is evidence, not a new cleanup authority.** HOST-01 keeps the ordinary Playwright session name, exact registry namespace and controller version; unsupported, absent, active, reused or unproved ownership stays protected. It does not satisfy the install-and-forget product contract until a supported host itself supplies exact task/thread-to-controller binding and drives reserve/activate/release. Turn-level hooks, external observers and `session run` wrappers do not meet that zero-touch contract. Controllerless core cleanup remains integration-independent.
- **Runtime-artifact capability remains DAP-only, and current admission is none.** Source and installed packs suppress every DAP candidate while preserving the dormant implementation and both P2 residuals for a separate decision. Chrome clone cleanup is a separate storage-residue family with its own exact-root/process/stability gates; it neither enables nor reuses runtime-artifact authority.
- **The installed claim is narrow.** Generation 23 has its own rollback/reinstall/App evidence, active generation-bound enforcement and a controlled task-owned CfT-152 receipt with actual App impact. It does not establish an ordinary ambient incident, multi-day behavior or complete current-generation managed restart/containment harness acceptance.

## Verification and completion

Narrow tests run first. A level-2 claim then requires:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
cargo run -p unlinger-cli -- doctor --source-only --json
cargo run -p unlinger-cli -- scan --dry-run --json
cd apps/UnlingerApp
swift test
scripts/bundle.sh
scripts/pre-v0.1-smoke.sh
scripts/accessibility-memory-smoke.sh
```

Owner-only live CfT harnesses remain ignored in workspace tests. Generation 15 retains the complete historical managed process/restart/containment point. Generation 23 adds its own task-owned CfT-152 process-cleanup and App-impact evidence, as detailed in [current-state](current-state.md). The current installed App has packaged-resource and ordinary Home/History/Settings/session-detail/diagnostic-export evidence; earlier RSS and fixture measurements keep their artifact/date scope. Generation 47 has fresh installed v14 restart/socket evidence after its unchanged artifact passed actual generation46-to45/v14 rollback/open. The inherited September-22 terminal clone result is not a current-generation deletion. A supported automatic host adapter, an ambient ordinary eligible process incident, multi-day dogfood, artifact re-enable, Intel/universal, signing/notarization/distribution and public alpha remain separate gates. Full-spec completion requires every ledger row, including DOG-01 and BGX-04, to reach its applicable verified state; completing HOST-01 alone does not complete the specification.
