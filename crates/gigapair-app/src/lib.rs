//! Gigapair desktop app (GPUI). A thin client of the `gigapaird` service:
//! it starts the service if needed, and closing the window never stops a
//! transfer. With a tray icon available, the app keeps running in the tray
//! when the window closes.
//!
//! Options: `--background` starts in the tray without opening the window;
//! `--verbose` also logs to the terminal (always on in debug builds). The
//! log file is `gigapair-app.YYYY-MM-DD.log` in the logs folder.

mod app;
mod backend;
mod icon;
mod qr;
mod shell;
mod single;
mod sounds;
mod strings;
mod style;
mod tray;

use gigapair_core::config::Config;
use gigapair_core::dirs::AppDirs;
use gpui_kit::App;

/// Followed by a version: the installer of that update just ended, and the
/// app says whether it worked.
pub(crate) const UPDATED_TO: &str = "--updated-to";

/// Entry point of the `gigapair-app` executable (a thin wrapper in the
/// `gigapair` package, so every binary ships in one installer).
pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let background = args.iter().any(|a| a == "--background");
    let updated_to = args
        .iter()
        .position(|a| a == UPDATED_TO)
        .and_then(|i| args.get(i + 1).cloned());
    let verbose = cfg!(debug_assertions) || args.iter().any(|a| a == "--verbose");
    let dirs = match AppDirs::from_env() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = dirs.create_all() {
        eprintln!("warning: could not create {}: {e}", dirs.logs.display());
    }
    // Flushes the log file when main returns.
    let _log_guard = gigapair_core::logging::init(&dirs, "gigapair-app", verbose);
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        os = std::env::consts::OS,
        background,
        logs = %dirs.logs.display(),
        "Gigapair app starting"
    );

    // Before the service answers, so that nothing shows in another language
    // first. A file that can't be read is the service's to report.
    let config = Config::load(&dirs.config_file()).unwrap_or_default();
    gigapair_core::lang::set(config.language);

    let primary = match single::claim(&dirs) {
        single::Instance::Primary(p) => p,
        single::Instance::Secondary => {
            tracing::info!("another Gigapair app is running; asked it to show its window");
            return;
        }
    };

    let app = gpui_kit::application().with_assets(style::Assets);
    // macOS: clicking the Dock icon while only the tray is left.
    app.on_reopen(shell::show_window);
    app.run(move |cx: &mut App| {
        gpui_kit::init(cx);
        style::install(cx);
        app::install_copy_shortcut(cx);
        shell::start(dirs, primary, background, cx);
        if let Some(version) = updated_to {
            shell::report_update(&version, cx);
        }
    });
    tracing::info!("Gigapair app closed");
}
