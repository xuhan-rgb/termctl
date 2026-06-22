use termctl::app::App;

fn main() -> eframe::Result<()> {
    // 文本模式：`termctl --list` 直接打印会话表，不开 GUI（便于无显示环境/调试）。
    if std::env::args().any(|a| a == "--list") {
        list_sessions();
        return Ok(());
    }
    let theme = termctl::theme::load();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1120.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "termctl",
        opts,
        Box::new(move |cc| {
            termctl::app::install_cjk_font(&cc.egui_ctx);
            termctl::theme::apply(&theme, &cc.egui_ctx);
            Ok(Box::new(App::new(theme)))
        }),
    )
}

fn list_sessions() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let hz = {
        let v = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        if v > 0 { v as u64 } else { 100 }
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut sessions = termctl::scan::enumerate(std::path::Path::new("/proc"), hz, now);
    termctl::scan::flag_agent_companions(&mut sessions);
    sessions.sort_by(|a, b| a.pts.cmp(&b.pts));
    println!(
        "{:<8} {:<7} {:<7} {:<14} {:>6}  {}",
        "PTS", "LEADER", "FG", "EMU", "AGE", "WHAT / CWD"
    );
    for s in &sessions {
        let kind = match s.kind {
            termctl::scan::Kind::ClaudeCode => "claude",
            termctl::scan::Kind::Codex => "codex",
            termctl::scan::Kind::IdleShell if s.near_agent => "idle~",
            termctl::scan::Kind::IdleShell => "idle",
            termctl::scan::Kind::OtherProc => "other",
        };
        let emu = format!("{:?}", s.emulator);
        println!(
            "{:<8} {:<7} {:<7} {:<14} {:>5}s  [{}] {}",
            s.pts,
            s.leader_pid,
            s.fg_pid,
            emu,
            s.age_secs,
            kind,
            s.cwd.display()
        );
    }
    println!("\n共 {} 个会话", sessions.len());
}
