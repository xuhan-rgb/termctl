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
    let claude = fg_comm == "claude" || fg_cmdline.contains("/claude") || first == "claude";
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
