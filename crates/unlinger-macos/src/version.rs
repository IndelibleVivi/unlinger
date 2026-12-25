use std::collections::BTreeMap;
use std::ffi::{CStr, c_void};
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path};
use std::ptr;
use std::sync::{LazyLock, Mutex};
use unlinger_core::{AppBundleVersion, ExecutableIdentity};

const MAX_APP_ANCESTORS: usize = 8;
const MAX_INFO_PLIST_BYTES: u64 = 256 * 1024;
const MAX_INFO_FIELD_BYTES: usize = 256;
const UTF8_ENCODING: u32 = 0x0800_0100;
const CFT_BUNDLE_ID: &str = "com.google.chrome.for.testing";
const MH_MAGIC_64: u32 = 0xfeed_facf;
const FAT_MAGIC: u32 = 0xcafe_babe;
const CPU_TYPE_X86_64: u32 = 0x0100_0007;
const CPU_TYPE_ARM64: u32 = 0x0100_000c;
const LC_SEGMENT_64: u32 = 0x19;
const MAX_MACHO_LOAD_COMMANDS_BYTES: u32 = 64 * 1024;
const MAX_CSTRING_SECTION_BYTES: u64 = 16 * 1024 * 1024;
const MAX_HEADLESS_SHELL_CACHE_ENTRIES: usize = 64;
const HEADLESS_SHELL_BRAND_MARKER: &[u8] = b"Google Chrome for Testing\0";

type HeadlessShellCacheKey = (u64, u64, u64, i128);
static HEADLESS_SHELL_CACHE: LazyLock<
    Mutex<BTreeMap<HeadlessShellCacheKey, Option<AppBundleVersion>>>,
> = LazyLock::new(|| Mutex::new(BTreeMap::new()));

type CfTypeRef = *const c_void;
type CfAllocatorRef = *const c_void;
type CfDataRef = *const c_void;
type CfPropertyListRef = *const c_void;
type CfDictionaryRef = *const c_void;
type CfStringRef = *const c_void;
type CfErrorRef = *const c_void;
type CfTypeId = libc::c_ulong;
type CfOptionFlags = libc::c_ulong;
type CfIndex = libc::c_long;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreate(allocator: CfAllocatorRef, bytes: *const u8, length: CfIndex) -> CfDataRef;
    fn CFPropertyListCreateWithData(
        allocator: CfAllocatorRef,
        data: CfDataRef,
        options: CfOptionFlags,
        format: *mut CfIndex,
        error: *mut CfErrorRef,
    ) -> CfPropertyListRef;
    fn CFDictionaryGetTypeID() -> CfTypeId;
    fn CFStringGetTypeID() -> CfTypeId;
    fn CFGetTypeID(value: CfTypeRef) -> CfTypeId;
    fn CFDictionaryGetValue(dictionary: CfDictionaryRef, key: *const c_void) -> *const c_void;
    fn CFStringCreateWithCString(
        allocator: CfAllocatorRef,
        value: *const libc::c_char,
        encoding: u32,
    ) -> CfStringRef;
    fn CFStringGetLength(value: CfStringRef) -> CfIndex;
    fn CFStringGetMaximumSizeForEncoding(length: CfIndex, encoding: u32) -> CfIndex;
    fn CFStringGetCString(
        value: CfStringRef,
        buffer: *mut libc::c_char,
        buffer_size: CfIndex,
        encoding: u32,
    ) -> u8;
    fn CFRelease(value: CfTypeRef);
}

struct CfOwned(CfTypeRef);

impl CfOwned {
    fn new(value: CfTypeRef) -> Option<Self> {
        (!value.is_null()).then(|| Self(value))
    }
}

impl Drop for CfOwned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) };
    }
}

pub(super) fn collect_browser_version(
    executable: &Path,
    expected_identity: &ExecutableIdentity,
) -> Option<AppBundleVersion> {
    if let Some(bundle) = collect_app_bundle_version(executable) {
        return Some(bundle);
    }
    collect_headless_shell_version(executable, expected_identity)
}

pub(super) fn collect_app_bundle_version(executable: &Path) -> Option<AppBundleVersion> {
    if !executable.is_absolute() || !is_exact_bundle_executable(executable) {
        return None;
    }
    read_bundle_version(executable)
}

fn collect_headless_shell_version(
    executable: &Path,
    expected_identity: &ExecutableIdentity,
) -> Option<AppBundleVersion> {
    if !executable.is_absolute()
        || executable.file_name().and_then(|name| name.to_str()) != Some("chrome-headless-shell")
    {
        return None;
    }
    let expected_device = expected_identity.device?;
    let expected_inode = expected_identity.inode?;
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_CLOEXEC)
        .open(executable)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.file_type().is_file()
        || metadata.dev() != expected_device
        || metadata.ino() != expected_inode
    {
        return None;
    }
    let size = expected_identity.size.unwrap_or(metadata.len());
    let modified = expected_identity.modified_unix_nanos.unwrap_or_else(|| {
        i128::from(metadata.mtime()) * 1_000_000_000 + i128::from(metadata.mtime_nsec())
    });
    let cache_key = (expected_device, expected_inode, size, modified);
    {
        let cache = HEADLESS_SHELL_CACHE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(cached) = cache.get(&cache_key) {
            return cached.clone();
        }
    }
    let parsed = read_headless_shell_version(&mut file, metadata.len());
    let mut cache = HEADLESS_SHELL_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if cache.len() >= MAX_HEADLESS_SHELL_CACHE_ENTRIES {
        cache.clear();
    }
    cache.insert(cache_key, parsed.clone());
    parsed
}

fn read_headless_shell_version(
    file: &mut std::fs::File,
    file_len: u64,
) -> Option<AppBundleVersion> {
    let slice_offset = resolve_macho_slice_offset(file, file_len)?;
    let (section_offset, section_size) = find_text_cstring_section(file, slice_offset, file_len)?;
    if section_size == 0 || section_size > MAX_CSTRING_SECTION_BYTES {
        return None;
    }
    let absolute_offset = slice_offset.checked_add(section_offset)?;
    let end = absolute_offset.checked_add(section_size)?;
    if end > file_len {
        return None;
    }
    file.seek(SeekFrom::Start(absolute_offset)).ok()?;
    let mut bytes = vec![0_u8; usize::try_from(section_size).ok()?];
    file.read_exact(&mut bytes).ok()?;
    let version = extract_cft_version_from_cstring(&bytes)?;
    Some(AppBundleVersion {
        bundle_id: CFT_BUNDLE_ID.to_owned(),
        short_version: version,
    })
}

fn resolve_macho_slice_offset(file: &mut std::fs::File, file_len: u64) -> Option<u64> {
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut header = [0_u8; 8];
    file.read_exact(&mut header).ok()?;
    let magic_le = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if magic_le == MH_MAGIC_64 {
        return Some(0);
    }
    let magic_be = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    if magic_be != FAT_MAGIC {
        return None;
    }
    let nfat_arch = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
    if nfat_arch == 0 || nfat_arch > 16 {
        return None;
    }
    let target_cpu = if cfg!(target_arch = "aarch64") {
        CPU_TYPE_ARM64
    } else if cfg!(target_arch = "x86_64") {
        CPU_TYPE_X86_64
    } else {
        return None;
    };
    for _ in 0..nfat_arch {
        let mut arch = [0_u8; 20];
        file.read_exact(&mut arch).ok()?;
        let cputype = u32::from_be_bytes([arch[0], arch[1], arch[2], arch[3]]);
        let offset = u64::from(u32::from_be_bytes([arch[8], arch[9], arch[10], arch[11]]));
        let size = u64::from(u32::from_be_bytes([arch[12], arch[13], arch[14], arch[15]]));
        if cputype == target_cpu && offset.checked_add(size)? <= file_len {
            return Some(offset);
        }
    }
    None
}

fn find_text_cstring_section(
    file: &mut std::fs::File,
    slice_offset: u64,
    file_len: u64,
) -> Option<(u64, u64)> {
    if slice_offset.checked_add(32)? > file_len {
        return None;
    }
    file.seek(SeekFrom::Start(slice_offset)).ok()?;
    let mut header = [0_u8; 32];
    file.read_exact(&mut header).ok()?;
    let magic = read_u32_le(&header, 0)?;
    if magic != MH_MAGIC_64 {
        return None;
    }
    let ncmds = read_u32_le(&header, 16)?;
    let sizeofcmds = read_u32_le(&header, 20)?;
    if sizeofcmds > MAX_MACHO_LOAD_COMMANDS_BYTES {
        return None;
    }
    let cmds_end = slice_offset
        .checked_add(32)?
        .checked_add(u64::from(sizeofcmds))?;
    if cmds_end > file_len {
        return None;
    }
    let mut cmds = vec![0_u8; usize::try_from(sizeofcmds).ok()?];
    file.read_exact(&mut cmds).ok()?;
    let mut cursor = 0_usize;
    for _ in 0..ncmds {
        let cmd = read_u32_le(&cmds, cursor)?;
        let cmdsize = usize::try_from(read_u32_le(&cmds, cursor.checked_add(4)?)?).ok()?;
        if cmdsize < 8 || cursor.checked_add(cmdsize)? > cmds.len() {
            return None;
        }
        let command = &cmds[cursor..cursor + cmdsize];
        if cmd == LC_SEGMENT_64 && command.len() >= 72 && c_name_eq(&command[8..24], b"__TEXT") {
            let nsects = usize::try_from(read_u32_le(command, 64)?).ok()?;
            let sections_bytes = command.get(72..)?;
            if nsects > sections_bytes.len() / 80 {
                return None;
            }
            for index in 0..nsects {
                let sect = &sections_bytes[index * 80..(index + 1) * 80];
                if c_name_eq(&sect[0..16], b"__cstring") && c_name_eq(&sect[16..32], b"__TEXT") {
                    let size = read_u64_le(sect, 40)?;
                    let offset = u64::from(read_u32_le(sect, 48)?);
                    return Some((offset, size));
                }
            }
        }
        cursor += cmdsize;
    }
    None
}

fn extract_cft_version_from_cstring(bytes: &[u8]) -> Option<String> {
    let mut matched_version: Option<&str> = None;
    let mut search = 0_usize;
    while let Some(relative) = bytes[search..]
        .windows(HEADLESS_SHELL_BRAND_MARKER.len())
        .position(|window| window == HEADLESS_SHELL_BRAND_MARKER)
    {
        let start = search + relative;
        let is_nul_bounded = start == 0 || bytes[start - 1] == 0;
        if is_nul_bounded {
            if matched_version.is_some() {
                return None;
            }
            let version_start = start + HEADLESS_SHELL_BRAND_MARKER.len();
            let tail = bytes.get(version_start..)?;
            let version_len = tail.iter().position(|byte| *byte == 0)?;
            let version = std::str::from_utf8(&tail[..version_len]).ok()?;
            if !is_valid_four_part_chrome_version(version) {
                return None;
            }
            matched_version = Some(version);
        }
        search = start + 1;
    }
    let version = matched_version?;
    let cross_check = format!("Chrome/{version}\0");
    let cross_bytes = cross_check.as_bytes();
    let has_cross_check = bytes
        .windows(cross_bytes.len())
        .enumerate()
        .any(|(index, window)| window == cross_bytes && (index == 0 || bytes[index - 1] == 0));
    has_cross_check.then(|| version.to_owned())
}

fn is_valid_four_part_chrome_version(version: &str) -> bool {
    if version.is_empty() || version.len() > 64 {
        return false;
    }
    let mut parts = version.split('.');
    let Some(major) = parts.next().and_then(parse_ascii_u64) else {
        return false;
    };
    let rest = [parts.next(), parts.next(), parts.next()];
    if parts.next().is_some() || major < 100 {
        return false;
    }
    rest.into_iter()
        .all(|part| part.and_then(parse_ascii_u64).is_some())
}

fn parse_ascii_u64(part: &str) -> Option<u64> {
    (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| part.parse::<u64>().ok())
        .flatten()
}

fn c_name_eq(field: &[u8], expected: &[u8]) -> bool {
    let end = field
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(field.len());
    &field[..end] == expected
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice: [u8; 4] = bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(slice))
}

fn read_u64_le(bytes: &[u8], offset: usize) -> Option<u64> {
    let slice: [u8; 8] = bytes.get(offset..offset.checked_add(8)?)?.try_into().ok()?;
    Some(u64::from_le_bytes(slice))
}

pub(super) fn collect_crashpad_bundle_version(executable: &Path) -> Option<AppBundleVersion> {
    if !executable.is_absolute() {
        return None;
    }
    let bundle = executable.ancestors().nth(7)?;
    let relative = executable
        .strip_prefix(bundle)
        .ok()?
        .components()
        .map(|component| component.as_os_str().to_str())
        .collect::<Option<Vec<_>>>()?;
    if relative.len() != 7
        || relative[..4]
            != [
                "Contents",
                "Frameworks",
                "Google Chrome for Testing Framework.framework",
                "Versions",
            ]
        || relative[5..] != ["Helpers", "chrome_crashpad_handler"]
    {
        return None;
    }
    let facts = read_bundle_version(executable)?;
    (facts.bundle_id == "com.google.chrome.for.testing" && facts.short_version == relative[4])
        .then_some(facts)
}

fn read_bundle_version(executable: &Path) -> Option<AppBundleVersion> {
    let executable_file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_CLOEXEC)
        .open(executable)
        .ok()?;
    if !executable_file.metadata().ok()?.file_type().is_file() {
        return None;
    }

    let bundle = executable
        .ancestors()
        .take(MAX_APP_ANCESTORS)
        .find(|ancestor| {
            ancestor
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".app"))
        })?;
    let info_plist = bundle.join("Contents/Info.plist");
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_CLOEXEC)
        .open(info_plist)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.file_type().is_file()
        || metadata.nlink() != 1
        || metadata.len() == 0
        || metadata.len() > MAX_INFO_PLIST_BYTES
    {
        return None;
    }
    let mut bytes = Vec::with_capacity(usize::try_from(metadata.len()).ok()?);
    file.by_ref()
        .take(MAX_INFO_PLIST_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if u64::try_from(bytes.len()).ok()? != metadata.len() {
        return None;
    }
    parse_info_plist(&bytes)
}

fn is_exact_bundle_executable(executable: &Path) -> bool {
    let Some(bundle) = executable
        .ancestors()
        .take(MAX_APP_ANCESTORS)
        .find(|ancestor| {
            ancestor
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".app"))
        })
    else {
        return false;
    };
    let Ok(relative) = executable.strip_prefix(bundle) else {
        return false;
    };
    let mut components = relative.components();
    matches!(components.next(), Some(Component::Normal(value)) if value == "Contents")
        && matches!(components.next(), Some(Component::Normal(value)) if value == "MacOS")
        && matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
}

fn parse_info_plist(bytes: &[u8]) -> Option<AppBundleVersion> {
    let length = CfIndex::try_from(bytes.len()).ok()?;
    let data = CfOwned::new(unsafe { CFDataCreate(ptr::null(), bytes.as_ptr(), length) })?;
    let mut error: CfErrorRef = ptr::null();
    let property_list = unsafe {
        CFPropertyListCreateWithData(ptr::null(), data.0, 0, ptr::null_mut(), &raw mut error)
    };
    let _error = CfOwned::new(error);
    let property_list = CfOwned::new(property_list)?;
    if unsafe { CFGetTypeID(property_list.0) } != unsafe { CFDictionaryGetTypeID() } {
        return None;
    }
    let dictionary = property_list.0.cast();
    let bundle_id = dictionary_string(dictionary, c"CFBundleIdentifier")?;
    let short_version = dictionary_string(dictionary, c"CFBundleShortVersionString")?;
    Some(AppBundleVersion {
        bundle_id,
        short_version,
    })
}

fn dictionary_string(dictionary: CfDictionaryRef, key: &CStr) -> Option<String> {
    let key = CfOwned::new(unsafe {
        CFStringCreateWithCString(ptr::null(), key.as_ptr(), UTF8_ENCODING)
    })?;
    let value = unsafe { CFDictionaryGetValue(dictionary, key.0) };
    if value.is_null() || unsafe { CFGetTypeID(value) } != unsafe { CFStringGetTypeID() } {
        return None;
    }
    let length = unsafe { CFStringGetLength(value) };
    if length <= 0 {
        return None;
    }
    let maximum = unsafe { CFStringGetMaximumSizeForEncoding(length, UTF8_ENCODING) };
    let maximum = usize::try_from(maximum).ok()?;
    if maximum == 0 || maximum > MAX_INFO_FIELD_BYTES {
        return None;
    }
    let mut buffer = vec![0_i8; maximum.checked_add(1)?];
    let buffer_size = CfIndex::try_from(buffer.len()).ok()?;
    if unsafe { CFStringGetCString(value, buffer.as_mut_ptr(), buffer_size, UTF8_ENCODING) } == 0 {
        return None;
    }
    let value = unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_str().ok()?;
    (!value.trim().is_empty()).then(|| value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempBundle {
        root: PathBuf,
        executable: PathBuf,
        info_plist: PathBuf,
    }

    impl TempBundle {
        fn new(label: &str) -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("wall clock")
                .as_nanos();
            let root = std::env::temp_dir().join(format!(
                "unlinger-version-{label}-{}-{nonce}",
                std::process::id()
            ));
            let contents = root.join("Synthetic Browser.app/Contents");
            let executable = contents.join("MacOS/Synthetic Browser");
            fs::create_dir_all(executable.parent().expect("executable parent"))
                .expect("create synthetic app bundle");
            let root = fs::canonicalize(root).expect("canonical synthetic app root");
            let contents = root.join("Synthetic Browser.app/Contents");
            let executable = contents.join("MacOS/Synthetic Browser");
            let info_plist = contents.join("Info.plist");
            fs::write(&executable, b"synthetic executable").expect("write executable");
            Self {
                root,
                executable,
                info_plist,
            }
        }

        fn write_plist(&self) {
            fs::write(
                &self.info_plist,
                br#"<?xml version="1.0" encoding="UTF-8"?>
                    <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
                    <plist version="1.0"><dict>
                    <key>CFBundleIdentifier</key><string>com.google.chrome.for.testing</string>
                    <key>CFBundleShortVersionString</key><string>151.0.7922.34</string>
                    </dict></plist>"#,
            )
            .expect("write Info.plist");
        }
    }

    impl Drop for TempBundle {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn reads_exact_bundle_id_and_short_version_from_the_executable_bundle() {
        let bundle = TempBundle::new("exact");
        bundle.write_plist();

        assert_eq!(
            collect_app_bundle_version(&bundle.executable),
            Some(AppBundleVersion {
                bundle_id: "com.google.chrome.for.testing".to_owned(),
                short_version: "151.0.7922.34".to_owned(),
            })
        );
    }

    #[test]
    fn crashpad_requires_the_exact_cft_framework_version_and_is_not_a_browser_root() {
        let bundle = TempBundle::new("crashpad");
        bundle.write_plist();
        let framework = bundle.root.join("Synthetic Browser.app/Contents/Frameworks/Google Chrome for Testing Framework.framework/Versions");
        let helper = framework.join("151.0.7922.34/Helpers/chrome_crashpad_handler");
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        fs::write(&helper, b"synthetic helper").unwrap();
        assert_eq!(
            collect_crashpad_bundle_version(&helper)
                .unwrap()
                .short_version,
            "151.0.7922.34"
        );
        assert_eq!(collect_app_bundle_version(&helper), None);
        let wrong = framework.join("151.0.7922.35/Helpers/chrome_crashpad_handler");
        fs::create_dir_all(wrong.parent().unwrap()).unwrap();
        fs::write(&wrong, b"wrong version").unwrap();
        assert_eq!(collect_crashpad_bundle_version(&wrong), None);
        symlink(framework.join("151.0.7922.34"), framework.join("Current")).unwrap();
        assert_eq!(
            collect_crashpad_bundle_version(
                &framework.join("Current/Helpers/chrome_crashpad_handler")
            ),
            None
        );
    }

    #[test]
    fn rejects_symlinked_bundle_paths_and_info_plists() {
        let bundle = TempBundle::new("symlink");
        bundle.write_plist();
        let alias = bundle.root.join("Alias.app");
        symlink(bundle.root.join("Synthetic Browser.app"), &alias).expect("symlink app bundle");
        assert_eq!(
            collect_app_bundle_version(&alias.join("Contents/MacOS/Synthetic Browser")),
            None
        );

        fs::remove_file(&bundle.info_plist).expect("remove owned test plist");
        let real_plist = bundle.root.join("real.plist");
        fs::write(&real_plist, b"private test plist").expect("write real plist");
        symlink(&real_plist, &bundle.info_plist).expect("symlink Info.plist");
        assert_eq!(collect_app_bundle_version(&bundle.executable), None);
    }

    #[test]
    fn malformed_missing_and_oversized_plists_fail_closed() {
        let bundle = TempBundle::new("malformed");
        fs::write(&bundle.info_plist, b"not a plist").expect("write malformed plist");
        assert_eq!(collect_app_bundle_version(&bundle.executable), None);

        fs::write(
            &bundle.info_plist,
            br#"<?xml version="1.0"?><plist version="1.0"><dict>
                <key>CFBundleIdentifier</key><string>com.google.chrome.for.testing</string>
                </dict></plist>"#,
        )
        .expect("write missing-version plist");
        assert_eq!(collect_app_bundle_version(&bundle.executable), None);

        fs::write(
            &bundle.info_plist,
            vec![b'x'; usize::try_from(MAX_INFO_PLIST_BYTES + 1).expect("bounded test size")],
        )
        .expect("write oversized plist");
        assert_eq!(collect_app_bundle_version(&bundle.executable), None);
    }

    #[test]
    fn nearest_app_bundle_owns_a_nested_exact_executable() {
        let bundle = TempBundle::new("nearest");
        bundle.write_plist();
        let nested_contents = bundle
            .root
            .join("Synthetic Browser.app/Contents/Frameworks/Nested Helper.app/Contents");
        let nested_executable = nested_contents.join("MacOS/Nested Helper");
        fs::create_dir_all(
            nested_executable
                .parent()
                .expect("nested executable parent"),
        )
        .expect("create nested app");
        fs::write(&nested_executable, b"nested executable").expect("write nested executable");
        fs::write(
            nested_contents.join("Info.plist"),
            br#"<?xml version="1.0"?><plist version="1.0"><dict>
                <key>CFBundleIdentifier</key><string>com.example.nested-helper</string>
                <key>CFBundleShortVersionString</key><string>9.8.7</string>
                </dict></plist>"#,
        )
        .expect("write nested Info.plist");

        assert_eq!(
            collect_app_bundle_version(&nested_executable),
            Some(AppBundleVersion {
                bundle_id: "com.example.nested-helper".to_owned(),
                short_version: "9.8.7".to_owned(),
            })
        );
    }

    fn synthetic_headless_shell_macho(cstring_bytes: &[u8]) -> Vec<u8> {
        let cmdsize = 72_u32 + 80_u32;
        let section_offset = 32_u32 + cmdsize;
        let mut bytes = Vec::with_capacity(section_offset as usize + cstring_bytes.len());
        // mach_header_64
        bytes.extend_from_slice(&MH_MAGIC_64.to_le_bytes());
        bytes.extend_from_slice(&CPU_TYPE_ARM64.to_le_bytes());
        bytes.extend_from_slice(&0_u32.to_le_bytes()); // cpusubtype
        bytes.extend_from_slice(&2_u32.to_le_bytes()); // MH_EXECUTE
        bytes.extend_from_slice(&1_u32.to_le_bytes()); // ncmds
        bytes.extend_from_slice(&cmdsize.to_le_bytes()); // sizeofcmds
        bytes.extend_from_slice(&0_u32.to_le_bytes()); // flags
        bytes.extend_from_slice(&0_u32.to_le_bytes()); // reserved
        // segment_command_64 (__TEXT)
        let mut seg = [0_u8; 72];
        seg[0..4].copy_from_slice(&LC_SEGMENT_64.to_le_bytes());
        seg[4..8].copy_from_slice(&cmdsize.to_le_bytes());
        seg[8..14].copy_from_slice(b"__TEXT");
        seg[64..68].copy_from_slice(&1_u32.to_le_bytes()); // nsects
        bytes.extend_from_slice(&seg);
        // section_64 (__cstring in __TEXT)
        let mut sect = [0_u8; 80];
        sect[0..9].copy_from_slice(b"__cstring");
        sect[16..22].copy_from_slice(b"__TEXT");
        sect[40..48].copy_from_slice(&(cstring_bytes.len() as u64).to_le_bytes());
        sect[48..52].copy_from_slice(&section_offset.to_le_bytes());
        bytes.extend_from_slice(&sect);
        bytes.extend_from_slice(cstring_bytes);
        bytes
    }

    fn identity_of(path: &Path) -> ExecutableIdentity {
        let meta = fs::metadata(path).expect("fixture metadata");
        ExecutableIdentity {
            device: Some(meta.dev()),
            inode: Some(meta.ino()),
            size: Some(meta.len()),
            modified_unix_nanos: Some(
                i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec()),
            ),
        }
    }

    #[test]
    fn extracts_and_caches_chrome_headless_shell_version_from_macho_cstring() {
        let bundle = TempBundle::new("headless-shell");
        let shell = bundle.root.join("chrome-headless-shell");
        fs::write(
            &shell,
            synthetic_headless_shell_macho(
                b"prefix\0Google Chrome for Testing\x00153.0.8010.12\0middle\0Chrome/153.0.8010.12\0",
            ),
        )
        .expect("write synthetic headless shell");
        let id = identity_of(&shell);
        let expected = Some(AppBundleVersion {
            bundle_id: "com.google.chrome.for.testing".to_owned(),
            short_version: "153.0.8010.12".to_owned(),
        });
        assert_eq!(collect_browser_version(&shell, &id), expected);
        // Second read hits cache even if the same file identity is queried again.
        assert_eq!(collect_browser_version(&shell, &id), expected);

        // Wrong basename, mismatched inode, and symlink all fail closed.
        let renamed = bundle.root.join("not-headless-shell");
        fs::copy(&shell, &renamed).expect("copy renamed");
        assert_eq!(
            collect_browser_version(&renamed, &identity_of(&renamed)),
            None
        );
        assert_eq!(
            collect_browser_version(
                &shell,
                &ExecutableIdentity {
                    inode: id.inode.map(|v| v + 1),
                    ..id.clone()
                },
            ),
            None
        );
        let alias = bundle.root.join("alias-dir");
        symlink(&bundle.root, &alias).expect("symlink dir");
        assert_eq!(
            collect_browser_version(&alias.join("chrome-headless-shell"), &id),
            None
        );

        // Missing Chrome/<ver> cross-check and duplicate brand markers fail closed.
        for bad_cstring in [
            b"Google Chrome for Testing\x00153.0.8010.12\0".as_slice(),
            b"Google Chrome for Testing\x00153.0.8010.12\0Google Chrome for Testing\x00153.0.8010.12\0Chrome/153.0.8010.12\0".as_slice(),
            b"Google Chrome for Testing\x0099.0.1.0\0Chrome/99.0.1.0\0".as_slice(),
        ] {
            let bad = bundle.root.join("bad-dir/chrome-headless-shell");
            fs::create_dir_all(bad.parent().unwrap()).unwrap();
            fs::write(&bad, synthetic_headless_shell_macho(bad_cstring)).unwrap();
            assert_eq!(collect_browser_version(&bad, &identity_of(&bad)), None);
            fs::remove_file(&bad).unwrap();
            fs::remove_dir(bad.parent().unwrap()).unwrap();
        }
    }
}
