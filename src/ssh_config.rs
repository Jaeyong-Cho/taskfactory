//! Finds the hosts that the user's OpenSSH configuration names.

use std::fs;
use std::ops::Range;
use std::path::Path;

/// As deep as `ssh` follows `Include`, which also ends a cycle.
const MAX_DEPTH: usize = 16;

/// The aliases in `~/.ssh/config` and the files it includes, in order. Leaves out patterns, and
/// hosts whose user is `git`, which only serve repositories.
pub fn hosts(home: &Path) -> Vec<String> {
    let directory = home.join(".ssh");
    let mut found = Vec::new();
    read(&directory.join("config"), home, 0, &mut found);
    let mut hosts: Vec<String> = Vec::new();
    for host in found {
        if !host.git && !hosts.contains(&host.alias) {
            hosts.push(host.alias);
        }
    }
    hosts
}

struct Host {
    alias: String,
    git: bool,
}

/// Skips a file that cannot be read: `ssh` itself says so when it matters.
fn read(file: &Path, home: &Path, depth: usize, found: &mut Vec<Host>) {
    let Ok(bytes) = fs::read(file) else {
        return;
    };
    // Those that the current `Host` line names.
    let mut block: Range<usize> = 0..0;
    for line in String::from_utf8_lossy(&bytes).lines() {
        let separator = |c: char| c.is_whitespace() || c == '=';
        let Some((keyword, rest)) = line.trim().split_once(separator) else {
            continue;
        };
        let arguments = arguments(rest.trim_start_matches(separator));
        match keyword.to_ascii_lowercase().as_str() {
            "host" => {
                let start = found.len();
                let aliases = arguments.iter().filter(|a| !a.contains(['*', '?', '!']));
                found.extend(aliases.map(|alias| Host {
                    alias: alias.to_string(),
                    git: false,
                }));
                block = start..found.len();
            }
            "match" => block = 0..0,
            "user" if arguments == ["git"] => {
                for host in &mut found[block.clone()] {
                    host.git = true;
                }
            }
            "include" if depth < MAX_DEPTH => {
                for pattern in arguments {
                    let path = match pattern.strip_prefix("~/") {
                        Some(rest) => home.join(rest),
                        None => home.join(".ssh").join(pattern),
                    };
                    let files = glob::glob(&path.to_string_lossy()).into_iter().flatten();
                    for file in files.flatten() {
                        read(&file, home, depth + 1, found);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The words of a line up to a comment. Quotes hold a word with spaces together.
fn arguments(text: &str) -> Vec<&str> {
    text.split('"')
        .enumerate()
        .flat_map(|(index, part)| match index % 2 {
            0 => part.split_whitespace().collect(),
            _ => vec![part],
        })
        .take_while(|word| !word.starts_with('#'))
        .collect()
}
