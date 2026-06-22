use egui::Color32;
use std::path::PathBuf;

/// 可配置配色。深色中性底 + 克制高饱和点缀。
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub accent: Color32, // 高亮/选中/激活
    pub bg: Color32,     // 列表主区背景
    pub panel: Color32,  // 顶/底面板（略提亮做层次）
    pub text: Color32,   // 文字
    pub danger: Color32, // 关闭按钮（破坏性操作）
}

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// 命名预设。`midnight` 为默认。
pub fn preset(name: &str) -> Theme {
    match name {
        // Nord 极地配色：雾蓝灰、低饱和，耐看
        "nord" => Theme {
            bg: rgb(0x2E, 0x34, 0x40),
            panel: rgb(0x3B, 0x42, 0x52),
            text: rgb(0xEC, 0xEF, 0xF4),
            accent: rgb(0x88, 0xC0, 0xD0),
            danger: rgb(0xBF, 0x61, 0x6A),
        },
        // 石墨灰 + 翡翠绿：去蓝的中性方案
        "graphite" => Theme {
            bg: rgb(0x1B, 0x1B, 0x1F),
            panel: rgb(0x2A, 0x2A, 0x30),
            text: rgb(0xE6, 0xE6, 0xE6),
            accent: rgb(0x34, 0xD3, 0x99),
            danger: rgb(0xF8, 0x71, 0x71),
        },
        // midnight（默认）：深 slate 藏蓝底 + 亮天蓝 + 玫红
        _ => Theme {
            bg: rgb(0x0F, 0x17, 0x2A),
            panel: rgb(0x1E, 0x29, 0x3B),
            text: rgb(0xE2, 0xE8, 0xF0),
            accent: rgb(0x38, 0xBD, 0xF8),
            danger: rgb(0xF4, 0x3F, 0x5E),
        },
    }
}

impl Default for Theme {
    fn default() -> Self {
        preset("midnight")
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
    Some(rgb(r, g, b))
}

/// 在 base 基础上按 `key = "#RRGGBB"` 行覆盖；未识别的行/颜色忽略。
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

/// 从配置文本里取 `preset = "xxx"`（若有）。
fn preset_name_in(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == "preset" {
                return Some(v.trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

pub fn config_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/termctl/theme.toml"))
}

const DEFAULT_FILE: &str = "\
# termctl 配色。改完保存重开 termctl 生效。
# 选预设：midnight（默认）/ nord / graphite
preset = \"midnight\"

# 想微调，在预设基础上单独覆盖某色（去掉行首 # 即生效，值为 #RRGGBB）：
# accent     = \"#38BDF8\"   # 高亮/选中
# background = \"#0F172A\"   # 列表背景
# panel      = \"#1E293B\"   # 顶/底面板
# text       = \"#E2E8F0\"   # 文字
# danger     = \"#F43F5E\"   # 关闭按钮
";

/// 读取配置：env `TERMCTL_THEME` > 配置文件 `preset=` > midnight；再叠加逐键覆盖。
/// 配置文件不存在则写入默认模板，便于用户编辑。
pub fn load() -> Theme {
    let text = config_path().and_then(|p| std::fs::read_to_string(&p).ok());

    let name = std::env::var("TERMCTL_THEME")
        .ok()
        .or_else(|| text.as_deref().and_then(preset_name_in))
        .unwrap_or_else(|| "midnight".to_string());
    let base = preset(&name);

    if text.is_none() {
        if let Some(path) = config_path() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&path, DEFAULT_FILE);
        }
    }

    match text {
        Some(t) => parse_config(&t, base),
        None => base,
    }
}

fn is_dark(c: Color32) -> bool {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    l < 128.0
}

/// 应用配色到 egui：按背景明暗自动选深/浅基底，再覆盖关键颜色。
pub fn apply(theme: &Theme, ctx: &egui::Context) {
    let mut v = if is_dark(theme.bg) {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.override_text_color = Some(theme.text);
    v.window_fill = theme.bg;
    v.panel_fill = theme.panel;
    v.extreme_bg_color = theme.bg;
    v.faint_bg_color = theme.panel;
    v.hyperlink_color = theme.accent;
    v.selection.bg_fill = theme.accent.gamma_multiply(0.45);
    v.selection.stroke = egui::Stroke::new(1.0, theme.accent);
    v.widgets.hovered.weak_bg_fill = theme.accent.gamma_multiply(0.22);
    v.widgets.active.weak_bg_fill = theme.accent.gamma_multiply(0.55);
    v.widgets.active.bg_fill = theme.accent;
    ctx.set_visuals(v);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_forms() {
        assert_eq!(parse_hex("#38BDF8"), Some(rgb(0x38, 0xBD, 0xF8)));
        assert_eq!(parse_hex("\"#ffffff\""), Some(rgb(255, 255, 255)));
        assert_eq!(parse_hex("zzz"), None);
    }

    #[test]
    fn config_overrides_only_known_keys() {
        let t = parse_config("accent = \"#000000\"\nbogus = \"#111111\"\n", Theme::default());
        assert_eq!(t.accent, rgb(0, 0, 0));
        assert_eq!(t.bg, Theme::default().bg);
    }

    #[test]
    fn preset_selects_palette() {
        assert_eq!(preset("nord").accent, rgb(0x88, 0xC0, 0xD0));
        assert_eq!(preset("graphite").accent, rgb(0x34, 0xD3, 0x99));
        assert_eq!(preset("unknown"), preset("midnight"));
        assert_eq!(preset_name_in("preset = \"nord\"\n").as_deref(), Some("nord"));
    }
}
