use crate::audio::start_mic_stream;
use crate::config::AppConfig;
use crate::ffi::{Models, StreamEvent};
use eframe::egui;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

const MIN_OVERLAY_H: f32 = 96.0;

enum UiUpdate {
    Commit(String),
    Replace(String),
    Partial { open: String, tail: String },
}

pub fn run_overlay(models: Arc<Models>, langs: String, always_on: bool, cfg: AppConfig) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([cfg.width, MIN_OVERLAY_H])
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false),
        ..Default::default()
    };

    let (mods, vk) = cfg.parse_win32_hotkey();

    eframe::run_native(
        "tiny-dictate",
        options,
        Box::new(move |cc| {
            let toggle_flag = Arc::new(AtomicBool::new(false));
            let flag_clone = Arc::clone(&toggle_flag);
            let ctx_clone = cc.egui_ctx.clone();

            thread::spawn(move || unsafe {
                const HOTKEY_ID: i32 = 1;
                if RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, mods, vk) == 0 {
                    return;
                }
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY && msg.wParam == HOTKEY_ID as usize {
                        flag_clone.store(true, Ordering::SeqCst);
                        ctx_clone.request_repaint();
                    }
                }
            });

            Ok(Box::new(DictateApp::new(models, langs, toggle_flag, always_on, cfg)))
        }),
    )
}

struct DictateApp {
    models: Arc<Models>,
    langs: String,
    cfg: AppConfig,
    toggle_flag: Arc<AtomicBool>,
    is_recording: bool,
    always_on: bool,
    current_height: f32,
    last_speech_at: Instant,
    committed_text: String,
    open_text: String,
    tail_text: String,
    ui_rx: Option<Receiver<UiUpdate>>,
    _mic_stream: Option<cpal::Stream>,
}

impl DictateApp {
    fn new(models: Arc<Models>, langs: String, toggle_flag: Arc<AtomicBool>, always_on: bool, cfg: AppConfig) -> Self {
        let mut app = Self {
            models,
            langs,
            cfg,
            toggle_flag,
            is_recording: false,
            always_on,
            current_height: MIN_OVERLAY_H,
            last_speech_at: Instant::now(),
            committed_text: String::new(),
            open_text: String::new(),
            tail_text: String::new(),
            ui_rx: None,
            _mic_stream: None,
        };
        if always_on {
            app.start_listening();
        }
        app
    }
    fn start_listening(&mut self) {
        if self.is_recording { return; }
        self.committed_text.clear();
        self.open_text.clear();
        self.tail_text.clear();
        self.current_height = MIN_OVERLAY_H;
        self.last_speech_at = Instant::now();

        let (pcm_tx, pcm_rx) = mpsc::channel::<Vec<f32>>();
        let (ui_tx, ui_rx) = mpsc::channel::<UiUpdate>();

        if let Ok(stream) = start_mic_stream(pcm_tx) {
            self._mic_stream = Some(stream);
            self.ui_rx = Some(ui_rx);
            self.is_recording = true;

            let models = Arc::clone(&self.models);
            let langs = self.langs.clone();

            thread::spawn(move || {
                let lang_list: Vec<&str> = langs.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                let mut session = models.new_session(&lang_list);

                let forward = |events: Vec<StreamEvent>| {
                    for ev in events {
                        match ev {
                            StreamEvent::Commit(t) => { let _ = ui_tx.send(UiUpdate::Commit(t)); }
                            StreamEvent::Replace(t) => { let _ = ui_tx.send(UiUpdate::Replace(t)); }
                            StreamEvent::Partial { open, tail } => { let _ = ui_tx.send(UiUpdate::Partial { open, tail }); }
                        }
                    }
                };

                while let Ok(chunk) = pcm_rx.recv() {
                    forward(session.push(&chunk));
                }
                forward(session.finish());
            });
        }
    }

    fn stop_listening(&mut self) {
        if !self.is_recording { return; }
        self._mic_stream = None;
        self.is_recording = false;

        let leftover = format!("{}{}", self.open_text, self.tail_text);
        if !leftover.trim().is_empty() {
            inject_text_windows(&leftover);
        }
        self.open_text.clear();
        self.tail_text.clear();
        self.current_height = MIN_OVERLAY_H;
    }
}

impl eframe::App for DictateApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.toggle_flag.swap(false, Ordering::SeqCst) {
            if self.is_recording { self.stop_listening(); } else { self.start_listening(); }
        }

        let mut text_to_inject = String::new();
        if let Some(rx) = &self.ui_rx {
            while let Ok(msg) = rx.try_recv() {
                self.last_speech_at = Instant::now();
                match msg {
                    UiUpdate::Commit(chunk) => {
                        self.committed_text.push_str(&chunk);
                        self.open_text.clear();
                        self.tail_text.clear();
                        text_to_inject.push_str(&chunk);
                    }
                    UiUpdate::Replace(full) => {
                        self.committed_text = full;
                        self.open_text.clear();
                        self.tail_text.clear();
                    }
                    UiUpdate::Partial { open, tail } => {
                        if !open.is_empty() || !tail.is_empty() {
                            self.open_text = open;
                            self.tail_text = tail;
                        }
                    }
                }
            }
        }

        if !text_to_inject.trim().is_empty() {
            inject_text_windows(&text_to_inject);
        }

        let silence_elapsed = self.last_speech_at.elapsed().as_secs_f32();
        if self.is_recording && !self.always_on && self.cfg.silence_timeout_sec > 0.0 {
            if silence_elapsed >= self.cfg.silence_timeout_sec {
                self.stop_listening();
            }
        }

        if !self.is_recording && !self.always_on {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(-10000.0, -10000.0)));
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }

        let is_actively_speaking = !self.open_text.is_empty() || !self.tail_text.is_empty() || silence_elapsed < 0.8;
        let accent_color = if is_actively_speaking {
            egui::Color32::from_rgb(16, 185, 129)
        } else {
            egui::Color32::from_rgb(245, 158, 11)
        };

        let chrome_h = if !self.always_on && self.cfg.silence_timeout_sec > 0.0 { 68.0 } else { 52.0 };
        let max_scroll_h = (self.cfg.max_height - chrome_h).max(40.0);
        let mut measured_content_h = 24.0;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(egui::Color32::from_rgba_unmultiplied(15, 18, 24, 246))
                    .rounding(16.0)
                    .stroke(egui::Stroke::new(2.0_f32, accent_color))
                    .inner_margin(14.0),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(accent_color, "●");
                    let status = if is_actively_speaking { "Слушаю..." } else { "Пауза (авто-скрытие)..." };
                    ui.label(egui::RichText::new(status).strong().small().color(accent_color));
                    ui.label(egui::RichText::new(format!("• {}", self.cfg.hotkey)).small().color(egui::Color32::from_rgb(130, 145, 170)));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Скрыть").clicked() {
                            self.stop_listening();
                        }
                    });
                });

                ui.add_space(6.0);

                egui::ScrollArea::vertical()
                    .max_height(max_scroll_h)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let resp = ui.horizontal_wrapped(|ui| {
                            if self.committed_text.is_empty() && self.open_text.is_empty() && self.tail_text.is_empty() {
                                ui.label(egui::RichText::new("Начинайте говорить...").italics().size(16.0).color(egui::Color32::from_rgb(150, 165, 190)));
                            } else {
                                ui.label(egui::RichText::new(&self.committed_text).size(16.5).strong().color(egui::Color32::WHITE));
                                ui.label(egui::RichText::new(&self.open_text).size(16.5).color(egui::Color32::from_rgb(56, 189, 248)));
                                ui.label(egui::RichText::new(&self.tail_text).size(16.5).italics().color(egui::Color32::from_rgb(251, 191, 36)));
                            }
                        });
                        measured_content_h = resp.response.rect.height();
                    });

                if !self.always_on && self.cfg.silence_timeout_sec > 0.0 {
                    ui.add_space(6.0);
                    let progress = (1.0 - (silence_elapsed / self.cfg.silence_timeout_sec)).clamp(0.0, 1.0);
                    ui.add(egui::ProgressBar::new(progress).desired_height(3.0).fill(accent_color));
                }
            });

        // Динамический пересчет высоты окна и синхронный сдвиг позиции (чтобы плашка росла вверх от нижнего края)
        let target_h = (measured_content_h + chrome_h + 6.0).clamp(MIN_OVERLAY_H, self.cfg.max_height);
        if (target_h - self.current_height).abs() > 1.5 {
            self.current_height = target_h;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(self.cfg.width, self.current_height)));
        }

        if let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) {
            let (x, y) = self.cfg.calc_window_pos(monitor.x, monitor.y, self.current_height);
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(x, y)));
        }

        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

fn inject_text_windows(text: &str) {
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        let backup = clipboard.get_text().ok();
        if clipboard.set_text(text).is_ok() {
            if let Ok(mut enigo) = Enigo::new(&Settings::default()) {
                let _ = enigo.key(Key::Control, Direction::Press);
                let _ = enigo.key(Key::Unicode('v'), Direction::Click);
                let _ = enigo.key(Key::Control, Direction::Release);
            }
            if let Some(old_text) = backup {
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(120));
                    if let Ok(mut cb) = arboard::Clipboard::new() {
                        let _ = cb.set_text(old_text);
                    }
                });
            }
        }
    }
}
