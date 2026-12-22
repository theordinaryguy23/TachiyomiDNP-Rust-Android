#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result<()> {
    let data_dir = if let Some(proj) = directories::ProjectDirs::from("eu", "kanade", "TachiyomiDNP-Rust") {
        proj.data_local_dir().to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| std::path::PathBuf::from("."))
            .join("tachiyomidnp-rust-data")
    };

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("TachiyomiDNP Rust (Phone Preview)")
            .with_inner_size([430.0, 860.0])
            .with_min_inner_size([340.0, 560.0]),
        ..Default::default()
    };

    tachiyomidnp_rust_android::run_with_data_dir(data_dir, options)
}

#[cfg(target_os = "android")]
fn main() {}
