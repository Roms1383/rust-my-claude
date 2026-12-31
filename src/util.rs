//! Shared formatting utilities.

use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

/// Format a millisecond duration as e.g. "3m20s" or "45s".
pub fn fmt_duration(ms: u64) -> String {
    let s = ms / 1000;
    let m = s / 60;
    if m > 0 {
        format!("{m}m{:02}s", s % 60)
    } else {
        format!("{s}s")
    }
}

/// Format a Unix-epoch reset point as a countdown: "1h30m", "45m", "now".
pub fn fmt_countdown(resets_at: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if resets_at <= now {
        return "now".into();
    }
    let d = resets_at - now;
    let h = d / 3600;
    let m = (d % 3600) / 60;
    if h > 0 {
        format!("{h}h{m:02}m")
    } else {
        format!("{m}m")
    }
}

/// The user's home directory.
///
/// `$HOME` wins when set, exactly as before, so existing setups keep resolving
/// the same paths. Otherwise ask the OS, which is what makes this work from
/// cmd / PowerShell on Windows where `HOME` is normally unset.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(std::env::home_dir)
}

/// Trimmed stdout of a finished command, if it succeeded and printed anything.
fn stdout_text(output: std::io::Result<Output>) -> Option<String> {
    output
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Format an epoch-seconds reset point as a local calendar date, e.g. "Jun 19".
/// Shells out to `date` so the local timezone is respected; falls back to the
/// countdown form if `date` is unavailable or fails.
pub fn fmt_date(resets_at: u64) -> String {
    let date = stdout_text(
        Command::new("date")
            .args(["-d", &format!("@{resets_at}"), "+%b %-d"])
            .output(),
    );
    // Windows only has `date` when Git's tools are on PATH. When it is missing,
    // ask .NET through PowerShell, with English month names to match `date`.
    #[cfg(windows)]
    let date = date.or_else(|| {
        stdout_text(
            Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!(
                        "[DateTimeOffset]::FromUnixTimeSeconds({resets_at}).ToLocalTime()\
                         .ToString('MMM d',[cultureinfo]::InvariantCulture)"
                    ),
                ])
                .output(),
        )
    });
    date.unwrap_or_else(|| fmt_countdown(resets_at))
}

/// Path separators `short_dir` splits on. Backslash only counts on Windows:
/// elsewhere it is an ordinary character in a file name.
const SEPARATORS: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };

/// Shorten a directory path: replace home with `~`, keep at most the last 2
/// path segments (e.g. `~/projects/foo/bar` → `foo/bar`, and on Windows
/// `C:\Users\me\a\b` → `a\b`).
pub fn short_dir(path: &str) -> String {
    let home = home_dir().map(|p| p.display().to_string()).unwrap_or_default();
    short_dir_in(path, &home)
}

fn short_dir_in(path: &str, home: &str) -> String {
    let p = if !home.is_empty() && path.starts_with(home) {
        path.replacen(home, "~", 1)
    } else {
        path.to_string()
    };
    let trimmed = p.trim_end_matches(SEPARATORS);
    let parts: Vec<&str> = trimmed.split(SEPARATORS).collect();
    let n = parts.len();
    if n <= 2 {
        p
    } else {
        // Slice rather than re-join, so the path keeps its own separator.
        let keep = parts[n - 2].len() + 1 + parts[n - 1].len();
        trimmed[trimmed.len() - keep..].to_string()
    }
}

/// Minimal `{name}` / `{name:.Nf}` template renderer.
///
/// Substitutes tokens of the form `{key}` (display) or `{key:.Nf}` (float
/// with N decimal places) from `vars`. Unknown tokens are left verbatim.
pub fn render_format(template: &str, vars: &std::collections::HashMap<&str, FormatValue>) -> String {
    let mut out = String::with_capacity(template.len() * 2);
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '{' {
            out.push(c);
            continue;
        }
        // Collect up to the matching `}`.
        let mut tok = String::new();
        let mut closed = false;
        for ch in chars.by_ref() {
            if ch == '}' {
                closed = true;
                break;
            }
            tok.push(ch);
        }
        if !closed {
            // No closing brace — output literally.
            out.push('{');
            out.push_str(&tok);
            continue;
        }
        // Parse key and optional :.Nf suffix.
        if let Some(dot_pos) = tok.find(":.") {
            let key = &tok[..dot_pos];
            let fmt_spec = &tok[dot_pos + 2..]; // e.g. "0f" or "4f"
            if let Some(fv) = vars.get(key) {
                let precision: usize = fmt_spec
                    .trim_end_matches('f')
                    .parse()
                    .unwrap_or(2);
                out.push_str(&fv.fmt_float(precision));
            } else {
                out.push('{');
                out.push_str(&tok);
                out.push('}');
            }
        } else {
            let key = &tok;
            if let Some(fv) = vars.get(key.as_str()) {
                out.push_str(&fv.to_string());
            } else {
                out.push('{');
                out.push_str(key);
                out.push('}');
            }
        }
    }
    out
}

/// A format variable value (string or float).
pub enum FormatValue {
    Str(String),
    Float(f64),
}

impl FormatValue {
    pub fn fmt_float(&self, precision: usize) -> String {
        match self {
            FormatValue::Float(f) => format!("{:.prec$}", f, prec = precision),
            FormatValue::Str(s) => s.clone(),
        }
    }
}

impl std::fmt::Display for FormatValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FormatValue::Str(s) => write!(f, "{s}"),
            FormatValue::Float(v) => write!(f, "{v}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::short_dir_in;

    #[test]
    fn shortens_unix_style_paths() {
        assert_eq!(short_dir_in("/home/me/projects/foo/bar", "/home/me"), "foo/bar");
        assert_eq!(short_dir_in("/home/me/projects/foo/bar/", "/home/me"), "foo/bar");
        assert_eq!(short_dir_in("/home/me/foo", "/home/me"), "~/foo");
        assert_eq!(short_dir_in("/home/me", "/home/me"), "~");
        assert_eq!(short_dir_in("/opt/a/b/c", ""), "b/c");
    }

    #[cfg(windows)]
    #[test]
    fn shortens_windows_paths() {
        assert_eq!(short_dir_in(r"C:\Users\me\dev\foo\bar", r"C:\Users\me"), r"foo\bar");
        assert_eq!(short_dir_in(r"C:\Users\me\foo", r"C:\Users\me"), r"~\foo");
        assert_eq!(short_dir_in("C:/Users/me/dev/foo/bar", r"C:\Users\me"), "foo/bar");
    }

    #[cfg(not(windows))]
    #[test]
    fn backslash_is_not_a_separator_off_windows() {
        assert_eq!(short_dir_in(r"/srv/a\b/c/d", ""), "c/d");
        assert_eq!(short_dir_in(r"/srv/x/a\b", ""), r"x/a\b");
    }
}
