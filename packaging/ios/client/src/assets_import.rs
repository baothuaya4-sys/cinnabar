//! Imports the player's own compiled carriers and vanilla resource pack from a zip they pick in
//! the Files app, for IPAs built without them.
//!
//! The zip mirrors the `.local/` paths `packaging/ios/add-assets.py` injects, which
//! `packaging/ios/pack-assets.py` writes: `assets/compiled/**` and the pinned vanilla resource
//! pack. An import fills a writable resource root in the app container; the bundle's shared
//! resources (fonts, licenses, the physics registry) are linked into it on every launch.

use std::{
    ffi::{CStr, c_char, c_void},
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use anyhow::{Context, Result, bail};

/// The compiled carriers below a resource root, where `InstallLayout::ios` reads them.
const COMPILED_DIR: &str = "assets/compiled";
/// Progress reports are at least this many bytes apart, so a large pack stays cheap to follow.
const REPORT_INTERVAL: u64 = 4 << 20;
const COPY_BUFFER: usize = 256 << 10;

/// Where an import writes, fixed once by [`configure`] before the import screen opens.
struct Target {
    root: PathBuf,
    pack_dir: String,
}

static TARGET: OnceLock<Target> = OnceLock::new();
static DIAGNOSIS: OnceLock<std::ffi::CString> = OnceLock::new();

/// Records the writable resource root and the vanilla pack path below it for the import screen,
/// with the account of why the import screen opened.
pub(crate) fn configure(root: PathBuf, pack_dir: String, diagnosis: String) {
    let _ = TARGET.set(Target { root, pack_dir });
    let text = std::ffi::CString::new(diagnosis.replace('\0', " ")).unwrap_or_default();
    let _ = DIAGNOSIS.set(text);
}

/// The NUL-terminated account of why the import screen opened, valid for the process's life.
#[unsafe(no_mangle)]
pub extern "C" fn cinnabar_ios_import_diagnosis() -> *const c_char {
    DIAGNOSIS.get().map_or(c"".as_ptr(), |text| text.as_ptr())
}

/// A one-line account of what the bundle and the imported root hold, shown on the import screen
/// so a screenshot says why the game did not start.
pub(crate) fn describe(bundle: &Path, imported: &Path, pack_dir: &str, link: &str) -> String {
    let count = |root: &Path, relative: &str| count_files(&root.join(relative));
    format!(
        "bundle {}: carriers {}, pack {}\nimported: carriers {}, pack {}\nlink: {link}",
        bundle.display(),
        count(bundle, COMPILED_DIR),
        count(bundle, pack_dir),
        count(imported, COMPILED_DIR),
        count(imported, pack_dir),
    )
}

/// The number of regular files below `directory`, following symlinks.
fn count_files(directory: &Path) -> usize {
    let Ok(entries) = fs::read_dir(directory) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            match fs::metadata(&path) {
                Ok(meta) if meta.is_file() => 1,
                Ok(meta) if meta.is_dir() => count_files(&path),
                _ => 0,
            }
        })
        .sum()
}

/// Whether `root` holds the carriers and the vanilla pack the client requires at startup.
pub(crate) fn has_carriers(root: &Path, pack_dir: &str) -> bool {
    contains_file(&root.join(COMPILED_DIR)) && contains_file(&root.join(pack_dir))
}

/// Whether any regular file, following symlinks, lies below `directory`.
fn contains_file(directory: &Path) -> bool {
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        match fs::metadata(&path) {
            Ok(meta) if meta.is_file() => true,
            Ok(meta) if meta.is_dir() => contains_file(&path),
            _ => false,
        }
    })
}

/// Links each file of the app bundle's resources into `root`, unless `root` already holds a real
/// file there. Links are rebuilt on every launch because a reinstall moves the bundle.
pub(crate) fn link_shared_resources(bundle: &Path, root: &Path, pack_dir: &str) -> io::Result<()> {
    let skipped = [COMPILED_DIR, pack_dir];
    link_directory(bundle, bundle, root, &skipped)
}

fn link_directory(base: &Path, directory: &Path, root: &Path, skipped: &[&str]) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let source = entry?.path();
        let Ok(relative) = source.strip_prefix(base) else {
            continue;
        };
        if skipped.iter().any(|dir| relative.starts_with(dir)) {
            continue;
        }
        let target = root.join(relative);
        if source.is_dir() {
            link_directory(base, &source, root, skipped)?;
            continue;
        }
        if fs::symlink_metadata(&target).is_ok_and(|meta| meta.file_type().is_symlink()) {
            fs::remove_file(&target)?;
        }
        if target.exists() {
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        std::os::unix::fs::symlink(&source, &target)?;
    }
    Ok(())
}

/// The path of an archive entry below the resource root, tolerating up to four wrapper
/// directories such as `.local/`, the zipped folder's own name or an IPA's `Payload/App.app/local/`.
fn relative_to_root(name: &Path, wanted: &[&str]) -> Option<PathBuf> {
    (0..=4).find_map(|skip| {
        let rest: PathBuf = name.components().skip(skip).collect();
        wanted
            .iter()
            .any(|dir| rest.starts_with(dir))
            .then_some(rest)
    })
}

/// Extracts the carriers and pack from `zip_path` into `root`, replacing what an earlier import
/// left there only after the whole archive has been written. `progress` receives the bytes
/// written so far and the total. Returns the number of files imported. A zip that holds nothing
/// but another zip or IPA, as a downloaded CI artifact does, is unwrapped once.
pub(crate) fn import_zip(
    zip_path: &Path,
    root: &Path,
    pack_dir: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<usize> {
    import_archive(zip_path, root, pack_dir, progress, true)
}

fn import_archive(
    zip_path: &Path,
    root: &Path,
    pack_dir: &str,
    progress: &mut dyn FnMut(u64, u64),
    allow_nested: bool,
) -> Result<usize> {
    let wanted = [COMPILED_DIR, pack_dir];
    let file = File::open(zip_path).with_context(|| format!("open {}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(BufReader::new(file))
        .context("the chosen file is not a readable zip archive")?;

    let mut entries = Vec::new();
    let mut nested = Vec::new();
    let mut seen = Vec::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .with_context(|| format!("read zip entry {index}"))?;
        if entry.is_dir() {
            continue;
        }
        let Some(name) = entry.enclosed_name() else {
            bail!("the zip holds an unsafe path: {}", entry.name());
        };
        if seen.len() < 3 {
            seen.push(entry.name().to_owned());
        }
        if let Some(relative) = relative_to_root(&name, &wanted) {
            total += entry.size();
            entries.push((index, relative));
        } else if is_archive_name(&name) {
            nested.push(index);
        }
    }
    if entries.is_empty() && allow_nested && nested.len() == 1 {
        let unwrapping = scratch_dir(root, "unwrapping");
        let _ = fs::remove_dir_all(&unwrapping);
        fs::create_dir_all(&unwrapping)
            .with_context(|| format!("create {}", unwrapping.display()))?;
        let inner = unwrapping.join("inner-archive");
        let outcome = (|| -> Result<usize> {
            let mut entry = archive
                .by_index(nested[0])
                .context("read the zip inside the zip")?;
            let mut out =
                File::create(&inner).with_context(|| format!("create {}", inner.display()))?;
            io::copy(&mut entry, &mut out)
                .context("unpack the zip inside the zip; is the device storage full?")?;
            drop(out);
            import_archive(&inner, root, pack_dir, progress, false)
        })();
        let _ = fs::remove_dir_all(&unwrapping);
        return outcome;
    }
    for dir in wanted {
        if !entries.iter().any(|(_, path)| path.starts_with(dir)) {
            bail!(
                "the zip has no files under {dir} (it starts with: {}); create it with \
                 packaging/ios/pack-assets.py after running `make assets`",
                seen.join(", ")
            );
        }
    }

    let staging = staging_dir(root);
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).with_context(|| format!("create {}", staging.display()))?;
    let written = extract(&mut archive, &entries, &staging, total, progress);
    let outcome = written.and_then(|()| install(&staging, root, &wanted));
    let _ = fs::remove_dir_all(&staging);
    outcome?;
    progress(total, total);
    Ok(entries.len())
}

fn is_archive_name(name: &Path) -> bool {
    name.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("zip") || extension.eq_ignore_ascii_case("ipa")
        })
}

fn staging_dir(root: &Path) -> PathBuf {
    scratch_dir(root, "importing")
}

/// A sibling of `root` for temporary files, so they share its volume and a rename stays atomic.
fn scratch_dir(root: &Path, suffix: &str) -> PathBuf {
    let mut name = root.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(suffix);
    root.with_file_name(name)
}

fn extract(
    archive: &mut zip::ZipArchive<BufReader<File>>,
    entries: &[(usize, PathBuf)],
    staging: &Path,
    total: u64,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<()> {
    let mut buffer = vec![0u8; COPY_BUFFER];
    let mut done = 0u64;
    let mut reported = 0u64;
    for (index, relative) in entries {
        let mut entry = archive
            .by_index(*index)
            .with_context(|| format!("read {}", relative.display()))?;
        let path = staging.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
        }
        let mut out = File::create(&path).with_context(|| format!("create {}", path.display()))?;
        loop {
            let read = entry
                .read(&mut buffer)
                .with_context(|| format!("unpack {}", relative.display()))?;
            if read == 0 {
                break;
            }
            out.write_all(&buffer[..read]).with_context(|| {
                format!("write {}; is the device storage full?", path.display())
            })?;
            done += read as u64;
            if done - reported >= REPORT_INTERVAL {
                reported = done;
                progress(done, total);
            }
        }
    }
    Ok(())
}

/// Moves each staged directory over the root's, after removing the old one.
fn install(staging: &Path, root: &Path, wanted: &[&str]) -> Result<()> {
    for dir in wanted {
        let target = root.join(dir);
        match fs::remove_dir_all(&target) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("replace {}", target.display()));
            }
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(staging.join(dir), &target)
            .with_context(|| format!("install {}", target.display()))?;
    }
    Ok(())
}

/// Called with the bytes written so far and the total, on the importing thread.
type ProgressCallback = extern "C" fn(context: *mut c_void, done: u64, total: u64);

/// Imports `zip_path` into the configured root for the Objective-C import screen. Returns 0 on
/// success; otherwise returns 1 after writing a NUL-terminated message into `error`.
///
/// # Safety
/// `zip_path` is a NUL-terminated string and `error` points to `error_len` writable bytes, or
/// is null. `progress` may be null; when set it is called with `context`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cinnabar_ios_import_zip(
    zip_path: *const c_char,
    progress: Option<ProgressCallback>,
    context: *mut c_void,
    error: *mut c_char,
    error_len: usize,
) -> i32 {
    let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<usize> {
        let Some(target) = TARGET.get() else {
            bail!("the import destination was not configured");
        };
        if zip_path.is_null() {
            bail!("no file was chosen");
        }
        // SAFETY: the caller passes a NUL-terminated path.
        let path = unsafe { CStr::from_ptr(zip_path) }
            .to_string_lossy()
            .into_owned();
        import_zip(
            Path::new(&path),
            &target.root,
            &target.pack_dir,
            &mut |done, total| {
                if let Some(report) = progress {
                    report(context, done, total);
                }
            },
        )
    }));
    let message = match outcome {
        Ok(Ok(_)) => return 0,
        Ok(Err(failure)) => format!("{failure:#}"),
        Err(_) => "the import stopped unexpectedly".to_owned(),
    };
    if !error.is_null() && error_len > 0 {
        let bytes = message.as_bytes();
        let mut length = bytes.len().min(error_len - 1);
        while !message.is_char_boundary(length) {
            length -= 1;
        }
        // SAFETY: `error` has `error_len` writable bytes and `length < error_len`.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr().cast::<c_char>(), error, length);
            *error.add(length) = 0;
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    const PACK: &str = "assets/bedrock-samples/test/full/resource_pack";

    fn scratch() -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "cinnabar-ios-import-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("create scratch directory");
        dir
    }

    fn write_zip(path: &Path, names: &[&str]) {
        let mut writer = zip::ZipWriter::new(File::create(path).expect("create zip"));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for name in names {
            writer.start_file(*name, options).expect("start entry");
            writer.write_all(name.as_bytes()).expect("write entry");
        }
        writer.finish().expect("finish zip");
    }

    fn write_zip_bytes(path: &Path, entries: &[(&str, Vec<u8>)]) {
        let mut writer = zip::ZipWriter::new(File::create(path).expect("create zip"));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in entries {
            writer.start_file(*name, options).expect("start entry");
            writer.write_all(bytes).expect("write entry");
        }
        writer.finish().expect("finish zip");
    }

    #[test]
    fn imports_from_an_assets_ipa_and_from_a_zip_inside_a_zip() {
        let dir = scratch();
        let inner = dir.join("inner.zip");
        write_zip(
            &inner,
            &[
                "Payload/Cinnabar.app/local/assets/compiled/world.bin",
                &format!("Payload/Cinnabar.app/local/{PACK}/pack_icon.png"),
            ],
        );
        let outer = dir.join("artifact.zip");
        write_zip_bytes(
            &outer,
            &[("Cinnabar-assets.ipa", fs::read(&inner).expect("read inner"))],
        );
        let root = dir.join("local");
        import_zip(&outer, &root, PACK, &mut |_, _| {}).expect("import");
        assert!(has_carriers(&root, PACK));
    }

    #[test]
    fn imports_carriers_and_pack_from_a_local_prefixed_zip() {
        let dir = scratch();
        let zip = dir.join("assets.zip");
        write_zip(
            &zip,
            &[
                ".local/assets/compiled/world.bin",
                &format!(".local/{PACK}/ui/a.json"),
                ".local/assets/unrelated.txt",
            ],
        );
        let root = dir.join("local");
        let mut last = (0, 0);
        let count =
            import_zip(&zip, &root, PACK, &mut |done, total| last = (done, total)).expect("import");
        assert_eq!(count, 2);
        assert!(root.join("assets/compiled/world.bin").is_file());
        assert!(root.join(PACK).join("ui/a.json").is_file());
        assert!(!root.join("assets/unrelated.txt").exists());
        assert_eq!(last.0, last.1);
        assert!(has_carriers(&root, PACK));
        assert!(!staging_dir(&root).exists());
    }

    #[test]
    fn accepts_a_zip_without_wrapper_and_replaces_an_earlier_import() {
        let dir = scratch();
        let root = dir.join("local");
        fs::create_dir_all(root.join("assets/compiled")).expect("old carriers");
        fs::write(root.join("assets/compiled/stale.bin"), b"old").expect("stale file");
        let zip = dir.join("assets.zip");
        write_zip(
            &zip,
            &["assets/compiled/new.bin", &format!("{PACK}/pack_icon.png")],
        );
        import_zip(&zip, &root, PACK, &mut |_, _| {}).expect("import");
        assert!(root.join("assets/compiled/new.bin").is_file());
        assert!(!root.join("assets/compiled/stale.bin").exists());
    }

    #[test]
    fn a_zip_missing_the_pack_changes_nothing() {
        let dir = scratch();
        let root = dir.join("local");
        fs::create_dir_all(root.join("assets/compiled")).expect("old carriers");
        fs::write(root.join("assets/compiled/keep.bin"), b"keep").expect("kept file");
        let zip = dir.join("assets.zip");
        write_zip(&zip, &["assets/compiled/new.bin"]);
        let error = import_zip(&zip, &root, PACK, &mut |_, _| {}).expect_err("no pack");
        assert!(error.to_string().contains(PACK), "{error}");
        assert!(root.join("assets/compiled/keep.bin").is_file());
        assert!(!root.join("assets/compiled/new.bin").exists());
    }

    #[test]
    fn rejects_entries_that_escape_the_root() {
        let dir = scratch();
        let zip = dir.join("assets.zip");
        write_zip(&zip, &["assets/compiled/../../escape.bin"]);
        let root = dir.join("local");
        assert!(import_zip(&zip, &root, PACK, &mut |_, _| {}).is_err());
        assert!(!dir.join("escape.bin").exists());
    }

    #[test]
    fn links_bundle_resources_without_replacing_imported_files() {
        let dir = scratch();
        let bundle = dir.join("bundle");
        let root = dir.join("root");
        fs::create_dir_all(bundle.join("assets")).expect("bundle assets");
        fs::create_dir_all(bundle.join("fonts")).expect("bundle fonts");
        fs::write(bundle.join("assets/physics.bin"), b"physics").expect("physics");
        fs::write(bundle.join("fonts/ui.ttf"), b"font").expect("font");
        fs::create_dir_all(root.join("assets")).expect("root assets");
        fs::write(root.join("assets/physics.bin"), b"imported").expect("imported file");
        link_shared_resources(&bundle, &root, PACK).expect("link");
        link_shared_resources(&bundle, &root, PACK).expect("relink");
        assert_eq!(
            fs::read(root.join("assets/physics.bin")).expect("read"),
            b"imported"
        );
        assert_eq!(fs::read(root.join("fonts/ui.ttf")).expect("read"), b"font");
    }
}
