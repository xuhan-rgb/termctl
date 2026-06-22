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
        let Ok(pid) = toks[2].parse::<i32>() else {
            continue;
        };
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

/// 一个模拟器进程常拥有多个窗口（terminator 可达数十个）。同 emu_pid 的窗口里，
/// 按会话 cwd 匹配窗口标题（shell 窗口标题形如 `user@host: <cwd>`，home 显示为 `~`）。
/// 优先后缀精确匹配，其次包含；匹配不到返回 None（调用方退回首窗）。
pub fn match_window_by_cwd<'a>(
    wins: &'a [WmctrlWin],
    cwd: &str,
    home: &str,
) -> Option<&'a WmctrlWin> {
    if cwd.len() < 2 {
        return None;
    }
    let tilde = if !home.is_empty() && cwd.starts_with(home) {
        cwd.replacen(home, "~", 1)
    } else {
        cwd.to_string()
    };
    wins.iter()
        .find(|w| w.title.ends_with(cwd) || w.title.ends_with(&tilde))
        .or_else(|| {
            wins.iter()
                .find(|w| w.title.contains(cwd) || w.title.contains(&tilde))
        })
}

pub fn focus_session(session: &Session) -> Result<(), String> {
    if session.emu_pid == 0 {
        return Err("容器/未知会话，无法定位窗口".into());
    }
    let out = Command::new("wmctrl")
        .arg("-lp")
        .output()
        .map_err(|e| format!("wmctrl 不可用: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let wins: Vec<WmctrlWin> = parse_wmctrl(&text)
        .into_iter()
        .filter(|w| w.pid == session.emu_pid)
        .collect();
    if wins.is_empty() {
        return Err("无法定位窗口".into());
    }
    // 多窗口时按 cwd 匹配标题选对窗口；单窗口或匹配失败则用第一个
    let target = if wins.len() == 1 {
        &wins[0]
    } else {
        let home = std::env::var("HOME").unwrap_or_default();
        let cwd = session.cwd.to_string_lossy();
        match_window_by_cwd(&wins, &cwd, &home).unwrap_or(&wins[0])
    };
    let status = Command::new("wmctrl")
        .args(["-ia", &target.id])
        .status()
        .map_err(|e| format!("wmctrl 聚焦失败: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("wmctrl 聚焦返回非零".into())
    }
}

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

    fn win(id: &str, title: &str) -> WmctrlWin {
        WmctrlWin {
            id: id.into(),
            pid: 5622,
            title: title.into(),
        }
    }

    #[test]
    fn matches_window_by_full_cwd() {
        let wins = vec![
            win("0x01", "✳ Claude Code"),
            win("0x02", "qwer@host: /mnt/data/01-Projects/jszr_perception_uwb"),
            win("0x03", "qwer@host: /mnt/data"),
        ];
        let m = match_window_by_cwd(&wins, "/mnt/data/01-Projects/jszr_perception_uwb", "/home/qwer");
        assert_eq!(m.unwrap().id, "0x02");
    }

    #[test]
    fn matches_home_via_tilde() {
        let wins = vec![win("0x01", "✳ task"), win("0x02", "qwer@host: ~/xg-bag/bag")];
        let m = match_window_by_cwd(&wins, "/home/qwer/xg-bag/bag", "/home/qwer");
        assert_eq!(m.unwrap().id, "0x02");
    }

    #[test]
    fn no_match_for_claude_title_returns_none() {
        let wins = vec![win("0x01", "✳ 优化时间点切换响应速度"), win("0x02", "✳ Claude Code")];
        assert!(match_window_by_cwd(&wins, "/mnt/data/foo", "/home/qwer").is_none());
    }
}
