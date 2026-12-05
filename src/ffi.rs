use serde::Serialize;
use std::fs;
use std::io::Write;
use std::time::Instant;
use tinyasr::{Event, Files, Models as RawModels, Options, Session as RawSession, Transcription, Word, DEFAULT_BEAM};

#[derive(Debug, Serialize, Clone)]
pub struct WordToken {
    pub text: String,
    pub start: f32,
    pub end: f32,
}

pub enum StreamEvent {
    Commit(String),
    Replace(String),
    Partial { open: String, tail: String },
}

pub fn format_words(words: &[Word], need_leading_space: bool) -> String {
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        if w.text == "\n" || w.text == "\n\n" {
            if !out.ends_with("\n\n") {
                if out.ends_with('\n') {
                    out.push('\n');
                } else {
                    out.push_str("\n\n");
                }
            }
            continue;
        }

        let add_space = if i == 0 {
            need_leading_space && !w.join
        } else {
            !w.join
        };
        if add_space && !out.ends_with('\n') && !out.ends_with(' ') && !w.text.starts_with('\n') {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out
}

pub struct Models {
    inner: RawModels,
}

impl Models {
    pub fn load(
        asr_path: &str,
        vad_path: &str,
        para_path: Option<&str>,
        threads: usize,
    ) -> anyhow::Result<Self> {
        let asr_bytes = fs::read(asr_path)
            .map_err(|e| anyhow::anyhow!("Не удалось прочитать модель {}: {}", asr_path, e))?;
        let vad_bytes = fs::read(vad_path)
            .map_err(|e| anyhow::anyhow!("Не удалось прочитать VAD {}: {}", vad_path, e))?;

        let mut inner = RawModels::load(Files {
            asr: &asr_bytes,
            vad: &vad_bytes,
        })
        .map_err(|e| anyhow::anyhow!("Ошибка загрузки tinyasr: {}", e))?;

        if let Some(p_path) = para_path {
            let para_bytes = fs::read(p_path)
                .map_err(|e| anyhow::anyhow!("Не удалось прочитать tinypar {}: {}", p_path, e))?;
            inner
                .set_para(Some(&para_bytes))
                .map_err(|e| anyhow::anyhow!("Ошибка инициализации tinypar: {}", e))?;
        }

        inner.set_threads(threads);
        Ok(Self { inner })
    }

    pub fn new_session<'a>(&'a self, langs: &[&str]) -> Session<'a> {
        let inner = RawSession::new(&self.inner, langs, Options::default());
        Session {
            inner,
            has_committed: false,
        }
    }

    pub fn transcribe_pcm(&self, pcm: &[f32], langs: &[&str]) -> Vec<WordToken> {
        let mut iter = Transcription::new(&self.inner, pcm, langs, DEFAULT_BEAM);
        let total_dur = iter.duration().max(0.01);
        let started = Instant::now();
        let mut tokens = Vec::new();

        while let Some(chunk) = iter.next() {
            let pos = iter.position();
            let pct = ((pos / total_dur) * 100.0).clamp(0.0, 100.0);
            let elapsed = started.elapsed().as_secs_f32().max(0.01);
            let speed = pos / elapsed;
            eprint!("\rТранскрибация: {:5.1}% ({:.0}/{:.0} с | {:.1}x realtime)", pct, pos, total_dur, speed);
            let _ = std::io::stderr().flush();

            for (i, w) in chunk.iter().enumerate() {
                if w.text == "\n" || w.text == "\n\n" {
                    tokens.push(WordToken {
                        text: "\n\n".to_string(),
                        start: w.start,
                        end: w.end,
                    });
                    continue;
                }
                let prev_ends_nl = tokens.last().map_or(false, |t: &WordToken| t.text.ends_with('\n'));
                let prefix = if (!tokens.is_empty() || i > 0) && !w.join && !prev_ends_nl {
                    " "
                } else {
                    ""
                };
                tokens.push(WordToken {
                    text: format!("{}{}", prefix, w.text),
                    start: w.start,
                    end: w.end,
                });
            }
        }
        eprintln!("\rТранскрибация: 100.0% (готово за {:.1} с)                    ", started.elapsed().as_secs_f32());
        tokens
    }
}

pub struct Session<'a> {
    inner: RawSession<'a>,
    has_committed: bool,
}

impl<'a> Session<'a> {
    pub fn push(&mut self, pcm: &[f32]) -> Vec<StreamEvent> {
        let events = self.inner.push(pcm);
        self.map_events(events)
    }

    pub fn finish(&mut self) -> Vec<StreamEvent> {
        let events = self.inner.finish();
        self.map_events(events)
    }

    fn map_events(&mut self, events: Vec<Event>) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        for ev in events {
            match ev {
                Event::Commit(words) => {
                    let text = format_words(&words, self.has_committed);
                    if !text.is_empty() {
                        self.has_committed = true;
                        out.push(StreamEvent::Commit(text));
                    }
                }
                Event::Replace(words) => {
                    let text = format_words(&words, false);
                    self.has_committed = !text.is_empty();
                    out.push(StreamEvent::Replace(text));
                }
                Event::Partial { open, tail } => {
                    let open_str = format_words(&open, self.has_committed);
                    let tail_str = format_words(&tail, self.has_committed || !open_str.is_empty());
                    out.push(StreamEvent::Partial {
                        open: open_str,
                        tail: tail_str,
                    });
                }
                Event::Language(_) | Event::Eou { .. } => {}
            }
        }
        out
    }
}
