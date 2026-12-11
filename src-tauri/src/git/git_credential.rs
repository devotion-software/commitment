//! Ask the installed `git` for a saved HTTPS credential (`git credential fill`).
//!
//! libgit2 can run credential helpers itself, but only those named in the git
//! config files *it* reads, which aren't always the ones the user's `git`
//! reads — Homebrew's git, for one, sets `credential.helper osxkeychain` in
//! /opt/homebrew/etc/gitconfig. Asking `git` itself finds whatever the user's
//! terminal git would.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long a helper may take (one that asks in a window waits for the user).
const TIMEOUT: Duration = Duration::from_secs(120);

/// The `git` to ask: Homebrew's or a local install first (what a terminal
/// usually runs), then whatever is on PATH, then the system one — but only
/// when the developer tools are installed, as /usr/bin/git otherwise offers
/// to install them instead of running.
pub(crate) fn git_binary() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> =
        vec!["/opt/homebrew/bin/git".into(), "/usr/local/bin/git".into()];
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|d| d.join("git")));
    }
    let tools_installed = Path::new("/Library/Developer/CommandLineTools/usr/bin/git").exists()
        || Path::new("/Applications/Xcode.app").exists();
    candidates.into_iter().find(|p| {
        p.is_file()
            && (cfg!(not(target_os = "macos")) || p != Path::new("/usr/bin/git") || tools_installed)
    })
}

/// Parse `git credential fill` output into (username, password).
fn parse(output: &str) -> Option<(String, String)> {
    let mut user = None;
    let mut pass = None;
    for line in output.lines() {
        if let Some(v) = line.strip_prefix("username=") {
            user = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("password=") {
            pass = Some(v.to_string());
        }
    }
    Some((user?, pass.filter(|p| !p.is_empty())?))
}

/// The credential git has saved for `url`, if any. Never prompts in a
/// terminal; a helper that shows its own window may.
pub fn fill(url: &str) -> Option<(String, String)> {
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains('\n') {
        return None;
    }
    let mut child = Command::new(git_binary()?)
        .args(["credential", "fill"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_ASKPASS")
        .env_remove("SSH_ASKPASS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child
        .stdin
        .take()?
        .write_all(format!("url={url}\n\n").as_bytes())
        .ok()?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < TIMEOUT => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    parse(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_filled_credential() {
        let out = "protocol=https\nhost=gitlab.example.com\nusername=me\npassword=s3cret\n";
        assert_eq!(parse(out), Some(("me".into(), "s3cret".into())));
        assert_eq!(parse("protocol=https\nhost=x\nusername=me\n"), None);
        assert_eq!(parse("username=me\npassword=\n"), None);
    }

    #[test]
    fn only_asks_about_http_urls() {
        assert_eq!(fill("git@github.com:me/r.git"), None);
        assert_eq!(fill("file:///tmp/r"), None);
    }

    #[test]
    fn refuses_urls_that_could_inject_extra_credential_lines() {
        // A newline would let the URL add its own `host=` / `username=`
        // lines to what git reads; it's refused before git is run.
        assert_eq!(
            fill("https://good.example.com\nhost=evil.example.com"),
            None
        );
        assert_eq!(fill("http://x\n"), None);
        assert_eq!(fill("ssh://git@github.com/me/r.git"), None);
        assert_eq!(fill(""), None);
    }

    #[test]
    fn parse_takes_the_last_value_and_keeps_equals_signs() {
        let out = "username=old\npassword=p1\nusername=new\npassword=a=b=c\n";
        assert_eq!(parse(out), Some(("new".into(), "a=b=c".into())));
    }

    #[test]
    fn parse_needs_both_keys_at_the_start_of_a_line() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("password=only\n"), None);
        // Lines that merely contain the keys don't count.
        assert_eq!(parse("xusername=me\nxpassword=p\n"), None);
        // An empty username is still a username (some helpers use tokens).
        assert_eq!(
            parse("username=\npassword=tok\n"),
            Some((String::new(), "tok".into()))
        );
        // No trailing newline.
        assert_eq!(
            parse("username=u\npassword=p"),
            Some(("u".into(), "p".into()))
        );
    }

    #[test]
    fn git_binary_is_an_existing_git_file() {
        // Only looks at the filesystem; nothing is run.
        if let Some(p) = git_binary() {
            assert!(p.is_file());
            assert_eq!(p.file_name().and_then(|n| n.to_str()), Some("git"));
        }
    }
}
