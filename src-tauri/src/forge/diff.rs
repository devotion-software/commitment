//! Parse raw unified-diff text (as returned by forge PR-diff endpoints) into
//! the same `FileDiff` DTOs the local diff viewer already renders.

use crate::git::dto::{DiffHunk, DiffLine, DiffLineKind, FileDiff, FileStatus};

/// Parse a hunk header `@@ -oldStart,oldLines +newStart,newLines @@ ...`.
fn parse_hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let inner = line.strip_prefix("@@ ")?;
    let end = inner.find(" @@")?;
    let ranges = &inner[..end];
    let mut parts = ranges.split(' ');
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let (os, ol) = parse_range(old);
    let (ns, nl) = parse_range(new);
    Some((os, ol, ns, nl))
}

fn parse_range(s: &str) -> (u32, u32) {
    let mut it = s.split(',');
    let start = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let count = it.next().and_then(|v| v.parse().ok()).unwrap_or(1);
    (start, count)
}

/// Parse the hunk bodies of a diff (everything from the first `@@`), tracking
/// per-line old/new line numbers.
pub fn parse_hunks(body: &str) -> Vec<DiffHunk> {
    let mut hunks: Vec<DiffHunk> = Vec::new();
    let mut old_no = 0u32;
    let mut new_no = 0u32;

    for line in body.split('\n') {
        if line.starts_with("@@") {
            if let Some((os, ol, ns, nl)) = parse_hunk_header(line) {
                old_no = os;
                new_no = ns;
                hunks.push(DiffHunk {
                    header: line.to_string(),
                    old_start: os,
                    old_lines: ol,
                    new_start: ns,
                    new_lines: nl,
                    lines: Vec::new(),
                });
            }
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            continue; // preamble before the first hunk
        };
        if line.starts_with('\\') {
            continue; // "\ No newline at end of file"
        }
        let (kind, content) = match line.as_bytes().first() {
            Some(b'+') => (DiffLineKind::Addition, &line[1..]),
            Some(b'-') => (DiffLineKind::Deletion, &line[1..]),
            Some(b' ') => (DiffLineKind::Context, &line[1..]),
            _ => (DiffLineKind::Context, line),
        };
        let (old_lineno, new_lineno) = match kind {
            DiffLineKind::Addition => {
                let n = new_no;
                new_no += 1;
                (None, Some(n))
            }
            DiffLineKind::Deletion => {
                let o = old_no;
                old_no += 1;
                (Some(o), None)
            }
            DiffLineKind::Context => {
                let o = old_no;
                let n = new_no;
                old_no += 1;
                new_no += 1;
                (Some(o), Some(n))
            }
        };
        hunk.lines.push(DiffLine {
            kind,
            old_lineno,
            new_lineno,
            content: content.to_string(),
            staged: false,
        });
    }
    hunks
}

/// Build a `FileDiff` from known paths/status and a hunk-only diff body
/// (GitLab returns per-file diff strings this way).
pub fn file_diff_from_parts(
    old_path: &str,
    new_path: &str,
    status: FileStatus,
    body: &str,
) -> FileDiff {
    let binary = body.is_empty() || body.contains("Binary files");
    FileDiff {
        path: new_path.to_string(),
        old_path: if old_path == new_path || old_path.is_empty() {
            None
        } else {
            Some(old_path.to_string())
        },
        status,
        binary,
        old_oid: None,
        new_oid: None,
        hunks: if binary {
            Vec::new()
        } else {
            parse_hunks(body)
        },
    }
}

/// Parse a full multi-file unified diff (GitHub / Bitbucket raw diff).
pub fn parse_unified_diff(text: &str) -> Vec<FileDiff> {
    let mut files = Vec::new();
    let mut lines = text.split('\n').peekable();
    // Accumulate blocks that start at each "diff --git" line.
    let mut block: Vec<&str> = Vec::new();

    let flush = |block: &[&str], files: &mut Vec<FileDiff>| {
        if block.is_empty() {
            return;
        }
        if let Some(fd) = parse_file_block(block) {
            files.push(fd);
        }
    };

    while let Some(line) = lines.next() {
        if line.starts_with("diff --git ") {
            flush(&block, &mut files);
            block = vec![line];
        } else {
            block.push(line);
        }
        // Peek not needed; loop handles the final flush after.
        let _ = lines.peek();
    }
    flush(&block, &mut files);
    files
}

/// Parse a single `diff --git` file block.
fn parse_file_block(block: &[&str]) -> Option<FileDiff> {
    let header = block.first()?;
    if !header.starts_with("diff --git ") {
        return None;
    }
    let mut old_path = String::new();
    let mut new_path = String::new();
    let mut status = FileStatus::Modified;
    let mut binary = false;
    let mut body_start = block.len();

    for (i, line) in block.iter().enumerate() {
        if line.starts_with("new file mode") {
            status = FileStatus::New;
        } else if line.starts_with("deleted file mode") {
            status = FileStatus::Deleted;
        } else if line.starts_with("rename from") || line.starts_with("rename to") {
            status = FileStatus::Renamed;
        } else if line.starts_with("Binary files") || line.contains("GIT binary patch") {
            binary = true;
        } else if let Some(p) = line.strip_prefix("--- ") {
            old_path = normalise_path(p);
        } else if let Some(p) = line.strip_prefix("+++ ") {
            new_path = normalise_path(p);
        } else if line.starts_with("@@") {
            body_start = i;
            break;
        }
    }

    // Fall back to the "diff --git a/… b/…" header for paths.
    if old_path.is_empty() || new_path.is_empty() {
        if let Some((a, b)) = parse_git_header_paths(header) {
            if old_path.is_empty() {
                old_path = a;
            }
            if new_path.is_empty() {
                new_path = b;
            }
        }
    }

    let path = if !new_path.is_empty() && new_path != "/dev/null" {
        new_path.clone()
    } else {
        old_path.clone()
    };

    let hunks = if binary || body_start >= block.len() {
        Vec::new()
    } else {
        parse_hunks(&block[body_start..].join("\n"))
    };

    Some(FileDiff {
        path,
        old_path: if old_path == new_path || old_path.is_empty() || old_path == "/dev/null" {
            None
        } else {
            Some(old_path)
        },
        status,
        binary,
        hunks,
        old_oid: None,
        new_oid: None,
    })
}

/// Strip the `a/` or `b/` prefix (and handle `/dev/null`) from a diff path.
fn normalise_path(p: &str) -> String {
    let p = p.trim();
    if p == "/dev/null" {
        return p.to_string();
    }
    p.strip_prefix("a/")
        .or_else(|| p.strip_prefix("b/"))
        .unwrap_or(p)
        .to_string()
}

/// Extract a/b paths from a `diff --git a/x b/y` header.
fn parse_git_header_paths(header: &str) -> Option<(String, String)> {
    let rest = header.strip_prefix("diff --git ")?;
    // Paths may contain spaces; the common case does not — split on " b/".
    let idx = rest.find(" b/")?;
    let a = rest[..idx].trim_start_matches("a/").to_string();
    let b = rest[idx + 3..].to_string();
    Some((a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "diff --git a/src/main.rs b/src/main.rs
index 111..222 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,3 +1,4 @@
 fn main() {
-    println!(\"old\");
+    println!(\"new\");
+    // added
 }
";

    #[test]
    fn parses_single_file() {
        let files = parse_unified_diff(SAMPLE);
        assert_eq!(files.len(), 1);
        let f = &files[0];
        assert_eq!(f.path, "src/main.rs");
        assert_eq!(f.status, FileStatus::Modified);
        assert!(!f.binary);
        assert_eq!(f.hunks.len(), 1);
    }

    #[test]
    fn tracks_line_numbers_and_kinds() {
        let files = parse_unified_diff(SAMPLE);
        let hunk = &files[0].hunks[0];
        let adds = hunk
            .lines
            .iter()
            .filter(|l| l.kind == DiffLineKind::Addition)
            .count();
        let dels = hunk
            .lines
            .iter()
            .filter(|l| l.kind == DiffLineKind::Deletion)
            .count();
        assert_eq!(adds, 2);
        assert_eq!(dels, 1);
        // First context line is line 1 on both sides.
        let first = &hunk.lines[0];
        assert_eq!(first.old_lineno, Some(1));
        assert_eq!(first.new_lineno, Some(1));
    }

    #[test]
    fn parses_new_file() {
        let diff = "diff --git a/new.txt b/new.txt
new file mode 100644
index 000..111
--- /dev/null
+++ b/new.txt
@@ -0,0 +1,2 @@
+hello
+world
";
        let files = parse_unified_diff(diff);
        assert_eq!(files[0].status, FileStatus::New);
        assert_eq!(files[0].path, "new.txt");
        assert!(files[0].old_path.is_none());
    }

    #[test]
    fn parses_deleted_file() {
        let diff = "diff --git a/gone.txt b/gone.txt
deleted file mode 100644
index 111..000
--- a/gone.txt
+++ /dev/null
@@ -1,1 +0,0 @@
-bye
";
        let files = parse_unified_diff(diff);
        assert_eq!(files[0].status, FileStatus::Deleted);
        assert_eq!(files[0].path, "gone.txt");
    }

    #[test]
    fn detects_binary() {
        let diff = "diff --git a/img.png b/img.png
index 111..222 100644
Binary files a/img.png and b/img.png differ
";
        let files = parse_unified_diff(diff);
        assert!(files[0].binary);
        assert!(files[0].hunks.is_empty());
    }

    #[test]
    fn parses_multiple_files() {
        let two = format!(
            "{SAMPLE}{}",
            "diff --git a/b.txt b/b.txt
--- a/b.txt
+++ b/b.txt
@@ -1 +1 @@
-x
+y
"
        );
        let files = parse_unified_diff(&two);
        assert_eq!(files.len(), 2);
        assert_eq!(files[1].path, "b.txt");
    }

    #[test]
    fn file_diff_from_parts_gitlab_style() {
        let body = "@@ -1,2 +1,2 @@\n a\n-b\n+c\n";
        let fd = file_diff_from_parts("f.txt", "f.txt", FileStatus::Modified, body);
        assert_eq!(fd.path, "f.txt");
        assert_eq!(fd.hunks.len(), 1);
        let adds = fd.hunks[0]
            .lines
            .iter()
            .filter(|l| l.kind == DiffLineKind::Addition)
            .count();
        assert_eq!(adds, 1);
    }

    #[test]
    fn empty_body_is_binary() {
        let fd = file_diff_from_parts("f", "f", FileStatus::Modified, "");
        assert!(fd.binary);
    }
}
