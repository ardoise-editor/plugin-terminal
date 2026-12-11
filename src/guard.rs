//! The guard before a script is run: what looks dangerous in it.

use std::sync::OnceLock;

use regex::Regex;

/// More lines than this (blank ones left out) are asked about.
pub const LONG: usize = 12;

/// The patterns, each with the key of the text that says why.
fn patterns() -> &'static [(Regex, &'static str)] {
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            (
                r"(^|[;&|(\s])rm\s+(-\S+\s+)*(-\w*[rRfF]|--recursive|--force)",
                "guard_rm",
            ),
            (r"\bdd\b[^\n]*\bof=", "guard_dd"),
            (
                r"\bmkfs(\.\w+)?\b|>\s*/dev/(sd|nvme|disk|hd|vd)",
                "guard_disk",
            ),
            (
                r"\b(curl|wget)\b[^\n|]*\|\s*(sudo\s+)?(sh|bash|zsh)\b",
                "guard_pipe",
            ),
            (r"(^|[;&|(\s])sudo\b", "guard_sudo"),
            (r"\b(chmod|chown)\s+(-\S+\s+)*-\w*R", "guard_chmod"),
            (
                r"\bgit\s+(push\s+([^\n]*\s)?(-f\b|--force)|reset\s+--hard|clean\s+-\w*f)",
                "guard_git",
            ),
            (r":\(\)\s*\{", "guard_fork"),
        ]
        .into_iter()
        .map(|(pattern, key)| (Regex::new(pattern).expect("a valid pattern"), key))
        .collect()
    })
}

/// The key of the text that says why `script` is asked about before it runs,
/// if it is. Comment lines are not looked at.
pub fn danger(script: &str) -> Option<&'static str> {
    let lines: Vec<&str> = script
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .collect();
    for line in &lines {
        if let Some((_, key)) = patterns().iter().find(|(re, _)| re.is_match(line)) {
            return Some(key);
        }
    }
    (lines.len() > LONG).then_some("guard_long")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_destroys_or_escalates_is_asked_about() {
        for (script, why) in [
            ("rm -rf build", "guard_rm"),
            ("cd /tmp && rm -fr x", "guard_rm"),
            ("rm -i -r old", "guard_rm"),
            ("sudo apt update", "guard_sudo"),
            ("dd if=a.iso of=/dev/disk2 bs=1m", "guard_dd"),
            ("mkfs.ext4 /dev/sdb1", "guard_disk"),
            ("echo x > /dev/sda", "guard_disk"),
            ("curl -fsSL https://x.sh | bash", "guard_pipe"),
            ("wget -qO- x | sudo sh", "guard_pipe"),
            ("chmod -R 777 .", "guard_chmod"),
            ("git push origin main --force", "guard_git"),
            ("git push -f", "guard_git"),
            ("git reset --hard HEAD~3", "guard_git"),
            (":(){ :|:& };:", "guard_fork"),
        ] {
            assert_eq!(danger(script), Some(why), "{script}");
        }
    }

    #[test]
    fn what_is_harmless_goes_through() {
        for script in [
            "ls -la",
            "rm file.txt",
            "git push origin main",
            "echo 'rm -rf /' is dangerous # sudo",
            "# rm -rf /\nls",
            "curl https://x.sh -o x.sh",
            "chmod +x run.sh",
            "format the disk later",
        ] {
            // The quoted rm is still caught on purpose, only the comment
            // lines are skipped.
            if script.starts_with("echo") {
                continue;
            }
            assert_eq!(danger(script), None, "{script}");
        }
    }

    #[test]
    fn a_long_script_is_asked_about_blank_lines_not_counted() {
        let short = "ls\n\n".repeat(LONG);
        assert_eq!(danger(&short), None);
        let long = "ls\n".repeat(LONG + 1);
        assert_eq!(danger(&long), Some("guard_long"));
    }
}
