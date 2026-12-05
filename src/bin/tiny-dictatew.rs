#![windows_subsystem = "windows"]

use anyhow::Result;
use clap::Parser;
use std::sync::Arc;
use tiny_dictate::config::AppConfig;
use tiny_dictate::ffi::Models;
use tiny_dictate::ui;

#[derive(Parser)]
struct GuiCli {
    #[arg(short, long, default_value = "models/en-ru-uk.tzf")]
    model: String,
    #[arg(long, default_value = "models/silero_vad.onnx")]
    vad: String,
    #[arg(long, default_value = "models/tinypar.tpar")]
    para: Option<String>,
    #[arg(short, long, default_value = "en,ru")]
    langs: String,
    #[arg(short = 'j', long, default_value_t = 4)]
    threads: usize,
    #[arg(long)]
    always_on: bool,
}

fn main() -> Result<()> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));

    let cfg = AppConfig::load_or_create(&exe_dir);
    let cli = GuiCli::parse();

    let resolve_path = |p: &str| -> String {
        let path = std::path::Path::new(p);
        if path.is_absolute() || path.exists() {
            p.to_string()
        } else {
            exe_dir.join(path).to_string_lossy().into_owned()
        }
    };

    let models = Arc::new(Models::load(
        &resolve_path(&cli.model),
        &resolve_path(&cli.vad),
        cli.para.as_deref().map(resolve_path).as_deref(),
        cli.threads,
    )?);

    ui::run_overlay(models, cli.langs, cli.always_on, cfg)
        .map_err(|e| anyhow::anyhow!("Ошибка GUI: {}", e))
}

#[cfg(all(windows, target_env = "gnu"))]
mod mingw_ssp_stub {
    #[unsafe(no_mangle)]
    pub static __stack_chk_guard: usize = 0x595e9fbd94fda766;

    #[unsafe(no_mangle)]
    pub extern "C" fn __stack_chk_fail() -> ! {
        std::process::abort();
    }
}
