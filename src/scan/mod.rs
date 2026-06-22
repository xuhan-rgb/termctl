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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::tempdir;

    fn write_proc(root: &Path, pid: i32, stat: &str, cmd: &str, cwd: Option<&str>) {
        let d = root.join(pid.to_string());
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("stat"), stat).unwrap();
        let cmdline: Vec<u8> = cmd.bytes().chain(std::iter::once(0)).collect();
        fs::write(d.join("cmdline"), cmdline).unwrap();
        if let Some(c) = cwd {
            symlink(c, d.join("cwd")).unwrap();
        }
    }

    #[test]
    fn enumerates_claude_and_idle_sessions() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("stat"), "btime 1700000000\n").unwrap();
        write_proc(root, 100, "100 (kitty) S 1 100 100 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 10000 0 0", "kitty", None);
        write_proc(root, 200, "200 (bash) S 100 200 200 34820 300 0 0 0 0 0 0 0 0 0 20 0 1 0 50000 0 0", "bash", Some("/home/me/proj"));
        write_proc(root, 300, "300 (claude) S 200 300 200 34820 300 0 0 0 0 0 0 0 0 0 20 0 1 0 51000 0 0", "claude --resume x", Some("/home/me/proj"));
        write_proc(root, 400, "400 (bash) S 100 400 400 34821 400 0 0 0 0 0 0 0 0 0 20 0 1 0 60000 0 0", "bash", Some("/tmp"));

        let mut s = enumerate(root, 100, 1700000800);
        s.sort_by(|a, b| a.pts.cmp(&b.pts));
        assert_eq!(s.len(), 2);

        let c = s.iter().find(|x| x.pts == "pts/4").unwrap();
        assert_eq!(c.kind, Kind::ClaudeCode);
        assert_eq!(c.leader_pid, 200);
        assert_eq!(c.fg_pid, 300);
        assert_eq!(c.cwd, PathBuf::from("/home/me/proj"));
        assert_eq!(c.emulator, Emulator::Kitty);
        assert_eq!(c.emu_pid, 100);
        assert_eq!(c.age_secs, 300);

        let idle = s.iter().find(|x| x.pts == "pts/5").unwrap();
        assert_eq!(idle.kind, Kind::IdleShell);
        assert_eq!(idle.leader_pid, 400);
    }
}
