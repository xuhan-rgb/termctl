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
        assert_eq!(age_secs(50000, 1700000000, 100, 1700000800), 300);
        assert_eq!(age_secs(50000, 1700000000, 100, 1700000000), 0);
    }
}
