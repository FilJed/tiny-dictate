# tiny-dictate

A lightweight, completely offline voice dictation and audio transcription utility for Windows, powered by [tinyasr](https://github.com/dkaraush/tinyasr) (Zipformer2 + Silero VAD + TinyPar).

Runs 100% locally on your CPU with zero cloud dependencies, zero GPU requirements, and **0% CPU/GPU usage while idle**.

## Features

- **Global Live Dictation Overlay:**
    - Summon from any application (Obsidian, browsers, Telegram, IDEs) using a global hotkey (default: `Ctrl + Shift + Space`).
    - Floating, transparent, auto-shrinking overlay displaying real-time speech streaming, second-pass context refinements, and final punctuated text.
    - Automatically injects finalized sentences into the active text field and hides after a configurable silence timeout.
    - **Zero Idle Footprint:** Uses native Win32 `ShowWindow(SW_HIDE)` and message-loop hotkeys—consuming 0% CPU and 0% GPU when hidden.
- **Smart Punctuation & Paragraphing:**
    - Automatic punctuation and capitalization out of the box.
    - Inserts paragraph breaks (`\n\n`) automatically during live dictation when pausing between thoughts, and uses the neural `tinypar` model for batch file transcription.
- **Script-Friendly CLI:**
    - Supports `mp3`, `wav`, `flac`, `m4a`, and `ogg` (including Telegram voice messages encoded in **Opus** via built-in `libopus`).
    - Export transcripts as plain text, readable `[MM:SS - MM:SS]` timestamps, `.srt` subtitles, or structured JSON (`paragraphs -> sentences -> words`).

---

## Architecture & Binaries

The project compiles into two specialized native Windows executables from a shared core:

1. **`tiny-dictatew.exe`** — Silent background GUI daemon (no console window). Ideal for everyday dictation, shortcuts, and Windows Startup.
2. **`tiny-dictate.exe`** — Native console utility for terminals and automation pipelines (`stdout` redirection, `-o` file output, and live `stderr` progress bar).

### Directory Structure

```ASCII
tiny-dictate/
├── models/
│   ├── en-ru-uk.tzf        # Quantized int4 ASR model
│   ├── silero_vad.onnx     # Voice Activity Detection model
│   └── tinypar.tpar        # Neural paragraph formatting model
├── config.toml             # User configuration (auto-generated on first run)
├── tiny-dictate.exe        # CLI executable
└── tiny-dictatew.exe       # Background GUI overlay executable
```


---

## Quick Start

1. Live Dictation (GUI)

Double-click `tiny-dictatew.exe` (or run `tiny-dictate.exe` with no arguments):

1. Focus any text input field (e.g., an Obsidian note, browser input, or chat).
2. Press **`Ctrl + Shift + Space`**.
3. Start speaking. Finalized phrases are automatically pasted into your active window.
4. Stop speaking for 5 seconds (or press the hotkey again) to stop recording and hide the overlay.

To keep the overlay permanently active without auto-hiding:

```powershell
.\tiny-dictatew.exe --always-on
```

2. File Transcription (CLI)

```powershell
# Basic transcription to stdout
.\tiny-dictate.exe transcribe meeting.mp3

# Transcribe a Telegram voice message (.ogg Opus) with timestamps
.\tiny-dictate.exe transcribe "audio_13@28-08-2025.ogg" --format timestamps

# Save output directly to a UTF-8 file
.\tiny-dictate.exe transcribe interview.wav -o transcript.txt

# Generate SubRip (.srt) subtitles
.\tiny-dictate.exe transcribe lecture.mp3 --format srt -o subtitles.srt

# Export structured JSON (paragraphs -> sentences) with word-level timestamps
.\tiny-dictate.exe transcribe podcast.mp3 --format json --words -o data.json

# View all available CLI options
.\tiny-dictate.exe transcribe --help
```


## CLI Options

- `-l, --langs <CODES>` — Comma-separated language codes (e.g., `ru`, `en`, `en,ru`). Specifying a single language roughly doubles batch transcription speed.
- `-j, --threads <N>` — Number of CPU threads to use (default: `4`).
- `--model <PATH>`, `--vad <PATH>`, `--para <PATH>` — Custom paths to model files.

---

## Configuration (`config.toml`)

On first launch, `config.toml` is automatically generated next to the executables. Restart `tiny-dictatew.exe` after editing:

```toml
# Global hotkey to toggle dictation
# Examples: "Ctrl+Shift+Space", "Alt+Z", "Ctrl+Alt+D", "F9", "Insert"
hotkey = "Ctrl+Shift+Space"

# Seconds of silence before automatically stopping and hiding the overlay (0 = disabled)
silence_timeout_sec = 5.0

# Silence gap (in seconds) between phrases to trigger a new paragraph (\n\n) during live dictation
paragraph_pause_sec = 2.5

# Overlay screen anchor:
# "bottom-center", "top-center", "bottom-right", "top-right", "bottom-left", "top-left", "center"
position = "bottom-center"

# Overlay dimensions and screen edge margins (in pixels)
width = 660.0
max_height = 320.0
margin_x = 32.0
margin_y = 60.0
```

---

## Building from Source

### Native Windows (MSVC)

Ensure you have Rust and Visual Studio Build Tools (C++ workload) installed:

```powershell
$env:RUSTFLAGS="-C target-cpu=x86-64-v3"
cargo build --release
```

### Cross-Compilation from WSL2 (Ubuntu/Debian)

1. Install the MinGW cross-compiler and CMake:
    
    ```bash
    sudo apt update && sudo apt install -y gcc-mingw-w64-x86-64 cmake pkg-config
    rustup target add x86_64-pc-windows-gnu
    ```
    
2. Build release binaries:
    
    ```bash
    cargo build --release --target x86_64-pc-windows-gnu
    ```
    
3. Artifacts will be located in `target/x86_64-pc-windows-gnu/release/tiny-dictate.exe` and `tiny-dictatew.exe`.

---

# License

This project is licensed under the **GPL-3.0-or-later** license, in compliance with the underlying [`tinyasr`](https://github.com/dkaraush/tinyasr) engine.

Would you like me to translate the **`PRD.md`** into English as well, or update the **`Cargo.toml`** so that both Windows MSVC (for GitHub Actions) and WSL MinGW builds work seamlessly?