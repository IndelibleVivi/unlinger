use super::*;
use crate::{DaemonMode, DaemonStatus, HistoryStore, IpcCommand, StartupState};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::sync::atomic::{AtomicU64, Ordering};
use unlinger_protocol::NodeCompileCacheAttemptSummary;

static SEQUENCE: AtomicU64 = AtomicU64::new(0);
struct Fixture {
    temp: PathBuf,
    bucket_name: CString,
}
impl Fixture {
    fn new() -> Self {
        let temp = std::env::temp_dir().join(format!(
            "unlinger-node-cache-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&temp).unwrap();
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o700)).unwrap();
        // Production obtains the canonical Darwin directory. Keep the fixture
        // equivalent; /var is a system symlink and O_NOFOLLOW_ANY rejects it.
        let temp = fs::canonicalize(temp).unwrap();
        let bucket_name = CString::new(format!("v26.7.0-arm64-12345678-{}", unsafe {
            libc::geteuid()
        }))
        .unwrap();
        let value = Self { temp, bucket_name };
        fs::create_dir_all(value.bucket()).unwrap();
        value
    }
    fn root(&self) -> PathBuf {
        self.temp.join("node-compile-cache")
    }
    fn bucket(&self) -> PathBuf {
        self.root().join(self.bucket_name.to_str().unwrap())
    }
    fn seed(&self, name: &str) -> u64 {
        // Public format vector: IEEE CRC32("123456789") = cbf43926.
        // A producer test below separately validates real V8-generated files.
        let mut bytes = Vec::new();
        for value in [MAGIC, 9u32, 9u32, 0xcbf4_3926, 0xcbf4_3926] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(b"123456789");
        fs::write(self.bucket().join(name), &bytes).unwrap();
        fs::set_permissions(self.bucket().join(name), fs::Permissions::from_mode(0o600)).unwrap();
        bytes.len() as u64
    }
    fn seed_sparse(&self, name: &str, payload_bytes: u64, crc: u32) -> u64 {
        use std::io::Write;
        let path = self.bucket().join(name);
        let mut file = File::create(&path).unwrap();
        let length = payload_bytes + 20;
        file.set_len(length).unwrap();
        for value in [MAGIC, 0, u32::try_from(payload_bytes).unwrap(), 0, crc] {
            file.write_all(&value.to_le_bytes()).unwrap();
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        length
    }
    fn adapter(&self) -> Result<NodeCompileCacheMaintenance, CacheDiscoveryError> {
        let producer = std::env::current_exe().unwrap();
        let binding = ProducerBinding::capture(&producer).unwrap();
        NodeCompileCacheMaintenance::open_at(
            &self.temp,
            producer,
            binding,
            self.bucket_name.clone(),
            &|| false,
        )
    }
    fn control(&self, enforce: bool) -> ControlPlane {
        let store = HistoryStore::open(self.temp.join("history.sqlite3")).unwrap();
        let mut status = DaemonStatus::new(
            if enforce {
                DaemonMode::Enforce
            } else {
                DaemonMode::ReportOnly
            },
            std::process::id(),
        );
        status.healthy = true;
        status.ready = true;
        status.startup_state = if enforce {
            StartupState::ReadyEnforce
        } else {
            StartupState::ReadyReportOnly
        };
        status.enforcement_epoch = enforce.then(|| "node-test-epoch".into());
        ControlPlane::new(store, status).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.temp);
    }
}

#[test]
fn node_discovery_distinguishes_supported_unsupported_absent_and_transient() {
    let fixture = Fixture::new();
    let bin = fixture.temp.join("fixed-bin");
    fs::create_dir(&bin).unwrap();
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    let producer = bin.join("node");
    fs::write(&producer, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&producer, fs::Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(&producer, fs::Permissions::from_mode(0o700)).unwrap();
    let info = format!(
        "{{\"version\":\"{SUPPORTED_NODE_VERSION}\",\"arch\":\"{}\",\"tag\":\"12345678\",\"uid\":{}}}",
        std::env::consts::ARCH.replace("aarch64", "arm64"),
        unsafe { libc::geteuid() }
    );
    fs::write(
        &producer,
        format!(
            "#!/bin/sh\nprintf '%s\\n' '{}'\n",
            info.replace('\'', "'\\''")
        ),
    )
    .unwrap();
    fs::set_permissions(&producer, fs::Permissions::from_mode(0o700)).unwrap();
    let meta = fs::metadata(&producer).unwrap();
    assert!(meta.uid() == unsafe { libc::geteuid() });
    assert!(meta.mode() & 0o022 == 0);
    let producer = fs::canonicalize(&producer).unwrap();
    let (path, binding, found) = discover_producer_at(
        std::slice::from_ref(&producer),
        &|| false,
        PRODUCER_QUERY_BUDGET,
    )
    .unwrap();
    assert_eq!(path, producer);
    assert_eq!(binding, ProducerBinding::capture(&producer).unwrap());
    assert_eq!(found.version, SUPPORTED_NODE_VERSION);

    let patch_bump = format!(
        "{{\"version\":\"v26.7.1\",\"arch\":\"{}\",\"tag\":\"12345678\",\"uid\":{}}}",
        std::env::consts::ARCH.replace("aarch64", "arm64"),
        unsafe { libc::geteuid() }
    );
    fs::write(
        &producer,
        format!(
            "#!/bin/sh\nprintf '%s\\n' '{}'\n",
            patch_bump.replace('\'', "'\\''")
        ),
    )
    .unwrap();
    let (_, _, bumped) = discover_producer_at(
        std::slice::from_ref(&producer),
        &|| false,
        PRODUCER_QUERY_BUDGET,
    )
    .unwrap();
    assert_eq!(bumped.version, "v26.7.1");

    for unsupported_version in ["v26.6.9", "v27.0.0"] {
        let wrong = format!(
            "{{\"version\":\"{unsupported_version}\",\"arch\":\"{}\",\"tag\":\"12345678\",\"uid\":{}}}",
            std::env::consts::ARCH.replace("aarch64", "arm64"),
            unsafe { libc::geteuid() }
        );
        fs::write(
            &producer,
            format!(
                "#!/bin/sh\nprintf '%s\\n' '{}'\n",
                wrong.replace('\'', "'\\''")
            ),
        )
        .unwrap();
        let error = discover_producer_at(
            std::slice::from_ref(&producer),
            &|| false,
            PRODUCER_QUERY_BUDGET,
        )
        .unwrap_err();
        assert_eq!(error.availability(), ToolCacheAvailability::Unsupported);
    }

    let missing = fixture.temp.join("missing-bin");
    let error = discover_producer_at(
        std::slice::from_ref(&missing),
        &|| false,
        PRODUCER_QUERY_BUDGET,
    )
    .unwrap_err();
    assert_eq!(error.availability(), ToolCacheAvailability::Absent);

    for script in ["exit 7", "printf malformed"] {
        fs::write(&producer, format!("#!/bin/sh\n{script}\n")).unwrap();
        let error = discover_producer_at(
            std::slice::from_ref(&producer),
            &|| false,
            PRODUCER_QUERY_BUDGET,
        )
        .unwrap_err();
        assert_eq!(error.availability(), ToolCacheAvailability::Unavailable);
    }
    fs::remove_file(&producer).unwrap();
    std::os::unix::fs::symlink(&missing, &producer).unwrap();
    let error = discover_producer_at(&[producer], &|| false, PRODUCER_QUERY_BUDGET).unwrap_err();
    assert_eq!(error.availability(), ToolCacheAvailability::Unavailable);
}

#[test]
fn node_discovery_keeps_timeout_transient() {
    let fixture = Fixture::new();
    let producer = fixture.temp.join("node");
    fs::write(&producer, "#!/bin/sh\nexec /bin/sleep 30\n").unwrap();
    fs::set_permissions(&producer, fs::Permissions::from_mode(0o700)).unwrap();
    let started = std::time::Instant::now();
    let error = discover_producer_at(&[producer], &|| false, Duration::from_secs(1)).unwrap_err();
    assert_eq!(error.availability(), ToolCacheAvailability::Unavailable);
    assert_eq!(error.reason(), "Node producer query timed out");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn node_missing_root_and_supported_bucket_have_distinct_semantics() {
    let fixture = Fixture::new();
    let producer = fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
    let binding = ProducerBinding::capture(&producer).unwrap();
    let bucket_name = fixture.bucket_name.clone();
    fs::remove_dir_all(fixture.root()).unwrap();
    let error = NodeCompileCacheMaintenance::open_at(
        &fixture.temp,
        producer.clone(),
        binding.clone(),
        bucket_name.clone(),
        &|| false,
    )
    .unwrap_err();
    assert_eq!(error.availability(), ToolCacheAvailability::Absent);
    assert_eq!(error.reason(), "Node compile-cache root is absent");

    fs::create_dir(fixture.root()).unwrap();
    fs::set_permissions(fixture.root(), fs::Permissions::from_mode(0o700)).unwrap();
    let error = NodeCompileCacheMaintenance::open_at(
        &fixture.temp,
        producer,
        binding,
        bucket_name,
        &|| false,
    )
    .unwrap_err();
    assert_eq!(error.availability(), ToolCacheAvailability::Absent);
    assert_eq!(error.reason(), "Node cache bucket is absent");
}

#[test]
fn large_validated_native_shape_uses_the_shared_scan_budget() {
    let fixture = Fixture::new();
    // Independent zlib vector for 64 MiB + 1 zero bytes; sparse storage avoids
    // allocating that space on the test volume. Production still reads every
    // byte through its fixed 64 KiB buffer before admitting the entry.
    let bytes = fixture.seed_sparse("12345678", 64 * 1024 * 1024 + 1, 0x0c0b_9a78);
    let small = fixture.seed("abcdef01");
    let adapter = fixture.adapter().ok().unwrap();
    let control = fixture.control(true);
    let (prepared, plan, epoch) = control
        .start_node_compile_cache_if_ready_enforce(10, |_, _| Ok(adapter))
        .unwrap()
        .unwrap();
    let result = plan.unwrap().execute(&control, &prepared, &epoch, || false);
    assert_eq!(result.outcome, ToolCacheOutcome::Completed);
    assert_eq!(result.removed_entry_count, Some(2));
    assert_eq!(result.removed_logical_bytes, Some(bytes + small));
    assert!(fixture.bucket().exists());
    assert_eq!(fs::read_dir(fixture.bucket()).unwrap().count(), 0);
    control.finish_tool_cache_action(&prepared).unwrap();
}

#[test]
fn crc_validation_does_not_stop_after_one_buffer() {
    let fixture = Fixture::new();
    // This is the independent CRC of only the first 65,536 zero bytes. A
    // validator that ignores the last payload byte would incorrectly admit it.
    fixture.seed_sparse("12345678", 65_537, 0xd797_8eeb);
    assert_eq!(
        fixture.adapter().unwrap_err().availability(),
        ToolCacheAvailability::Unavailable
    );
    assert!(fixture.bucket().join("12345678").exists());
}

#[test]
fn aggregate_scan_budget_still_rejects_large_entries_before_effects() {
    let fixture = Fixture::new();
    fixture.seed("12345678");
    fixture.seed_sparse("abcdef01", MAX_SCAN_BYTES - 20, 0);
    assert_eq!(
        fixture.adapter().unwrap_err().availability(),
        ToolCacheAvailability::Unavailable
    );
    assert_eq!(fs::read_dir(fixture.bucket()).unwrap().count(), 2);
}

#[test]
fn validated_files_are_deleted_only_under_prepared_exact_enforce_lease() {
    let fixture = Fixture::new();
    let bytes = fixture.seed("12345678");
    fixture.seed("abcdef01");
    let adapter = fixture.adapter().ok().unwrap();
    let control = fixture.control(true);
    let (prepared, plan, epoch) = control
        .start_node_compile_cache_if_ready_enforce(10, |token, _| {
            assert!(!token.is_empty());
            let latest = control
                .store()
                .latest_node_compile_cache_maintenance()
                .unwrap()
                .unwrap();
            assert_eq!(
                latest.last_attempt.unwrap().outcome,
                ToolCacheOutcome::Running
            );
            assert!(fixture.bucket().join("12345678").exists());
            Ok(adapter)
        })
        .unwrap()
        .unwrap();
    let result = plan.unwrap().execute(&control, &prepared, &epoch, || false);
    assert_eq!(
        result,
        NodeCompileCacheResult {
            outcome: ToolCacheOutcome::Completed,
            removed_entry_count: Some(2),
            removed_logical_bytes: Some(bytes * 2)
        }
    );
    assert!(fixture.bucket().exists());
    assert!(fixture.root().exists());
    assert_eq!(fs::read_dir(fixture.bucket()).unwrap().count(), 0);
    control.finish_tool_cache_action(&prepared).unwrap();
}

#[test]
fn report_only_never_transfers_or_executes_plan() {
    let fixture = Fixture::new();
    fixture.seed("12345678");
    let control = fixture.control(false);
    assert!(
        control
            .start_node_compile_cache_if_ready_enforce(10, |_, _| -> io::Result<()> {
                panic!("report-only must never execute")
            })
            .unwrap()
            .is_none()
    );
    assert!(fixture.bucket().join("12345678").exists());
    assert!(
        control
            .store()
            .latest_node_compile_cache_maintenance()
            .unwrap()
            .is_none()
    );
}

#[test]
fn prepared_failure_never_transfers_a_plan() {
    let fixture = Fixture::new();
    fixture.seed("12345678");
    let control = fixture.control(true);
    let connection = rusqlite::Connection::open(control.store().path()).unwrap();
    connection
        .execute_batch("DROP TABLE node_compile_cache_latest")
        .unwrap();
    assert!(
        control
            .start_node_compile_cache_if_ready_enforce(10, |_, _| -> io::Result<()> {
                panic!("PREPARED failure must prevent execution")
            })
            .is_err()
    );
    assert!(fixture.bucket().join("12345678").exists());
}

#[test]
fn current_store_reopens_uv_authority_without_adopting_node_results() {
    let fixture = Fixture::new();
    let store = HistoryStore::open(fixture.temp.join("current.sqlite3")).unwrap();
    store
        .record_tool_cache_observation(1, ToolCacheAvailability::Available)
        .unwrap();
    let path = store.path().to_owned();
    drop(store);
    let reopened = HistoryStore::open(path).unwrap();
    assert_eq!(HistoryStore::schema_version(), 14);
    let uv = reopened.latest_tool_cache_maintenance().unwrap().unwrap();
    assert_eq!(uv.kind, ToolCacheKind::UvCache);
    assert_eq!(uv.observed_at_unix_millis, 1);
    assert!(
        reopened
            .latest_node_compile_cache_maintenance()
            .unwrap()
            .is_none()
    );
    assert!(reopened.retired_npm_cache_maintenance().unwrap().is_none());
}

#[test]
fn format_integrity_and_foreign_content_block_whole_bucket() {
    for variant in [
        "foreign",
        "wrong-magic",
        "wrong-size",
        "wrong-crc",
        "extra-tail",
        "upper-name",
        "subdirectory",
        "fifo",
        "hardlink",
        "symlink",
        "writable",
    ] {
        let fixture = Fixture::new();
        fixture.seed("12345678");
        let other = fixture.bucket().join("abcdef01");
        match variant {
            "foreign" => fs::write(fixture.bucket().join("notes.txt"), b"user artifact").unwrap(),
            "upper-name" => {
                fixture.seed("ABCDEF01");
            }
            "subdirectory" => fs::create_dir(other).unwrap(),
            "fifo" => {
                let name = CString::new(other.to_str().unwrap()).unwrap();
                assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
            }
            "hardlink" => fs::hard_link(fixture.bucket().join("12345678"), other).unwrap(),
            "symlink" => symlink(fixture.bucket().join("12345678"), other).unwrap(),
            "writable" => fs::set_permissions(
                fixture.bucket().join("12345678"),
                fs::Permissions::from_mode(0o666),
            )
            .unwrap(),
            _ => {
                fixture.seed("abcdef01");
                let mut bytes = fs::read(&other).unwrap();
                match variant {
                    "wrong-magic" => bytes[0] ^= 1,
                    "wrong-size" => bytes[8] ^= 1,
                    "wrong-crc" => bytes[20] ^= 1,
                    "extra-tail" => bytes.push(0),
                    _ => unreachable!(),
                };
                fs::write(&other, bytes).unwrap();
            }
        }
        assert_eq!(
            fixture.adapter().unwrap_err().availability(),
            ToolCacheAvailability::Unavailable,
            "{variant}"
        );
        assert!(fixture.bucket().join("12345678").exists(), "{variant}");
    }
}

#[test]
fn default_tag_only_unknown_version_and_custom_root_are_retained() {
    let fixture = Fixture::new();
    fixture.seed("12345678");
    let unknown = fixture.root().join("v99.0.0-arm64-12345678-501");
    fs::create_dir(&unknown).unwrap();
    fs::write(unknown.join("manual"), b"untouched").unwrap();
    let custom = fixture.temp.join("custom-cache");
    fs::create_dir(&custom).unwrap();
    fs::write(custom.join("file"), b"custom").unwrap();
    let result = fixture.adapter().ok().unwrap().remove_files(&|| false);
    assert_eq!(result.outcome, ToolCacheOutcome::Completed);
    assert_eq!(fs::read(unknown.join("manual")).unwrap(), b"untouched");
    assert_eq!(fs::read(custom.join("file")).unwrap(), b"custom");
    fs::rename(fixture.bucket(), fixture.root().join("unsupported-tag")).unwrap();
    assert_eq!(
        fixture.adapter().unwrap_err().availability(),
        ToolCacheAvailability::Absent
    );
}

#[test]
fn temporary_writer_survives_maintenance_of_frozen_final_files() {
    use std::io::Write;

    let fixture = Fixture::new();
    let bytes = fixture.seed("12345678");
    let adapter = fixture.adapter().ok().unwrap();
    let temporary = fixture.bucket().join("abcdef01.Abc123");
    let mut writer = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temporary)
        .unwrap();
    writer.write_all(b"in-progress").unwrap();
    assert!(fixture.adapter().is_ok());

    let result = adapter.remove_files(&|| false);
    assert_eq!(result.outcome, ToolCacheOutcome::Completed);
    assert_eq!(result.removed_entry_count, Some(1));
    assert_eq!(result.removed_logical_bytes, Some(bytes));
    assert!(!fixture.bucket().join("12345678").exists());
    assert_eq!(fs::read(&temporary).unwrap(), b"in-progress");
    writer.write_all(b" writer continues").unwrap();
    assert_eq!(
        fs::read(&temporary).unwrap(),
        b"in-progress writer continues"
    );
}

#[test]
fn a_newly_published_final_file_is_not_adopted_into_a_frozen_plan() {
    let fixture = Fixture::new();
    fixture.seed("12345678");
    let bytes = fs::read(fixture.bucket().join("12345678")).unwrap();
    let temporary = fixture.bucket().join("abcdef01.Abc123");
    fs::write(&temporary, &bytes).unwrap();
    let adapter = fixture.adapter().ok().unwrap();
    fs::rename(&temporary, fixture.bucket().join("abcdef01")).unwrap();

    assert_eq!(
        adapter.remove_files(&|| false).outcome,
        ToolCacheOutcome::Busy
    );
    assert_eq!(fs::read(fixture.bucket().join("12345678")).unwrap(), bytes);
    assert_eq!(fs::read(fixture.bucket().join("abcdef01")).unwrap(), bytes);
}

#[test]
fn temporary_names_do_not_exempt_unsafe_objects() {
    for variant in ["directory", "symlink", "hardlink", "writable"] {
        let fixture = Fixture::new();
        fixture.seed("12345678");
        let temporary = fixture.bucket().join("abcdef01.Abc123");
        match variant {
            "directory" => fs::create_dir(&temporary).unwrap(),
            "symlink" => symlink(fixture.bucket().join("12345678"), &temporary).unwrap(),
            "hardlink" => fs::hard_link(fixture.bucket().join("12345678"), &temporary).unwrap(),
            "writable" => {
                fs::write(&temporary, b"writer").unwrap();
                fs::set_permissions(&temporary, fs::Permissions::from_mode(0o666)).unwrap();
            }
            _ => unreachable!(),
        }
        assert_eq!(
            fixture.adapter().unwrap_err().availability(),
            ToolCacheAvailability::Unavailable,
            "{variant}"
        );
        assert!(fixture.bucket().join("12345678").exists());
    }
}

#[test]
fn root_bucket_and_file_replacement_cannot_redirect_deletion() {
    for variant in ["root", "bucket", "file", "temp"] {
        let fixture = Fixture::new();
        fixture.seed("12345678");
        let adapter = fixture.adapter().ok().unwrap();
        match variant {
            "root" => {
                fs::rename(fixture.root(), fixture.temp.join("old-root")).unwrap();
                fs::create_dir(fixture.root()).unwrap();
            }
            "bucket" => {
                fs::rename(fixture.bucket(), fixture.root().join("old-bucket")).unwrap();
                fs::create_dir(fixture.bucket()).unwrap();
            }
            "file" => {
                fs::rename(
                    fixture.bucket().join("12345678"),
                    fixture.temp.join("old-file"),
                )
                .unwrap();
                fixture.seed("12345678");
            }
            "temp" => {
                let moved = fixture.temp.with_extension("moved");
                fs::rename(&fixture.temp, &moved).unwrap();
                fs::create_dir(&fixture.temp).unwrap();
                assert_eq!(
                    adapter.remove_files(&|| false).outcome,
                    ToolCacheOutcome::Failed
                );
                fs::remove_dir(&fixture.temp).unwrap();
                fs::rename(moved, &fixture.temp).unwrap();
                continue;
            }
            _ => unreachable!(),
        }
        assert!(matches!(
            adapter.remove_files(&|| false).outcome,
            ToolCacheOutcome::Failed | ToolCacheOutcome::Busy
        ));
        if variant == "file" {
            assert!(fixture.bucket().join("12345678").exists());
        }
    }
}

#[test]
fn pause_then_immediate_resume_never_resurrects_partial_lease() {
    let fixture = Fixture::new();
    fixture.seed("12345678");
    fixture.seed("abcdef01");
    let control = fixture.control(true);
    let adapter = fixture.adapter().ok().unwrap();
    let (prepared, plan, epoch) = control
        .start_node_compile_cache_if_ready_enforce(10, |_, _| Ok(adapter))
        .unwrap()
        .unwrap();
    let pause = std::cell::Cell::new(false);
    let result = plan.unwrap().execute(&control, &prepared, &epoch, || {
        if !pause.get() && !fixture.bucket().join("12345678").exists() {
            pause.set(true);
            control
                .handle_at(
                    IpcCommand::Pause {
                        duration_millis: 1000,
                    },
                    11,
                )
                .unwrap();
            control.handle_at(IpcCommand::Resume, 12).unwrap();
        }
        false
    });
    assert!(pause.get());
    assert_eq!(result.outcome, ToolCacheOutcome::Failed);
    assert!(result.removed_entry_count.is_none());
    assert!(fixture.bucket().join("abcdef01").exists());
    assert!(!control.tool_cache_action_may_continue(&prepared, &epoch));
    control.finish_tool_cache_action(&prepared).unwrap();
}

#[test]
fn node_store_is_independent_recovers_unknown_and_rejects_late_or_uv_results() {
    let fixture = Fixture::new();
    let control = fixture.control(false);
    let store = control.store();
    store
        .record_tool_cache_observation(1, ToolCacheAvailability::Available)
        .unwrap();
    let uv = store.begin_tool_cache_attempt(2).unwrap();
    let prepared = store.begin_node_compile_cache_attempt(3).unwrap();
    let result = NodeCompileCacheAttemptSummary {
        outcome: ToolCacheOutcome::Completed,
        prepared_at_unix_millis: 3,
        completed_at_unix_millis: Some(4),
        removed_entry_count: Some(2),
        removed_logical_bytes: Some(58),
    };
    assert!(
        store
            .complete_node_compile_cache_attempt(&uv, &result, ToolCacheAvailability::Available)
            .is_err()
    );
    assert!(store.begin_node_compile_cache_attempt(4).is_err());
    assert!(store.recover_node_compile_cache_attempt(5).unwrap());
    assert!(!store.recover_node_compile_cache_attempt(6).unwrap());
    assert!(
        store
            .complete_node_compile_cache_attempt(
                &prepared,
                &result,
                ToolCacheAvailability::Available
            )
            .is_err()
    );
    store
        .record_node_compile_cache_observation(7, ToolCacheAvailability::Available)
        .unwrap();
    let latest = store
        .latest_node_compile_cache_maintenance()
        .unwrap()
        .unwrap()
        .last_attempt
        .unwrap();
    assert_eq!(latest.outcome, ToolCacheOutcome::DeliveryUnknown);
    assert!(latest.removed_entry_count.is_none());
    assert_eq!(
        store
            .latest_tool_cache_maintenance()
            .unwrap()
            .unwrap()
            .last_attempt
            .unwrap()
            .outcome,
        ToolCacheOutcome::Running
    );
}

#[test]
fn successful_zero_result_is_durable_and_has_no_native_accounting_fields() {
    let fixture = Fixture::new();
    let store = fixture.control(false).store().clone();
    let prepared = store.begin_node_compile_cache_attempt(1).unwrap();
    let mut result = NodeCompileCacheAttemptSummary {
        outcome: ToolCacheOutcome::Completed,
        prepared_at_unix_millis: 1,
        completed_at_unix_millis: Some(2),
        removed_entry_count: Some(0),
        removed_logical_bytes: Some(0),
    };
    store
        .complete_node_compile_cache_attempt(&prepared, &result, ToolCacheAvailability::Available)
        .unwrap();
    let json = serde_json::to_string(
        &store
            .latest_node_compile_cache_maintenance()
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert!(!json.contains("native_removed"));
    assert!(!json.contains("unlinger-node-cache"));
    let prepared = store.begin_node_compile_cache_attempt(3).unwrap();
    result.prepared_at_unix_millis = 3;
    result.completed_at_unix_millis = Some(4);
    result.outcome = ToolCacheOutcome::Failed;
    assert!(
        store
            .complete_node_compile_cache_attempt(
                &prepared,
                &result,
                ToolCacheAvailability::Unavailable
            )
            .is_err()
    );
}

#[test]
#[ignore = "requires exact supported Node, uses only isolated test-owned cache"]
fn real_node_cache_survives_concurrent_import_and_regenerates_offline() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let node = std::env::var_os("UNLINGER_NODE_TEST_BIN").expect("explicit exact Node binary");
    let node = PathBuf::from(node);
    let binding = ProducerBinding::capture(&node).unwrap();
    let ProducerQuery::Output(output) = read_producer_output(
        &node,
        &["--eval", NODE_INFO],
        &|| false,
        PRODUCER_QUERY_BUDGET,
    ) else {
        panic!("exact Node producer query must succeed");
    };
    let info: ProducerInfo = serde_json::from_str(&output).unwrap();
    let mut fixture = Fixture::new();
    fs::remove_dir(fixture.bucket()).unwrap();
    fixture.bucket_name = info
        .bucket()
        .expect("exact supported version/arch/current-user");
    fs::write(fixture.temp.join("a.cjs"), "module.exports=42").unwrap();
    fs::write(fixture.temp.join("b.cjs"), "module.exports=43").unwrap();
    let script = "const m=require('node:module');m.enableCompileCache(process.argv[1]);const first=require(process.argv[2]);m.flushCompileCache();console.log(first);const rl=require('node:readline').createInterface({input:process.stdin});rl.once('line',()=>{console.log(require(process.argv[3]));m.flushCompileCache();rl.close()});";
    let child = Command::new(&node)
        .args(["--eval", script])
        .arg(fixture.root())
        .arg(fixture.temp.join("a.cjs"))
        .arg(fixture.temp.join("b.cjs"))
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    struct Guard(std::process::Child);
    impl Drop for Guard {
        fn drop(&mut self) {
            if self.0.try_wait().ok().flatten().is_none() {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
    }
    let mut guard = Guard(child);
    let stdout = guard.0.stdout.take().unwrap();
    let mut lines = BufReader::new(stdout);
    let mut line = String::new();
    lines.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "42");
    // The print follows flush; observe a real published file before maintenance.
    let deadline = Instant::now() + Duration::from_secs(10);
    while fs::read_dir(fixture.bucket()).unwrap().count() == 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let adapter = NodeCompileCacheMaintenance::open_at(
        &fixture.temp,
        node.clone(),
        binding,
        fixture.bucket_name.clone(),
        &|| false,
    )
    .ok()
    .unwrap();
    let control = fixture.control(true);
    let (prepared, plan, epoch) = control
        .start_node_compile_cache_if_ready_enforce(10, |_, _| Ok(adapter))
        .unwrap()
        .unwrap();
    let result = plan.unwrap().execute(&control, &prepared, &epoch, || false);
    assert_eq!(result.outcome, ToolCacheOutcome::Completed);
    assert!(result.removed_entry_count.unwrap() > 0);
    control.finish_tool_cache_action(&prepared).unwrap();
    guard
        .0
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"continue\n")
        .unwrap();
    drop(guard.0.stdin.take());
    line.clear();
    lines.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "43");
    assert!(guard.0.wait().unwrap().success());
    let second=Command::new(&node).args(["--eval","require('node:module').enableCompileCache(process.argv[1]);console.log(require(process.argv[2]))"]).arg(fixture.root()).arg(fixture.temp.join("a.cjs")).env_clear().output().unwrap();
    assert!(second.status.success());
    assert_eq!(String::from_utf8(second.stdout).unwrap().trim(), "42");
    assert!(
        !NodeCompileCacheMaintenance::open_at(
            &fixture.temp,
            node.clone(),
            ProducerBinding::capture(&node).unwrap(),
            fixture.bucket_name.clone(),
            &|| false
        )
        .ok()
        .unwrap()
        .entries
        .is_empty()
    );
}
