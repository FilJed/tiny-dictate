use crate::ffi::WordToken;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct TranscriptDocument {
    pub duration_sec: f32,
    pub text: String,
    pub paragraphs: Vec<ParagraphSegment>,
}

#[derive(Debug, Serialize)]
pub struct ParagraphSegment {
    pub start: f32,
    pub end: f32,
    pub text: String,
    pub sentences: Vec<SentenceSegment>,
}

#[derive(Debug, Serialize)]
pub struct SentenceSegment {
    pub start: f32,
    pub end: f32,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<WordToken>>,
}

pub fn build_document(words: &[WordToken], duration_sec: f32, include_words: bool) -> TranscriptDocument {
    let mut paragraphs = Vec::new();
    let mut cur_sentences = Vec::new();
    let mut cur_words: Vec<WordToken> = Vec::new();
    let mut cur_text = String::new();

    let flush_sentence = |cur_words: &mut Vec<WordToken>,
                          cur_text: &mut String,
                          cur_sentences: &mut Vec<SentenceSegment>| {
        let trimmed = cur_text.trim();
        if !trimmed.is_empty() {
            let start = cur_words.first().map(|w| w.start).unwrap_or(0.0);
            let end = cur_words.last().map(|w| w.end).unwrap_or(start);
            let clean_words = if include_words {
                Some(
                    cur_words
                        .iter()
                        .map(|w| WordToken {
                            text: w.text.trim().to_string(),
                            start: w.start,
                            end: w.end,
                        })
                        .collect(),
                )
            } else {
                None
            };
            cur_sentences.push(SentenceSegment {
                start,
                end,
                text: trimmed.to_string(),
                words: clean_words,
            });
        }
        cur_words.clear();
        cur_text.clear();
    };

    let flush_paragraph =

        |cur_sentences: &mut Vec<SentenceSegment>, paragraphs: &mut Vec<ParagraphSegment>| {
            if !cur_sentences.is_empty() {
                let start = cur_sentences.first().map(|s| s.start).unwrap_or(0.0);
                let end = cur_sentences.last().map(|s| s.end).unwrap_or(start);
                let text = cur_sentences
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                paragraphs.push(ParagraphSegment {
                    start,
                    end,
                    text,
                    sentences: std::mem::take(cur_sentences),
                });
            }
        };

    for w in words {
        if w.text.contains('\n') {
            flush_sentence(&mut cur_words, &mut cur_text, &mut cur_sentences);
            if w.text.contains("\n\n") {
                flush_paragraph(&mut cur_sentences, &mut paragraphs);
            }
            continue;
        }

        cur_text.push_str(&w.text);
        cur_words.push(w.clone());

        let trimmed = cur_text.trim_end();
        if trimmed.ends_with('.') || trimmed.ends_with('!') || trimmed.ends_with('?') {
            flush_sentence(&mut cur_words, &mut cur_text, &mut cur_sentences);
        }
    }

    flush_sentence(&mut cur_words, &mut cur_text, &mut cur_sentences);
    flush_paragraph(&mut cur_sentences, &mut paragraphs);

    let full_text = paragraphs
        .iter()
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    TranscriptDocument {
        duration_sec,
        text: full_text,
        paragraphs,
    }
}

fn fmt_mmss(sec: f32) -> String {
    let total = sec.max(0.0) as u32;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{:02}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

fn fmt_srt_time(sec: f32) -> String {
    let ms_total = (sec.max(0.0) * 1000.0).round() as u64;
    let h = ms_total / 3_600_000;
    let m = (ms_total % 3_600_000) / 60_000;
    let s = (ms_total % 60_000) / 1000;
    let ms = ms_total % 1000;
    format!("{:02}:{:02}:{:02},{:03}", h, m, s, ms)
}

pub fn render_timestamps(doc: &TranscriptDocument) -> String {
    let mut blocks = Vec::new();
    for p in &doc.paragraphs {
        let mut lines = Vec::new();
        for s in &p.sentences {
            lines.push(format!("[{} - {}] {}", fmt_mmss(s.start), fmt_mmss(s.end), s.text));
        }
        blocks.push(lines.join("\n"));
    }
    blocks.join("\n\n")
}

pub fn render_srt(doc: &TranscriptDocument) -> String {
    let mut out = Vec::new();
    let mut idx = 1;
    for p in &doc.paragraphs {
        for s in &p.sentences {
            out.push(format!(
                "{}\n{} --> {}\n{}",
                idx,
                fmt_srt_time(s.start),
                fmt_srt_time(s.end),
                s.text
            ));
            idx += 1;
        }
    }
    out.join("\n\n")
}
