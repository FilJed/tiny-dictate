#![windows_subsystem = "windows"]

mod audio;
mod config;
mod ffi;
mod ui;

use anyhow::Result;
use clap::{Parser, Subcommand};
use config::AppConfig;
use ffi::Models;
use std::sync::Arc;

#[derive(Parser)]
#[command(name = "tiny-dictate", about = "Быстрая офлайн-диктовка и транскрибация на базе tinyasr")]
struct Cli {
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
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    Transcribe {
        file: String,
        #[arg(long)]
        json: bool,
    },
    AlwaysOn,
}

fn attach_parent_console() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

fn main() -> Result<()> {
    if std::env::args().len() > 1 {
        attach_parent_console();
    }

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));

    let cfg = AppConfig::load_or_create(&exe_dir);
    let cli = Cli::parse();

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

    match cli.command {
        Some(Commands::Transcribe { file, json }) => {
            let pcm = audio::load_audio_16k(&file)?;
            let lang_list: Vec<&str> = cli.langs.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
            let words = models.transcribe_pcm(&pcm, &lang_list);
            if json {
                println!("{}", serde_json::to_string_pretty(&words)?);
            } else {
                let full_text: String = words.into_iter().map(|w| w.text).collect();
                println!("{}", full_text.trim());
            }
        }
        Some(Commands::AlwaysOn) => {
            ui::run_overlay(models, cli.langs, true, cfg)
                .map_err(|e| anyhow::anyhow!("Ошибка GUI: {}", e))?;
        }
        None => {
            ui::run_overlay(models, cli.langs, false, cfg)
                .map_err(|e| anyhow::anyhow!("Ошибка GUI: {}", e))?;
        }
    }
    Ok(())
}
