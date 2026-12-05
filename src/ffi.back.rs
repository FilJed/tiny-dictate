use serde::{Deserialize, Serialize};
use std::ffi::{CStr, CString};
use std::fs;
use std::os::raw::{c_char, c_int, c_uint};
use std::ptr;

#[repr(C)]
pub struct TinyAsrModels { _private: [u8; 0] }
#[repr(C)]
pub struct TinyAsrSession { _private: [u8; 0] }
#[repr(C)]
pub struct TinyAsrFile { _private: [u8; 0] }

unsafe extern "C" {
    fn tinyasr_load(
        asr: *const u8,
        asr_len: usize,
        vad: *const u8,
        vad_len: usize,
        err: *mut c_char,
        err_len: usize,
    ) -> *mut TinyAsrModels;

    fn tinyasr_set_para(
        m: *mut TinyAsrModels,
        para: *const u8,
        para_len: usize,
        err: *mut c_char,
        err_len: usize,
    ) -> c_int;

    fn tinyasr_free(m: *mut TinyAsrModels);
    fn tinyasr_set_threads(m: *mut TinyAsrModels, threads: c_uint);

    fn tinyasr_session_new(
        m: *const TinyAsrModels,
        langs: *const c_char,
        start_lang: *const c_char,
        clock: Option<extern "C" fn() -> f64>,
        beam: c_uint,
        low_cpu: c_int,
    ) -> *mut TinyAsrSession;
    fn tinyasr_session_push(s: *mut TinyAsrSession, pcm: *const f32, n: usize) -> *const c_char;
    fn tinyasr_session_finish(s: *mut TinyAsrSession) -> *const c_char;
    fn tinyasr_session_free(s: *mut TinyAsrSession);

    fn tinyasr_file_new(
        m: *const TinyAsrModels,
        pcm: *const f32,
        n: usize,
        langs: *const c_char,
        beam: c_uint,
    ) -> *mut TinyAsrFile;
    fn tinyasr_file_next(f: *mut TinyAsrFile) -> *const c_char;
    fn tinyasr_file_free(f: *mut TinyAsrFile);
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct WordToken {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum StreamEvent {
    Commit { words: Vec<WordToken> },
    Replace { words: Vec<WordToken> },
}

pub struct Models {
    ptr: *mut TinyAsrModels,
}
unsafe impl Send for Models {}
unsafe impl Sync for Models {}

impl Models {
    pub fn load(
        asr_path: &str,
        vad_path: &str,
        para_path: Option<&str>,
        threads: u32,
    ) -> anyhow::Result<Self> {
        // Читаем несжатые файлы моделей в память (библиотека скопирует их внутрь)
        let asr_bytes = fs::read(asr_path)
            .map_err(|e| anyhow::anyhow!("Не удалось прочитать модель {}: {}", asr_path, e))?;
        let vad_bytes = fs::read(vad_path)
            .map_err(|e| anyhow::anyhow!("Не удалось прочитать VAD {}: {}", vad_path, e))?;

        let mut err_buf = vec![0i8; 512];
        let ptr = unsafe {
            tinyasr_load(
                asr_bytes.as_ptr(),
                asr_bytes.len(),
                vad_bytes.as_ptr(),
                vad_bytes.len(),
                err_buf.as_mut_ptr(),
                err_buf.len(),
            )
        };

        if ptr.is_null() {
            let reason = unsafe { CStr::from_ptr(err_buf.as_ptr()).to_string_lossy() };
            anyhow::bail!("Ошибка инициализации tinyasr: {}", reason);
        }

        // Опционально подключаем модель расстановки абзацев (.tpar)
        if let Some(p_path) = para_path {
            let para_bytes = fs::read(p_path)?;
            let ok = unsafe {
                tinyasr_set_para(
                    ptr,
                    para_bytes.as_ptr(),
                    para_bytes.len(),
                    err_buf.as_mut_ptr(),
                    err_buf.len(),
                )
            };
            if ok == 0 {
                let reason = unsafe { CStr::from_ptr(err_buf.as_ptr()).to_string_lossy() };
                eprintln!("Предупреждение (tpar не загружен): {}", reason);
            }
        }

        unsafe { tinyasr_set_threads(ptr, threads) };
        Ok(Self { ptr })
    }

    pub fn new_session(&self, langs: &str) -> Session {
        let c_langs = CString::new(langs).unwrap();
        let ptr = unsafe {
            tinyasr_session_new(self.ptr, c_langs.as_ptr(), ptr::null(), None, 4, 0)
        };
        Session { ptr }
    }

    pub fn transcribe_pcm(&self, pcm: &[f32], langs: &str) -> Vec<WordToken> {
        let c_langs = CString::new(langs).unwrap();
        let f_ptr = unsafe { tinyasr_file_new(self.ptr, pcm.as_ptr(), pcm.len(), c_langs.as_ptr(), 4) };
        let mut result = Vec::new();
        if f_ptr.is_null() {
            return result;
        }
        loop {
            let json_ptr = unsafe { tinyasr_file_next(f_ptr) };
            if json_ptr.is_null() {
                break;
            }
            let json_str = unsafe { CStr::from_ptr(json_ptr).to_string_lossy() };
            if let Ok(mut words) = serde_json::from_str::<Vec<WordToken>>(&json_str) {
                result.append(&mut words);
            }
        }
        unsafe { tinyasr_file_free(f_ptr) };
        result
    }
}

impl Drop for Models {
    fn drop(&mut self) {
        unsafe { tinyasr_free(self.ptr) };
    }
}

pub struct Session {
    ptr: *mut TinyAsrSession,
}
unsafe impl Send for Session {}

impl Session {
    pub fn push(&mut self, pcm: &[f32]) -> Vec<StreamEvent> {
        let json_ptr = unsafe { tinyasr_session_push(self.ptr, pcm.as_ptr(), pcm.len()) };
        Self::parse_events(json_ptr)
    }

    pub fn finish(&mut self) -> Vec<StreamEvent> {
        let json_ptr = unsafe { tinyasr_session_finish(self.ptr) };
        Self::parse_events(json_ptr)
    }

    fn parse_events(ptr: *const c_char) -> Vec<StreamEvent> {
        if ptr.is_null() {
            return Vec::new();
        }
        let s = unsafe { CStr::from_ptr(ptr).to_string_lossy() };
        serde_json::from_str(&s).unwrap_or_default()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe { tinyasr_session_free(self.ptr) };
    }
}
