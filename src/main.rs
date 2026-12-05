use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use std::fs;
use std::process::Command;
use std::sync::Arc;
use tiny_dictate::config::AppConfig;
use tiny_dictate::ffi::Models;
use tiny_dictate::format::{build_document, render_srt, render_timestamps};
use tiny_dictate::{audio, ui};

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    /// Чистый текст с абзацами
    Text,
    /// Читаемый текст с таймкодами [MM:SS - MM:SS]
    Timestamps,
    /// Субтитры SubRip (.srt)
    Srt,
    /// Структурированный JSON (paragraphs -> sentences)
    Json,
}

#[derive(Parser)]
#[command(
    name = "tiny-dictate",
    about = "Офлайн-диктовка и транскрибация (для флагов транскрибации см. tiny-dictate transcribe --help)"
)]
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
    /// Транскрибировать аудиофайл (mp3, wav, ogg/opus, flac, m4a)
    Transcribe {
        /// Путь к аудиофайлу
        file: String,

        /// Формат вывода: text, timestamps, srt, json
        #[arg(short, long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,

        /// Включить массив отдельных слов с таймстемпами внутрь JSON-предложений
        #[arg(long)]
        words: bool,

        /// Сохранить результат в файл (UTF-8) вместо stdout
        #[arg(short, long)]
        output: Option<String>,
    },
    /// Запустить оверлей в режиме постоянного прослушивания (в текущем процессе)
    AlwaysOn,
    /// Запустить фоновый GUI-оверлей по хоткею (в текущем процессе)
    Daemon,
}

fn main() -> Result<()> {
    let exe_path = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("tiny-dictate.exe"));
    let exe_dir = exe_path
        .parent()
        .map(|d| d.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."));

    let cfg = AppConfig::load_or_create(&exe_dir);
    let cli = Cli::parse();

    // Если запущено без аргументов — запускаем тихий GUI-процесс tiny-dictatew.exe и сразу освобождаем терминал
    if cli.command.is_none() {
        let gui_exe = exe_dir.join("tiny-dictatew.exe");
        if gui_exe.exists() {
            Command::new(&gui_exe)
                .args([
                    "--model", &cli.model,
                    "--vad", &cli.vad,
                    "--langs", &cli.langs,
                    "-j", &cli.threads.to_string(),
                ])
                .spawn()
                .with_context(|| format!("Не удалось запустить {:?}", gui_exe))?;
            println!("Фоновый сервис диктовки запущен ({}). Хоткей: {}", gui_exe.display(), cfg.hotkey);
            return Ok(());
        }
    }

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
        Some(Commands::Transcribe {
            file,
            format,
            words,
            output,
        }) => {
            let pcm = audio::load_audio_16k(&file)?;
            let duration_sec = pcm.len() as f32 / 16000.0;
            let lang_list: Vec<&str> = cli
                .langs
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();
            let raw_words = models.transcribe_pcm(&pcm, &lang_list);
            let doc = build_document(&raw_words, duration_sec, words);

            let rendered = match format {
                OutputFormat::Text => doc.text,
                OutputFormat::Timestamps => render_timestamps(&doc),
                OutputFormat::Srt => render_srt(&doc),
                OutputFormat::Json => serde_json::to_string_pretty(&doc)?,
            };

            if let Some(out_path) = output {
                fs::write(&out_path, &rendered)?;
                eprintln!("Сохранено в {}", out_path);
            } else {
                println!("{}", rendered);
            }
        }
        Some(Commands::AlwaysOn) => {
            ui::run_overlay(models, cli.langs, true, cfg)
                .map_err(|e| anyhow::anyhow!("Ошибка GUI: {}", e))?;
        }
        Some(Commands::Daemon) | None => {
            ui::run_overlay(models, cli.langs, false, cfg)
                .map_err(|e| anyhow::anyhow!("Ошибка GUI: {}", e))?;
        }
    }
    Ok(())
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
