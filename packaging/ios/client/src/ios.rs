//! The bundle supplies the read-only resources and the app container the writable roots; the Go
//! core is linked into this executable and runs in-process.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use launcher::install_layout::{InstallLayout, configure_ios, vanilla_pack_relative};

use crate::assets_import;

/// Names shared with `packaging/ios/build-ipa.sh` and `add-assets.py`.
#[derive(serde::Deserialize)]
struct Runtime {
    /// The bundle directory mirroring `.local/`. iOS reads a top-level `Resources` or
    /// `Contents` directory, in any case, as bundle structure and then rejects the app.
    resource_dir: String,
}

unsafe extern "C" {
    /// Returns once the linked Go runtime has initialized (`core/cmd/bedrock-core/embed_ios.go`).
    fn CinnabarCoreInit();
    /// Runs the resource import screen (`import_ui.m`). UIKit's run loop does not return.
    fn cinnabar_ios_run_import_ui();
}

pub(crate) fn main() {
    let code = match run_client() {
        Ok(()) => 0,
        Err(error) => {
            // The console mirrors into the session's client.log, the one place an iOS user can
            // read why the app closed; the process's own stderr goes nowhere.
            let _ = writeln!(
                diagnostics::console::stderr(),
                "{} failed: {error:#}",
                launcher::PRODUCT_NAME
            );
            diagnostics::console::flush_before_exit();
            1
        }
    };
    // UIKit's run loop never returns once the window opens, so this ends only failed starts.
    std::process::exit(code);
}

fn run_client() -> Result<()> {
    let runtime: Runtime = serde_json::from_str(include_str!("../../runtime.json"))
        .context("parse the tracked iOS runtime manifest")?;
    let executable = std::env::current_exe().context("iOS reported no app executable")?;
    let bundle = executable
        .parent()
        .context("the app executable is outside its bundle")?;
    let container =
        PathBuf::from(std::env::var_os("HOME").context("iOS reported no app container directory")?);
    let resource_root = resource_root(&bundle.join(&runtime.resource_dir), &container);
    let layout = InstallLayout::ios(resource_root, &container, executable.clone());
    // Bridge endpoints whose socket path would not fit sun_path are relative to the working
    // directory, which must be this private runtime root before any core starts. Go's runtime
    // moves the working directory to the bundle while it initializes on a thread of its own, so
    // wait for it first; otherwise the cores race that move and fail to bind in the bundle.
    // SAFETY: the export takes no arguments and only waits for runtime initialization.
    unsafe { CinnabarCoreInit() };
    let runtime_root = layout.transient_runtime_root();
    fs::create_dir_all(runtime_root)
        .with_context(|| format!("create {}", runtime_root.display()))?;
    std::env::set_current_dir(runtime_root)
        .with_context(|| format!("enter {}", runtime_root.display()))?;
    configure_ios(layout)?;
    if cinnabar::lifecycle::before_run(false)? {
        cinnabar::run(cinnabar::args::ClientArgs {
            force_vsync: true,
            ..Default::default()
        })?;
    }
    Ok(())
}

/// The resource root the game reads. A bundle that carries the carriers and vanilla pack, as
/// `add-assets.py` makes it, is used in place. Otherwise the root is the container's imported
/// copy, completed with links to the bundle's shared resources; with nothing imported yet, the
/// import screen takes over the process until the app is opened again.
fn resource_root(bundle: &Path, container: &Path) -> PathBuf {
    let pack_dir = vanilla_pack_relative();
    if assets_import::has_carriers(bundle, &pack_dir) {
        return bundle.to_path_buf();
    }
    let imported = container.join("Library/Application Support/imported-local");
    if assets_import::has_carriers(&imported, &pack_dir) {
        // A failed link only loses the bundled shared resources; the imported assets are still
        // usable, and sending the player back to the import screen would not fix it.
        if let Err(error) = assets_import::link_shared_resources(bundle, &imported, &pack_dir) {
            let _ = writeln!(
                diagnostics::console::stderr(),
                "{} could not link the bundled resources: {error}",
                launcher::PRODUCT_NAME
            );
        }
        return imported;
    }
    let diagnosis = assets_import::describe(bundle, &imported, &pack_dir, "nothing imported yet");
    show_import_screen(imported, pack_dir, diagnosis)
}

/// Opens the resource import screen, which ends the process's use as a game: iOS runs
/// UIApplicationMain once, and the game's event loop is what calls it.
fn show_import_screen(imported: PathBuf, pack_dir: String, diagnosis: String) -> ! {
    let _ = fs::create_dir_all(&imported);
    assets_import::configure(imported, pack_dir, diagnosis);
    // Keep the exported import entry point linked into the executable for `import_ui.m`.
    std::hint::black_box(assets_import::cinnabar_ios_import_zip as *const ());
    std::hint::black_box(assets_import::cinnabar_ios_import_diagnosis as *const ());
    // SAFETY: the export takes no arguments and runs UIKit's main loop on this main thread.
    unsafe { cinnabar_ios_run_import_ui() };
    std::process::exit(0)
}
