use crate::scan::{self, Emulator, Kind, Session};
use crate::theme::Theme;
use crate::{actions, windows};
use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver};
use std::time::{SystemTime, UNIX_EPOCH};

/// egui 默认无 CJK 字形 → 装系统中文字体作 Proportional/Monospace 回退，解决中文乱码。
pub fn install_cjk_font(ctx: &egui::Context) {
    const CANDIDATES: &[&str] = &[
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
    ];
    for path in CANDIDATES {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "cjk".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push("cjk".to_owned());
            }
            ctx.set_fonts(fonts);
            return;
        }
    }
}

#[derive(PartialEq)]
enum Filter {
    All,
    Agents,
    Idle,
}

/// 一行渲染所需的快照（避免渲染时与 self 借用冲突）。
struct Row {
    pid: i32,
    near: bool,
    kind: String,
    pts: String,
    cwd: String,
    emu: String,
    age: String,
}

pub struct App {
    sessions: Vec<Session>,
    selected: HashSet<i32>, // leader_pid 集合
    search: String,
    filter: Filter,
    status: String,
    closing: Option<Receiver<Vec<(i32, Result<(), String>)>>>,
    theme: Theme,
}

fn hz() -> u64 {
    let v = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if v > 0 { v as u64 } else { 100 }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::ClaudeCode => "✳ Claude",
        Kind::Codex => "◆ Codex",
        Kind::IdleShell => "· 空 shell",
        Kind::OtherProc => "» 其他",
    }
}

fn emu_label(e: Emulator) -> &'static str {
    match e {
        Emulator::Kitty => "kitty",
        Emulator::GnomeTerminal => "gnome-terminal",
        Emulator::Terminator => "terminator",
        Emulator::Other => "?",
    }
}

fn fmt_age(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

impl App {
    pub fn new(theme: Theme) -> Self {
        let mut app = App {
            sessions: Vec::new(),
            selected: HashSet::new(),
            search: String::new(),
            filter: Filter::All,
            status: String::new(),
            closing: None,
            theme,
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        self.sessions = scan::enumerate(std::path::Path::new("/proc"), hz(), now_unix());
        // 标记"伴随 agent 的空闲 shell"（同模拟器同项目目录），避免误关
        scan::flag_agent_companions(&mut self.sessions);
        // 排序：agent 在前、空闲在后，同组按 pts
        self.sessions.sort_by(|a, b| {
            let rank = |k: Kind| match k {
                Kind::ClaudeCode => 0,
                Kind::Codex => 1,
                Kind::OtherProc => 2,
                Kind::IdleShell => 3,
            };
            rank(a.kind).cmp(&rank(b.kind)).then(a.pts.cmp(&b.pts))
        });
        // 预选空 shell —— 但放过伴随 agent 的那些
        self.selected = self
            .sessions
            .iter()
            .filter(|s| s.kind == Kind::IdleShell && !s.near_agent)
            .map(|s| s.leader_pid)
            .collect();
    }

    fn visible(&self) -> Vec<&Session> {
        let q = self.search.to_lowercase();
        self.sessions
            .iter()
            .filter(|s| {
                let pass_filter = match self.filter {
                    Filter::All => true,
                    Filter::Agents => matches!(s.kind, Kind::ClaudeCode | Kind::Codex),
                    Filter::Idle => s.kind == Kind::IdleShell,
                };
                let pass_search = q.is_empty()
                    || s.cwd.to_string_lossy().to_lowercase().contains(&q)
                    || s.cmdline.to_lowercase().contains(&q);
                pass_filter && pass_search
            })
            .collect()
    }

    fn start_close(&mut self) {
        let pids: Vec<i32> = self.selected.iter().copied().collect();
        if pids.is_empty() {
            return;
        }
        let n = pids.len();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(actions::close(&pids));
        });
        self.closing = Some(rx);
        self.status = format!("关闭 {n} 个会话中…");
    }

    /// 会话归属：agent 本身 + 伴随它的空闲 shell → 归 "Agent 区"。
    fn in_agent_zone(s: &Session) -> bool {
        matches!(s.kind, Kind::ClaudeCode | Kind::Codex)
            || (s.kind == Kind::IdleShell && s.near_agent)
    }

    fn to_row(s: &Session) -> Row {
        Row {
            pid: s.leader_pid,
            near: s.near_agent,
            kind: kind_label(s.kind).to_string(),
            pts: s.pts.clone(),
            cwd: s.cwd.to_string_lossy().to_string(),
            emu: emu_label(s.emulator).to_string(),
            age: fmt_age(s.age_secs),
        }
    }

    /// 渲染一栏会话列表。勾选框只管选择；行主体满宽可点击 → 跳转聚焦；鼠标悬停整行高亮。
    fn render_list(&mut self, ui: &mut egui::Ui, rows: Vec<Row>, focus_pid: &mut Option<i32>) {
        let accent = self.theme.accent;
        let hover_fill =
            egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 52);
        for r in rows {
            let mut checked = self.selected.contains(&r.pid);
            // 预留一个绘制槽位：高亮回填到这里 → 位于后续内容之下，不挡文字
            let bg_slot = ui.painter().add(egui::Shape::Noop);
            let inner = ui.horizontal(|ui| {
                if ui.checkbox(&mut checked, "").changed() {
                    if checked {
                        self.selected.insert(r.pid);
                    } else {
                        self.selected.remove(&r.pid);
                    }
                }
                // 行主体：只放静态 label（无交互子控件），整块 interact 成跳转点击区
                let body = ui
                    .scope(|ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(&r.kind);
                        ui.monospace(&r.pts);
                        ui.label(&r.cwd);
                        ui.weak(&r.emu);
                        ui.weak(&r.age);
                        if r.near {
                            ui.weak("↳");
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.colored_label(accent, "跳转 ↗");
                        });
                    })
                    .response
                    .interact(egui::Sense::click());
                if body.clicked() {
                    *focus_pid = Some(r.pid);
                }
            });
            // 整行矩形（铺满本栏宽度），鼠标悬停时回填高亮 + 手型光标
            let row = inner.response.rect;
            let full = egui::Rect::from_min_max(
                egui::pos2(ui.max_rect().left(), row.top()),
                egui::pos2(ui.max_rect().right(), row.bottom()),
            );
            if ui.rect_contains_pointer(full) {
                ui.painter().set(
                    bg_slot,
                    egui::Shape::rect_filled(full, egui::CornerRadius::same(4), hover_fill),
                );
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 轮询后台关闭结果
        if let Some(rx) = &self.closing {
            if let Ok(res) = rx.try_recv() {
                let ok = res.iter().filter(|(_, r)| r.is_ok()).count();
                self.status = format!("已关闭 {ok}/{} 个", res.len());
                self.closing = None;
                self.refresh();
            } else {
                ctx.request_repaint();
            }
        }

        let counts = (
            self.sessions.iter().filter(|s| s.kind == Kind::ClaudeCode).count(),
            self.sessions.iter().filter(|s| s.kind == Kind::Codex).count(),
            self.sessions.iter().filter(|s| s.kind == Kind::IdleShell).count(),
        );

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("termctl");
                ui.label(format!(
                    "{} claude · {} codex · {} 空 shell",
                    counts.0, counts.1, counts.2
                ));
                if ui.button("刷新").clicked() {
                    self.refresh();
                }
            });
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.filter, Filter::All, "全部");
                ui.selectable_value(&mut self.filter, Filter::Agents, "Agent");
                ui.selectable_value(&mut self.filter, Filter::Idle, "空闲");
                ui.label("🔍");
                ui.text_edit_singleline(&mut self.search);
            });
        });

        egui::TopBottomPanel::bottom("bottom").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("已选 {} 个", self.selected.len()));
                let busy = self.closing.is_some();
                let btn = egui::Button::new(
                    egui::RichText::new("关闭选中").color(egui::Color32::WHITE),
                )
                .fill(self.theme.danger);
                if ui
                    .add_enabled(!busy && !self.selected.is_empty(), btn)
                    .clicked()
                {
                    self.start_close();
                }
                if !self.status.is_empty() {
                    ui.label(&self.status);
                }
            });
        });

        let central = egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(&ctx.style()).fill(self.theme.bg));
        central.show(ctx, |ui| {
            // 先把可见会话拆成两栏：Agent 区 vs 可清理/其他（快照避免借用冲突）
            let (agent_rows, other_rows): (Vec<Row>, Vec<Row>) = {
                let vis = self.visible();
                let agent: Vec<Row> = vis
                    .iter()
                    .filter(|s| Self::in_agent_zone(s))
                    .map(|s| Self::to_row(s))
                    .collect();
                let other: Vec<Row> = vis
                    .iter()
                    .filter(|s| !Self::in_agent_zone(s))
                    .map(|s| Self::to_row(s))
                    .collect();
                (agent, other)
            };
            let (na, no) = (agent_rows.len(), other_rows.len());
            let accent = self.theme.accent;

            let mut focus_pid: Option<i32> = None;
            ui.columns(2, |cols| {
                cols[0].label(
                    egui::RichText::new(format!("✳ Agent 区 · {na}"))
                        .color(accent)
                        .strong(),
                );
                cols[0].separator();
                egui::ScrollArea::vertical()
                    .id_salt("agent_col")
                    .show(&mut cols[0], |ui| {
                        self.render_list(ui, agent_rows, &mut focus_pid);
                    });

                cols[1].label(
                    egui::RichText::new(format!("🧹 可清理 / 其他 · {no}")).strong(),
                );
                cols[1].separator();
                egui::ScrollArea::vertical()
                    .id_salt("other_col")
                    .show(&mut cols[1], |ui| {
                        self.render_list(ui, other_rows, &mut focus_pid);
                    });
            });

            if let Some(pid) = focus_pid {
                if let Some(s) = self.sessions.iter().find(|s| s.leader_pid == pid) {
                    match windows::focus_session(s) {
                        Ok(()) => self.status = format!("已聚焦 {}", s.pts),
                        Err(e) => self.status = format!("跳转失败：{e}"),
                    }
                }
            }
        });
    }
}
