# termctl MVP Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 一个 egui 单窗口，扫 /proc 列出全机终端会话（kitty/gnome-terminal/terminator），标注 Claude/Codex/空闲shell/目录/时长，预选空 shell 一键关闭，点行尽力聚焦窗口。

**Architecture:** 无守护进程、纯快照扫描。`scan` 读 /proc 产出 `Vec<Session>`（纯函数，假 /proc 可测）；`actions` 用 libc 信号关闭会话首进程；`windows` 解析 wmctrl 做窗口级聚焦；`app`/`main` 用 egui 装配。

**Tech Stack:** Rust 2024 · eframe/egui 0.33.3 · libc 0.2 · tempfile(dev) · 外部命令 wmctrl

## Global Constraints

- edition = "2024"；crate 同时产 lib（供测试/`main` 复用）与 bin。
- 依赖仅：`eframe=0.33.3`、`egui=0.33.3`、`libc=0.2`；dev：`tempfile=3`。
- 平台 Linux/X11；聚焦经外部 `wmctrl`，缺失时优雅降级不 panic。
- 关闭语义：对会话首进程发 **SIGHUP**（等同关闭终端的挂断）→ 宽限 2s → 残留 **SIGKILL**。
- kitty 精准标签聚焦属 v0.2，本计划不实现。

---

### Task 1: 项目骨架 + 空窗口

**Files:**
- Create: `Cargo.toml`, `src/lib.rs`, `src/main.rs`

**Interfaces:**
- Produces: crate `termctl` 暴露 `pub mod scan; pub mod actions; pub mod windows; pub mod app;`（后续任务逐个填充）。

- [ ] **Step 1: 写 Cargo.toml**

```toml
[package]
name = "termctl"
version = "0.1.0"
edition = "2024"

[lib]
name = "termctl"
path = "src/lib.rs"

[[bin]]
name = "termctl"
path = "src/main.rs"

[dependencies]
eframe = "0.33.3"
egui = "0.33.3"
libc = "0.2"

[dev-dependencies]
tempfile = "3"
```

- [ ] **Step 2: 写 src/lib.rs（先建空模块，避免编译错误）**

先建占位模块文件 `src/scan/mod.rs`、`src/actions.rs`、`src/windows/mod.rs`、`src/app.rs`，内容各为 `// filled in later tasks`，lib.rs：

```rust
pub mod scan;
pub mod actions;
pub mod windows;
pub mod app;
```

`src/app.rs` 暂放最小 App：

```rust
pub struct App;
impl App {
    pub fn new() -> Self { App }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| { ui.label("termctl"); });
    }
}
```

- [ ] **Step 3: 写 src/main.rs**

```rust
use termctl::app::App;

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions::default();
    eframe::run_native(
        "termctl",
        opts,
        Box::new(|_cc| Ok(Box::new(App::new()))),
    )
}
```

- [ ] **Step 4: 编译验证**

Run: `cargo build`
Expected: 编译通过（可能有 unused 警告）。

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: termctl 项目骨架与空窗口"
```

---

### Task 2: /proc 解析原语

**Files:**
- Create: `src/scan/procfs.rs`
- Modify: `src/scan/mod.rs`（加 `pub mod procfs;`）

**Interfaces:**
- Produces:
  - `struct ProcStat { pid:i32, comm:String, ppid:i32, session:i32, tty_nr:i32, tpgid:i32, starttime:u64 }`
  - `fn parse_stat(content:&str)->Option<ProcStat>`
  - `fn pts_name(tty_nr:i32)->Option<String>`
  - `fn list_pids(proc_root:&Path)->Vec<i32>`
  - `fn read_stat(proc_root:&Path,pid:i32)->Option<ProcStat>`
  - `fn read_cmdline(proc_root:&Path,pid:i32)->Option<String>`
  - `fn read_cwd(proc_root:&Path,pid:i32)->Option<PathBuf>`
  - `fn read_btime(proc_root:&Path)->Option<u64>`
  - `fn age_secs(starttime_ticks:u64,btime:u64,hz:u64,now_unix:u64)->u64`

- [ ] **Step 1: 写失败测试 src/scan/procfs.rs（含 #[cfg(test)]）**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_stat_with_parens_in_comm() {
        let line = "300 ((ba)d name) S 200 300 200 34820 300 0 0 0 0 0 1 2 0 0 20 0 1 0 50000 0 0";
        let s = parse_stat(line).unwrap();
        assert_eq!(s.pid, 300);
        assert_eq!(s.comm, "(ba)d name");
        assert_eq!(s.ppid, 200);
        assert_eq!(s.session, 200);
        assert_eq!(s.tty_nr, 34820);
        assert_eq!(s.tpgid, 300);
        assert_eq!(s.starttime, 50000);
    }
    #[test]
    fn pts_name_decodes_major_136() {
        assert_eq!(pts_name(34820).as_deref(), Some("pts/4"));
        assert_eq!(pts_name(34821).as_deref(), Some("pts/5"));
        assert_eq!(pts_name(0), None);
    }
    #[test]
    fn age_is_now_minus_start() {
        // start_unix = 1700000000 + 50000/100 = 1700000500; now 1700000800 => 300
        assert_eq!(age_secs(50000, 1700000000, 100, 1700000800), 300);
        assert_eq!(age_secs(50000, 1700000000, 100, 1700000000), 0); // saturating
    }
}
```

- [ ] **Step 2: 运行测试确认失败**

Run: `cargo test --lib procfs`
Expected: 编译失败（函数未定义）。

- [ ] **Step 3: 写实现（置于测试模块之前）**

```rust
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ProcStat {
    pub pid: i32,
    pub comm: String,
    pub ppid: i32,
    pub session: i32,
    pub tty_nr: i32,
    pub tpgid: i32,
    pub starttime: u64,
}

pub fn parse_stat(content: &str) -> Option<ProcStat> {
    let open = content.find('(')?;
    let close = content.rfind(')')?;
    let pid: i32 = content[..open].trim().parse().ok()?;
    let comm = content[open + 1..close].to_string();
    let rest = content[close + 1..].trim();
    let f: Vec<&str> = rest.split_whitespace().collect();
    // rest 从字段3(state)开始: f[1]=ppid(4) f[3]=session(6) f[4]=tty_nr(7) f[5]=tpgid(8) f[19]=starttime(22)
    Some(ProcStat {
        pid,
        comm,
        ppid: f.get(1)?.parse().ok()?,
        session: f.get(3)?.parse().ok()?,
        tty_nr: f.get(4)?.parse().ok()?,
        tpgid: f.get(5)?.parse().ok()?,
        starttime: f.get(19)?.parse().ok()?,
    })
}

pub fn pts_name(tty_nr: i32) -> Option<String> {
    let t = tty_nr as u32;
    let major = (t >> 8) & 0xfff;
    let minor = (t & 0xff) | ((t >> 12) & 0xfff00);
    if (136..=143).contains(&major) {
        Some(format!("pts/{}", (major - 136) * 256 + minor))
    } else {
        None
    }
}

pub fn list_pids(proc_root: &Path) -> Vec<i32> {
    let mut v = Vec::new();
    if let Ok(rd) = fs::read_dir(proc_root) {
        for e in rd.flatten() {
            if let Some(n) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) {
                v.push(n);
            }
        }
    }
    v
}

pub fn read_stat(proc_root: &Path, pid: i32) -> Option<ProcStat> {
    let p = proc_root.join(pid.to_string()).join("stat");
    parse_stat(&fs::read_to_string(p).ok()?)
}

pub fn read_cmdline(proc_root: &Path, pid: i32) -> Option<String> {
    let raw = fs::read(proc_root.join(pid.to_string()).join("cmdline")).ok()?;
    let s = raw
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    if s.is_empty() { None } else { Some(s) }
}

pub fn read_cwd(proc_root: &Path, pid: i32) -> Option<PathBuf> {
    fs::read_link(proc_root.join(pid.to_string()).join("cwd")).ok()
}

pub fn read_btime(proc_root: &Path) -> Option<u64> {
    let content = fs::read_to_string(proc_root.join("stat")).ok()?;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("btime ") {
            return rest.trim().parse().ok();
        }
    }
    None
}

pub fn age_secs(starttime_ticks: u64, btime: u64, hz: u64, now_unix: u64) -> u64 {
    let hz = if hz == 0 { 100 } else { hz };
    let start_unix = btime + starttime_ticks / hz;
    now_unix.saturating_sub(start_unix)
}
```

并在 `src/scan/mod.rs` 顶部加 `pub mod procfs;`。

- [ ] **Step 4: 运行测试确认通过**

Run: `cargo test --lib procfs`
Expected: 3 passed。

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: /proc 解析原语（stat/pts/cmdline/cwd/age）"
```

---

### Task 3: 会话分类

**Files:**
- Create: `src/scan/classify.rs`
- Modify: `src/scan/mod.rs`（加 `pub mod classify;`）

**Interfaces:**
- Produces:
  - `enum Kind { ClaudeCode, Codex, IdleShell, OtherProc }`（derive Debug,Clone,Copy,PartialEq,Eq）
  - `fn is_shell(comm:&str)->bool`
  - `fn classify(fg_comm:&str, fg_cmdline:&str, fg_is_leader_shell:bool)->Kind`

- [ ] **Step 1: 写失败测试**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_claude() {
        assert_eq!(classify("claude", "claude --resume x", false), Kind::ClaudeCode);
        assert_eq!(classify("node", "/home/u/.local/bin/claude", false), Kind::ClaudeCode);
    }
    #[test]
    fn detects_codex() {
        assert_eq!(classify("codex", "codex", false), Kind::Codex);
        assert_eq!(classify("node", "node .../codex/cli.js", false), Kind::Codex);
    }
    #[test]
    fn idle_shell_only_when_fg_is_leader_shell() {
        assert_eq!(classify("bash", "bash", true), Kind::IdleShell);
        assert_eq!(classify("vim", "vim a.txt", false), Kind::OtherProc);
    }
}
```

- [ ] **Step 2: 运行确认失败**

Run: `cargo test --lib classify`
Expected: 编译失败。

- [ ] **Step 3: 写实现**

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    ClaudeCode,
    Codex,
    IdleShell,
    OtherProc,
}

const SHELLS: &[&str] = &["bash", "zsh", "fish", "sh", "dash"];

pub fn is_shell(comm: &str) -> bool {
    SHELLS.contains(&comm)
}

pub fn classify(fg_comm: &str, fg_cmdline: &str, fg_is_leader_shell: bool) -> Kind {
    let first = fg_cmdline.split_whitespace().next().unwrap_or("");
    let claude = fg_comm == "claude"
        || fg_cmdline.contains("/claude")
        || first == "claude";
    let codex = fg_comm == "codex" || fg_cmdline.contains("codex");
    if claude {
        Kind::ClaudeCode
    } else if codex {
        Kind::Codex
    } else if fg_is_leader_shell {
        Kind::IdleShell
    } else {
        Kind::OtherProc
    }
}
```

并在 `src/scan/mod.rs` 加 `pub mod classify;`。

- [ ] **Step 4: 运行确认通过**

Run: `cargo test --lib classify`
Expected: 3 passed。

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: 会话分类（claude/codex/空闲shell/其他）"
```

---

### Task 4: scan::enumerate 汇总会话

**Files:**
- Modify: `src/scan/mod.rs`

**Interfaces:**
- Consumes: `procfs::*`、`classify::{Kind,is_shell,classify}`
- Produces:
  - `enum Emulator { Kitty, GnomeTerminal, Terminator, Other }`（Debug,Clone,Copy,PartialEq,Eq）
  - `struct Session { pts:String, leader_pid:i32, fg_pid:i32, cwd:PathBuf, emulator:Emulator, emu_pid:i32, kind:Kind, cmdline:String, age_secs:u64 }`
  - `fn enumerate(proc_root:&Path, hz:u64, now_unix:u64)->Vec<Session>`

- [ ] **Step 1: 写失败测试（用 tempfile 造假 /proc）**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::tempdir;

    fn write_proc(root: &std::path::Path, pid: i32, stat: &str, cmd: &str, cwd: Option<&str>) {
        let d = root.join(pid.to_string());
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("stat"), stat).unwrap();
        let cmdline: Vec<u8> = cmd.bytes().chain(std::iter::once(0)).collect();
        fs::write(d.join("cmdline"), cmdline).unwrap();
        if let Some(c) = cwd { symlink(c, d.join("cwd")).unwrap(); }
    }

    #[test]
    fn enumerates_claude_and_idle_sessions() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("stat"), "btime 1700000000\n").unwrap();
        // kitty 模拟器 pid100（无 tty）
        write_proc(root, 100, "100 (kitty) S 1 100 100 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 10000 0 0", "kitty", None);
        // 会话首 bash pid200 在 pts/4，前台=claude(300)
        write_proc(root, 200, "200 (bash) S 100 200 200 34820 300 0 0 0 0 0 0 0 0 0 20 0 1 0 50000 0 0", "bash", Some("/home/me/proj"));
        write_proc(root, 300, "300 (claude) S 200 300 200 34820 300 0 0 0 0 0 0 0 0 0 20 0 1 0 51000 0 0", "claude --resume x", Some("/home/me/proj"));
        // 空闲 bash pid400 在 pts/5，前台=自身
        write_proc(root, 400, "400 (bash) S 100 400 400 34821 400 0 0 0 0 0 0 0 0 0 20 0 1 0 60000 0 0", "bash", Some("/tmp"));

        let mut s = enumerate(root, 100, 1700000800);
        s.sort_by(|a, b| a.pts.cmp(&b.pts));
        assert_eq!(s.len(), 2);

        let c = s.iter().find(|x| x.pts == "pts/4").unwrap();
        assert_eq!(c.kind, Kind::ClaudeCode);
        assert_eq!(c.leader_pid, 200);
        assert_eq!(c.fg_pid, 300);
        assert_eq!(c.cwd, std::path::PathBuf::from("/home/me/proj"));
        assert_eq!(c.emulator, Emulator::Kitty);
        assert_eq!(c.emu_pid, 100);
        assert_eq!(c.age_secs, 300); // 200 的 starttime 50000

        let idle = s.iter().find(|x| x.pts == "pts/5").unwrap();
        assert_eq!(idle.kind, Kind::IdleShell);
        assert_eq!(idle.leader_pid, 400);
    }
}
```

- [ ] **Step 2: 运行确认失败**

Run: `cargo test --lib scan::`
Expected: 编译失败。

- [ ] **Step 3: 写实现（src/scan/mod.rs，置于模块声明之后、tests 之前）**

```rust
pub mod procfs;
pub mod classify;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use classify::Kind;
use procfs::ProcStat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emulator {
    Kitty,
    GnomeTerminal,
    Terminator,
    Other,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub pts: String,
    pub leader_pid: i32,
    pub fg_pid: i32,
    pub cwd: PathBuf,
    pub emulator: Emulator,
    pub emu_pid: i32,
    pub kind: Kind,
    pub cmdline: String,
    pub age_secs: u64,
}

fn find_emulator(stats: &HashMap<i32, ProcStat>, start: i32) -> (Emulator, i32) {
    let mut cur = stats.get(&start).map(|s| s.ppid).unwrap_or(0);
    let mut guard = 0;
    while cur > 1 && guard < 50 {
        let Some(s) = stats.get(&cur) else { break };
        let e = match s.comm.as_str() {
            "kitty" => Some(Emulator::Kitty),
            "gnome-terminal-" => Some(Emulator::GnomeTerminal),
            "terminator" => Some(Emulator::Terminator),
            _ => None,
        };
        if let Some(em) = e {
            return (em, cur);
        }
        cur = s.ppid;
        guard += 1;
    }
    (Emulator::Other, 0)
}

pub fn enumerate(proc_root: &Path, hz: u64, now_unix: u64) -> Vec<Session> {
    let mut stats: HashMap<i32, ProcStat> = HashMap::new();
    for pid in procfs::list_pids(proc_root) {
        if let Some(s) = procfs::read_stat(proc_root, pid) {
            stats.insert(pid, s);
        }
    }
    let btime = procfs::read_btime(proc_root).unwrap_or(0);

    // 按 tty 归组（仅 pts）
    let mut by_tty: HashMap<i32, Vec<i32>> = HashMap::new();
    for (pid, s) in &stats {
        if procfs::pts_name(s.tty_nr).is_some() {
            by_tty.entry(s.tty_nr).or_default().push(*pid);
        }
    }

    let mut sessions = Vec::new();
    for (tty_nr, members) in by_tty {
        let pts = procfs::pts_name(tty_nr).unwrap();
        // 会话首：pid == session；否则取最小 pid 兜底
        let leader = members
            .iter()
            .copied()
            .find(|pid| stats[pid].session == *pid)
            .or_else(|| members.iter().copied().min());
        let Some(leader) = leader else { continue };
        let leader_stat = stats[&leader].clone();

        // 前台进程：pid == leader.tpgid；否则退回 leader
        let fg = if stats.contains_key(&leader_stat.tpgid) {
            leader_stat.tpgid
        } else {
            leader
        };
        let fg_stat = stats[&fg].clone();
        let fg_cmdline = procfs::read_cmdline(proc_root, fg).unwrap_or_default();
        let cwd = procfs::read_cwd(proc_root, fg)
            .or_else(|| procfs::read_cwd(proc_root, leader))
            .unwrap_or_default();

        let fg_is_leader_shell = fg == leader && classify::is_shell(&leader_stat.comm);
        let kind = classify::classify(&fg_stat.comm, &fg_cmdline, fg_is_leader_shell);
        let (emulator, emu_pid) = find_emulator(&stats, leader);
        let age_secs = procfs::age_secs(leader_stat.starttime, btime, hz, now_unix);

        let cmdline = if fg_cmdline.is_empty() {
            fg_stat.comm.clone()
        } else {
            fg_cmdline
        };

        sessions.push(Session {
            pts,
            leader_pid: leader,
            fg_pid: fg,
            cwd,
            emulator,
            emu_pid,
            kind,
            cmdline,
            age_secs,
        });
    }
    sessions
}
```

- [ ] **Step 4: 运行确认通过**

Run: `cargo test --lib scan::`
Expected: enumerates_claude_and_idle_sessions passed。

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: scan::enumerate 汇总 /proc 会话"
```

---

### Task 5: actions::close 关闭会话

**Files:**
- Create: `src/actions.rs`（覆盖占位）

**Interfaces:**
- Produces:
  - `fn close(pids:&[i32])->Vec<(i32,Result<(),String>)>`
  - `fn close_with_grace(pids:&[i32], grace:Duration)->Vec<(i32,Result<(),String>)>`

- [ ] **Step 1: 写失败测试（拿真 sleep 进程）**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Duration;

    #[test]
    fn close_terminates_real_process() {
        let mut child = Command::new("sleep").arg("100").spawn().unwrap();
        let pid = child.id() as i32;
        let res = close_with_grace(&[pid], Duration::from_millis(200));
        assert_eq!(res.len(), 1);
        assert!(res[0].1.is_ok());
        // 回收僵尸并确认非正常退出（被信号杀死）
        let status = child.wait().unwrap();
        assert!(!status.success());
    }
}
```

- [ ] **Step 2: 运行确认失败**

Run: `cargo test --lib actions`
Expected: 编译失败。

- [ ] **Step 3: 写实现**

```rust
use std::thread;
use std::time::Duration;

fn alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

pub fn close(pids: &[i32]) -> Vec<(i32, Result<(), String>)> {
    close_with_grace(pids, Duration::from_millis(2000))
}

pub fn close_with_grace(pids: &[i32], grace: Duration) -> Vec<(i32, Result<(), String>)> {
    // 第一轮：SIGHUP（等同关闭终端的挂断，让 claude 走退出流程）
    for &pid in pids {
        unsafe { libc::kill(pid, libc::SIGHUP); }
    }
    thread::sleep(grace);
    // 第二轮：残留 SIGKILL
    pids.iter()
        .map(|&pid| {
            if !alive(pid) {
                return (pid, Ok(()));
            }
            let r = unsafe { libc::kill(pid, libc::SIGKILL) };
            if r == 0 {
                (pid, Ok(()))
            } else {
                (pid, Err(std::io::Error::last_os_error().to_string()))
            }
        })
        .collect()
}
```

- [ ] **Step 4: 运行确认通过**

Run: `cargo test --lib actions`
Expected: close_terminates_real_process passed。

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: actions::close（SIGHUP→宽限→SIGKILL）"
```

---

### Task 6: windows 窗口级聚焦

**Files:**
- Create: `src/windows/wmctrl.rs`
- Modify: `src/windows/mod.rs`

**Interfaces:**
- Consumes: `crate::scan::Session`
- Produces:
  - `struct WmctrlWin { id:String, pid:i32, title:String }`
  - `fn parse_wmctrl(output:&str)->Vec<WmctrlWin>`
  - `fn focus_session(session:&Session)->Result<(),String>`（查 `wmctrl -lp`，按 `emu_pid` 找窗口→`wmctrl -ia <id>`）

- [ ] **Step 1: 写失败测试（解析器纯函数）**

```rust
// src/windows/wmctrl.rs
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_lines_with_spaced_titles() {
        let out = "0x04164e2e  0 5622   host ✳ Claude Code\n0x0100000a  1 6158 host kitty\n";
        let w = parse_wmctrl(out);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].id, "0x04164e2e");
        assert_eq!(w[0].pid, 5622);
        assert_eq!(w[0].title, "✳ Claude Code");
        assert_eq!(w[1].pid, 6158);
        assert_eq!(w[1].title, "kitty");
    }
}
```

- [ ] **Step 2: 运行确认失败**

Run: `cargo test --lib wmctrl`
Expected: 编译失败。

- [ ] **Step 3: 写实现**

`src/windows/wmctrl.rs`：

```rust
use crate::scan::Session;
use std::process::Command;

#[derive(Debug, Clone)]
pub struct WmctrlWin {
    pub id: String,
    pub pid: i32,
    pub title: String,
}

pub fn parse_wmctrl(output: &str) -> Vec<WmctrlWin> {
    let mut wins = Vec::new();
    for line in output.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.len() < 4 {
            continue;
        }
        let Ok(pid) = toks[2].parse::<i32>() else { continue };
        // 列：id desktop pid host title... ；标题 = 第 4 个空白段之后
        let title = toks[4..].join(" ");
        wins.push(WmctrlWin {
            id: toks[0].to_string(),
            pid,
            title,
        });
    }
    wins
}

pub fn focus_session(session: &Session) -> Result<(), String> {
    if session.emu_pid == 0 {
        return Err("未知属主窗口".into());
    }
    let out = Command::new("wmctrl")
        .arg("-lp")
        .output()
        .map_err(|e| format!("wmctrl 不可用: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let win = parse_wmctrl(&text)
        .into_iter()
        .find(|w| w.pid == session.emu_pid)
        .ok_or_else(|| "无法定位窗口".to_string())?;
    let status = Command::new("wmctrl")
        .args(["-ia", &win.id])
        .status()
        .map_err(|e| format!("wmctrl 聚焦失败: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("wmctrl 聚焦返回非零".into())
    }
}
```

`src/windows/mod.rs`：

```rust
pub mod wmctrl;
pub use wmctrl::focus_session;
```

- [ ] **Step 4: 运行确认通过**

Run: `cargo test --lib wmctrl`
Expected: parses_lines_with_spaced_titles passed。

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: windows 窗口级聚焦（wmctrl 解析 + focus）"
```

---

### Task 7: egui 面板装配

**Files:**
- Create: `src/app.rs`（覆盖占位）

**Interfaces:**
- Consumes: `scan::{enumerate,Session,Kind,Emulator}`、`actions::close`、`windows::focus_session`
- Produces: `struct App`，`impl eframe::App`

说明：GUI 用真实 `/proc` 手动冒烟，无单测。关闭在后台线程执行避免冻结 UI。

- [ ] **Step 1: 写 src/app.rs 全量实现**

```rust
use crate::scan::{self, Emulator, Kind, Session};
use crate::{actions, windows};
use std::sync::mpsc::{channel, Receiver};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(PartialEq)]
enum Filter { All, Agents, Idle }

pub struct App {
    sessions: Vec<Session>,
    selected: HashSet<i32>, // leader_pid 集合
    search: String,
    filter: Filter,
    status: String,
    closing: Option<Receiver<Vec<(i32, Result<(), String>)>>>,
}

fn hz() -> u64 {
    let v = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if v > 0 { v as u64 } else { 100 }
}

fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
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
    if secs < 60 { format!("{secs}s") }
    else if secs < 3600 { format!("{}m", secs / 60) }
    else { format!("{}h", secs / 3600) }
}

impl App {
    pub fn new() -> Self {
        let mut app = App {
            sessions: Vec::new(),
            selected: HashSet::new(),
            search: String::new(),
            filter: Filter::All,
            status: String::new(),
            closing: None,
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        self.sessions = scan::enumerate(std::path::Path::new("/proc"), hz(), now_unix());
        // 排序：agent 在前、空闲在后，同组按 pts
        self.sessions.sort_by(|a, b| {
            let rank = |k: Kind| match k { Kind::ClaudeCode => 0, Kind::Codex => 1, Kind::OtherProc => 2, Kind::IdleShell => 3 };
            rank(a.kind).cmp(&rank(b.kind)).then(a.pts.cmp(&b.pts))
        });
        // 预选空 shell
        self.selected = self.sessions.iter()
            .filter(|s| s.kind == Kind::IdleShell)
            .map(|s| s.leader_pid)
            .collect();
    }

    fn visible(&self) -> Vec<&Session> {
        let q = self.search.to_lowercase();
        self.sessions.iter().filter(|s| {
            let pass_filter = match self.filter {
                Filter::All => true,
                Filter::Agents => matches!(s.kind, Kind::ClaudeCode | Kind::Codex),
                Filter::Idle => s.kind == Kind::IdleShell,
            };
            let pass_search = q.is_empty()
                || s.cwd.to_string_lossy().to_lowercase().contains(&q)
                || s.cmdline.to_lowercase().contains(&q);
            pass_filter && pass_search
        }).collect()
    }

    fn start_close(&mut self) {
        let pids: Vec<i32> = self.selected.iter().copied().collect();
        if pids.is_empty() { return; }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(actions::close(&pids));
        });
        self.closing = Some(rx);
        self.status = format!("关闭 {} 个会话中…", self.selected.len());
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
                ui.label(format!("{} claude · {} codex · {} 空 shell", counts.0, counts.1, counts.2));
                if ui.button("刷新").clicked() { self.refresh(); }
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
                if ui.add_enabled(!busy && !self.selected.is_empty(),
                    egui::Button::new(egui::RichText::new("关闭选中").color(egui::Color32::WHITE)).fill(egui::Color32::DARK_RED)).clicked() {
                    self.start_close();
                }
                if !self.status.is_empty() { ui.label(&self.status); }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            // 先收集渲染所需数据，避免对 self 的借用冲突
            let rows: Vec<(i32, bool, String, String, String, String, String)> = self.visible().iter().map(|s| (
                s.leader_pid,
                self.selected.contains(&s.leader_pid),
                kind_label(s.kind).to_string(),
                s.pts.clone(),
                s.cwd.to_string_lossy().to_string(),
                emu_label(s.emulator).to_string(),
                fmt_age(s.age_secs),
            )).collect();

            let mut focus_pid: Option<i32> = None;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (pid, mut checked, kind, pts, cwd, emu, age) in rows {
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut checked, "").changed() {
                            if checked { self.selected.insert(pid); } else { self.selected.remove(&pid); }
                        }
                        ui.label(kind);
                        ui.monospace(&pts);
                        ui.label(&cwd);
                        ui.weak(&emu);
                        ui.weak(&age);
                        if ui.small_button("跳转").clicked() { focus_pid = Some(pid); }
                    });
                }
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
```

- [ ] **Step 2: 编译**

Run: `cargo build`
Expected: 通过（修正任何 egui 0.33 API 偏差）。

- [ ] **Step 3: 全量测试**

Run: `cargo test`
Expected: 全部 passed。

- [ ] **Step 4: 手动冒烟（对真实 17+ 会话）**

Run: `cargo run`
验收：列表显示全部 claude 会话与空 shell；搜索目录可过滤；空 shell 默认勾选；"关闭选中"能真正关掉；点"跳转"把对应模拟器窗口提到前台。

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "feat: egui 面板装配（列表/搜索/筛选/预选关闭/跳转）"
```

---

## Self-Review

- **Spec 覆盖**：§4 模块←Task1-7；§5 数据流←Task4+7；§6 界面←Task7；§7 关闭语义←Task5（SIGTERM 改为更正确的 SIGHUP，符合"关闭终端"意图，已在 Global Constraints 注明）；§8 错误处理←Task6 降级 + Task7 status；§9 测试←Task2-6；§12 MVP←全部；kitty 精准聚焦明确归 v0.2。
- **占位扫描**：无 TBD/TODO；每步含完整代码。
- **类型一致**：`Session`/`Kind`/`Emulator` 字段在 Task4 定义，Task6/7 一致引用 `leader_pid`/`emu_pid`/`kind`/`age_secs`/`cwd`；`close`/`focus_session` 签名前后一致。
