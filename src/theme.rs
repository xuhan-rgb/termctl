use egui::Color32;
use std::path::PathBuf;

/// 可配置配色。默认天蓝（sky）方案；用户可在 ~/.config/termctl/theme.toml 覆盖。
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub accent: Color32,  // 高亮/选中/按钮 —— 天蓝
    pub bg: Color32,      // 窗口背景
    pub panel: Color32,   // 顶/底面板背景
    pub text: Color32,    // 文字
    pub danger: Color32,  // 关闭按钮（破坏性操作）
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            accent: Color32::from_rgb(0x38, 0xBD, 0xF8), // sky-400 天蓝
            bg: Color32::from_rgb(0xE8, 0xF5, 0xFE),     // 浅天蓝底
            panel: Color32::from_rgb(0xD3, 0xEB, 0xFB),  // 略深天蓝面板
            text: Color32::from_rgb(0x0B, 0x29, 0x42),   // 深蓝灰文字
            danger: Color32::from_rgb(0xE1, 0x4B, 0x4B), // 关闭=红
        }
    }
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_matches('"').trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

/// 在 base 基础上，按 `key = "#RRGGBB"` 行覆盖。无法识别的行/颜色忽略。
pub fn parse_config(text: &str, base: Theme) -> Theme {
    let mut t = base;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let Some(c) = parse_hex(v) else { continue };
        match k.trim() {
            "accent" => t.accent = c,
            "background" => t.bg = c,
            "panel" => t.panel = c,
            "text" => t.text = c,
            "danger" => t.danger = c,
            _ => {}
        }
    }
    t
}

pub fn config_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/termctl/theme.toml"))
}

const DEFAULT_FILE: &str = "\
# termctl 配色（天蓝默认）。改完保存重开 termctl 生效。值为 16 进制 #RRGGBB。
accent     = \"#38BDF8\"   # 高亮/选中/按钮（天蓝）
background = \"#E8F5FE\"   # 窗口背景
panel      = \"#D3EBFB\"   # 顶/底面板
text       = \"#0B2942\"   # 文字
danger     = \"#E14B4B\"   # 关闭按钮
";

/// 读取配置；不存在则写入默认文件（方便用户编辑），失败时回落到默认配色。
pub fn load() -> Theme {
    let Some(path) = config_path() else {
        return Theme::default();
    };
    if let Ok(text) = std::fs::read_to_string(&path) {
        return parse_config(&text, Theme::default());
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(&path, DEFAULT_FILE);
    }
    Theme::default()
}

/// 把配色应用到 egui（浅色基底 + 天蓝点缀）。
pub fn apply(theme: &Theme, ctx: &egui::Context) {
    let mut v = egui::Visuals::light();
    v.override_text_color = Some(theme.text);
    v.window_fill = theme.bg;
    v.panel_fill = theme.panel;
    v.extreme_bg_color = theme.bg;
    v.faint_bg_color = theme.panel;
    v.hyperlink_color = theme.accent;
    v.selection.bg_fill = theme.accent.gamma_multiply(0.45);
    v.selection.stroke.color = theme.accent;
    v.widgets.hovered.bg_fill = theme.accent.gamma_multiply(0.30);
    v.widgets.hovered.weak_bg_fill = theme.accent.gamma_multiply(0.20);
    v.widgets.active.bg_fill = theme.accent;
    v.widgets.active.weak_bg_fill = theme.accent;
    ctx.set_visuals(v);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_forms() {
        assert_eq!(parse_hex("#38BDF8"), Some(Color32::from_rgb(0x38, 0xBD, 0xF8)));
        assert_eq!(parse_hex("\"#ffffff\""), Some(Color32::from_rgb(255, 255, 255)));
        assert_eq!(parse_hex("zzz"), None);
    }

    #[test]
    fn config_overrides_only_known_keys() {
        let t = parse_config("accent = \"#000000\"\nbogus = \"#111111\"\n", Theme::default());
        assert_eq!(t.accent, Color32::from_rgb(0, 0, 0));
        assert_eq!(t.bg, Theme::default().bg); // 未提及 → 保持默认
    }
}
