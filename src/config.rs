use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2,
    VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_INSERT, VK_OEM_3, VK_PAUSE, VK_SPACE,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Например: "Ctrl+Shift+Space", "Alt+Z", "Ctrl+Alt+D", "F9"
    pub hotkey: String,
    /// Через сколько секунд тишины автоматически завершить диктовку и скрыть окно (0 = не скрывать)
    pub silence_timeout_sec: f32,
    /// Пауза между фразами (в секундах), после которой в живой диктовке вставляется новый абзац (\n\n)
    pub paragraph_pause_sec: f32,
    /// Позиция окна: "bottom-center", "top-center", "bottom-right", "top-right", "bottom-left", "top-left", "center"
    pub position: String,
    /// Ширина плашки в пикселях
    pub width: f32,
    /// Максимальная высота резинового окна (после достижения включается скролл)
    pub max_height: f32,
    /// Отступ от края экрана по горизонтали (px)
    pub margin_x: f32,
    /// Отступ от края экрана по вертикали (px)
    pub margin_y: f32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            hotkey: "Ctrl+Shift+Space".to_string(),
            silence_timeout_sec: 5.0,
            paragraph_pause_sec: 2.5,
            position: "bottom-center".to_string(),
            width: 660.0,
            max_height: 320.0,
            margin_x: 32.0,
            margin_y: 60.0,
        }
    }
}

impl AppConfig {
    pub fn load_or_create(exe_dir: &Path) -> Self {
        let cfg_path = exe_dir.join("config.toml");
        if let Ok(content) = fs::read_to_string(&cfg_path) {
            if let Ok(cfg) = toml::from_str(&content) {
                return cfg;
            }
        }
        let default_cfg = Self::default();
        if let Ok(serialized) = toml::to_string_pretty(&default_cfg) {
            let header = "# Настройки tiny-dictate (перезапустите программу после изменения)\n\
                          # hotkey: \"Ctrl+Shift+Space\", \"Alt+Z\", \"F9\", \"Insert\"\n\
                          # position: \"bottom-center\", \"top-center\", \"bottom-right\", \"top-right\", \"bottom-left\", \"top-left\", \"center\"\n\n";
            let _ = fs::write(&cfg_path, format!("{}{}", header, serialized));
        }
        default_cfg
    }

    pub fn calc_window_pos(&self, monitor_w: f32, monitor_h: f32, current_h: f32) -> (f32, f32) {
        let pos = self.position.trim().to_lowercase();
        let x = match pos.as_str() {
            "top-left" | "bottom-left" => self.margin_x,
            "top-right" | "bottom-right" => (monitor_w - self.width - self.margin_x).max(0.0),
            _ => ((monitor_w - self.width) * 0.5).max(0.0),
        };
        let y = match pos.as_str() {
            "top-left" | "top-center" | "top-right" => self.margin_y,
            "center" => ((monitor_h - current_h) * 0.5).max(0.0),
            _ => (monitor_h - current_h - self.margin_y).max(0.0),
        };
        (x, y)
    }

    pub fn parse_win32_hotkey(&self) -> (u32, u32) {
        let mut mods = MOD_NOREPEAT;
        let mut vk = VK_SPACE as u32;

        for part in self.hotkey.split('+') {
            let token = part.trim().to_uppercase();
            match token.as_str() {
                "CTRL" | "CONTROL" => mods |= MOD_CONTROL,
                "SHIFT" => mods |= MOD_SHIFT,
                "ALT" => mods |= MOD_ALT,
                "WIN" | "SUPER" => mods |= MOD_WIN,
                "SPACE" => vk = VK_SPACE as u32,
                "INSERT" | "INS" => vk = VK_INSERT as u32,
                "PAUSE" => vk = VK_PAUSE as u32,
                "TILDE" | "`" => vk = VK_OEM_3 as u32,
                "F1" => vk = VK_F1 as u32,
                "F2" => vk = VK_F2 as u32,
                "F3" => vk = VK_F3 as u32,
                "F4" => vk = VK_F4 as u32,
                "F5" => vk = VK_F5 as u32,
                "F6" => vk = VK_F6 as u32,
                "F7" => vk = VK_F7 as u32,
                "F8" => vk = VK_F8 as u32,
                "F9" => vk = VK_F9 as u32,
                "F10" => vk = VK_F10 as u32,
                "F11" => vk = VK_F11 as u32,
                "F12" => vk = VK_F12 as u32,
                s if s.len() == 1 => {
                    let b = s.as_bytes()[0];
                    if b.is_ascii_alphanumeric() {
                        vk = b as u32;
                    }
                }
                _ => {}
            }
        }
        (mods, vk)
    }
}
