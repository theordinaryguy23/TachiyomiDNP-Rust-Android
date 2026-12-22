pub mod app;
pub mod db;
pub mod model;
pub mod sources;
pub mod theme;
pub mod ui_widgets;

use chrono::Local;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn append_log(log_path: &Path, message: &str) {
    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_path) {
        let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(file, "[{ts}] {message}");
    }
}

pub fn run_with_data_dir(data_dir: PathBuf, options: eframe::NativeOptions) -> eframe::Result<()> {
    let db_path = data_dir.join("library.db");
    let log_path = data_dir.join("logs").join("startup.log");

    append_log(
        &log_path,
        &format!(
            "Starting TachiyomiDNP Rust Android v{} (os={}, arch={})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    );
    log::info!(
        "Starting TachiyomiDNP Rust Android v{} (data_dir={})",
        env!("CARGO_PKG_VERSION"),
        data_dir.display()
    );

    let panic_log = log_path.clone();
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        append_log(&panic_log, &format!("PANIC: {info}"));
        log::error!("PANIC: {info}");
        default_hook(info);
    }));

    let db = match db::Database::open(&db_path) {
        Ok(db) => db,
        Err(err) => {
            append_log(&log_path, &format!("FATAL: failed to open DB: {err:#}"));
            let boxed: Box<dyn std::error::Error + Send + Sync> = err.into();
            return Err(eframe::Error::AppCreation(boxed));
        }
    };

    eframe::run_native(
        "TachiyomiDNP Rust",
        options,
        Box::new(move |cc| {
            let app = app::TachiyomiApp::new(cc, db, data_dir, db_path, log_path.clone())
                .map_err(|err| {
                    append_log(&log_path, &format!("FATAL: app init failed: {err:#}"));
                    let boxed: Box<dyn std::error::Error + Send + Sync> = err.into();
                    boxed
                })?;
            append_log(&log_path, "Window initialized successfully");
            Ok(Box::new(app))
        }),
    )
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(android_app: winit::platform::android::activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("TachiyomiDNPRust"),
    );

    let data_dir = android_app
        .internal_data_path()
        .unwrap_or_else(|| PathBuf::from("/data/data/eu.kanade.tachiyomi.dnp.rust/files"));

    let options = eframe::NativeOptions {
        android_app: Some(android_app),
        ..Default::default()
    };

    if let Err(err) = run_with_data_dir(data_dir, options) {
        log::error!("eframe exited with error: {err}");
    }
}
