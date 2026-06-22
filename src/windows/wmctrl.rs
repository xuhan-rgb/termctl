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
