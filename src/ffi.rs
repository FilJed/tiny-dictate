use serde::Serialize;
use std::fs;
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

/// Склеивает слова с учетом флага `join` (пробелы между словами, слитно для пунктуации и \n)
pub fn format_words(words: &[Word], need_leading_space: bool) -> String {
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        let add_space = if i == 0 {
            need_leading_space && !w.join
        } else {
            !w.join
        };
        if add_space && !out.ends_with('\n') && !w.text.starts_with('\n') {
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
            if let Ok(para_bytes) = fs::read(p_path) {
                if let Err(e) = inner.set_para(Some(&para_bytes)) {
                    eprintln!("Предупреждение (tinypar не загружен): {}", e);
                }
            }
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
        let iter = Transcription::new(&self.inner, pcm, langs, DEFAULT_BEAM);
        let mut tokens = Vec::new();
        for chunk in iter {
            for (i, w) in chunk.iter().enumerate() {
                let prefix = if (!tokens.is_empty() || i > 0) && !w.join && !w.text.starts_with('\n') {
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
