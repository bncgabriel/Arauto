//! Status da árvore de trabalho via `git status --porcelain=v2 -z --branch`.

use std::path::Path;

use arauto_core::{AppError, ErrorCode};
use serde::Serialize;
use ts_rs::TS;

use crate::{GitCli, RunOpts};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Untracked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct FileChange {
    pub path: String,
    /// Caminho anterior, em renomeações e cópias.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orig_path: Option<String>,
    /// Mudança no index (área de stage) em relação ao HEAD.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staged: Option<ChangeKind>,
    /// Mudança na árvore de trabalho em relação ao index.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unstaged: Option<ChangeKind>,
    pub conflicted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct WorkingStatus {
    /// Branch atual; ausente com HEAD destacado.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Commit do HEAD; ausente num repositório sem commits.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<FileChange>,
}

fn kind(c: u8) -> Option<ChangeKind> {
    Some(match c {
        b'A' => ChangeKind::Added,
        b'M' => ChangeKind::Modified,
        b'D' => ChangeKind::Deleted,
        b'R' => ChangeKind::Renamed,
        b'C' => ChangeKind::Copied,
        b'T' => ChangeKind::TypeChanged,
        _ => return None, // '.' = sem mudança
    })
}

fn bad(what: &str) -> AppError {
    AppError::new(
        ErrorCode::GitFailed,
        format!("saída inesperada do git status: {what}"),
    )
}

/// Interpreta a saída de `git status --porcelain=v2 -z --branch --untracked-files=all`.
pub fn parse(out: &[u8]) -> Result<WorkingStatus, AppError> {
    let text = String::from_utf8_lossy(out);
    let mut st = WorkingStatus::default();
    let mut entries = text.split('\0').filter(|e| !e.is_empty());
    while let Some(entry) = entries.next() {
        if let Some(header) = entry.strip_prefix("# ") {
            let (key, value) = header.split_once(' ').unwrap_or((header, ""));
            match key {
                "branch.oid" if value != "(initial)" => st.head = Some(value.to_owned()),
                "branch.head" if value != "(detached)" => st.branch = Some(value.to_owned()),
                "branch.upstream" => st.upstream = Some(value.to_owned()),
                "branch.ab" => {
                    let mut parts = value.split(' ');
                    st.ahead = parts
                        .next()
                        .and_then(|a| a.trim_start_matches('+').parse().ok())
                        .unwrap_or(0);
                    st.behind = parts
                        .next()
                        .and_then(|b| b.trim_start_matches('-').parse().ok())
                        .unwrap_or(0);
                }
                _ => {}
            }
            continue;
        }
        let (tag, rest) = entry.split_at(1);
        let rest = rest.strip_prefix(' ').unwrap_or(rest);
        match tag {
            "?" => st.files.push(FileChange {
                path: rest.to_owned(),
                orig_path: None,
                staged: None,
                unstaged: Some(ChangeKind::Untracked),
                conflicted: false,
            }),
            "!" => {}
            "1" | "2" | "u" => {
                // Campos antes do caminho: 1 → 7, 2 → 8, u → 9.
                let skip = match tag {
                    "1" => 7,
                    "2" => 8,
                    _ => 9,
                };
                let mut fields = rest.splitn(skip + 1, ' ');
                let xy = fields.next().ok_or_else(|| bad(entry))?.as_bytes();
                let path = fields.nth(skip - 1).ok_or_else(|| bad(entry))?.to_owned();
                if xy.len() != 2 {
                    return Err(bad(entry));
                }
                let orig_path = if tag == "2" {
                    Some(
                        entries
                            .next()
                            .ok_or_else(|| bad("renomeação sem caminho original"))?
                            .to_owned(),
                    )
                } else {
                    None
                };
                let conflicted = tag == "u";
                st.files.push(FileChange {
                    path,
                    orig_path,
                    staged: if conflicted { None } else { kind(xy[0]) },
                    unstaged: if conflicted { None } else { kind(xy[1]) },
                    conflicted,
                });
            }
            _ => return Err(bad(entry)),
        }
    }
    Ok(st)
}

/// Dos caminhos (relativos à raiz do repositório), os que o git ignora
/// (`.gitignore`, `info/exclude`, `core.excludesFile`). Arquivos rastreados
/// nunca contam como ignorados.
pub async fn ignored(
    git: &GitCli,
    repo: &Path,
    paths: &[String],
) -> Result<std::collections::HashSet<String>, AppError> {
    if paths.is_empty() {
        return Ok(Default::default());
    }
    let mut input = Vec::new();
    for p in paths {
        input.extend_from_slice(p.as_bytes());
        input.push(0);
    }
    let out = git
        .run(
            repo,
            // check-ignore recebe nomes de arquivo, não padrões: `*` é literal.
            &["check-ignore", "--stdin", "-z"],
            RunOpts {
                stdin: Some(&input),
                // 1 = nenhum caminho ignorado.
                ok_codes: &[1],
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(out
        .stdout
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect())
}

pub async fn status(git: &GitCli, repo: &Path) -> Result<WorkingStatus, AppError> {
    let out = git
        .run(
            repo,
            &[
                "status",
                "--porcelain=v2",
                "-z",
                "--branch",
                "--untracked-files=all",
                // Ver `diff::DIFF_FLAGS`: não roda nada dentro dos submódulos.
                "--ignore-submodules=dirty",
            ],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    parse(&out.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_entry_kinds() {
        let out = concat!(
            "# branch.oid 1111111111111111111111111111111111111111\0",
            "# branch.head main\0",
            "# branch.upstream origin/main\0",
            "# branch.ab +2 -1\0",
            "1 M. N... 100644 100644 100644 aaa bbb src/lib.rs\0",
            "1 .D N... 100644 100644 000000 aaa aaa apagado.txt\0",
            "1 AM N... 000000 100644 100644 000 ccc com espaço.txt\0",
            "2 R. N... 100644 100644 100644 aaa aaa R100 novo.rs\0velho.rs\0",
            "u UU N... 100644 100644 100644 100644 a b c conflito.txt\0",
            "? solto.md\0",
            "! ignorado.log\0",
        );
        let st = parse(out.as_bytes()).unwrap();
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!(st.upstream.as_deref(), Some("origin/main"));
        assert_eq!((st.ahead, st.behind), (2, 1));
        assert_eq!(st.files.len(), 6);

        let f = |p: &str| st.files.iter().find(|f| f.path == p).unwrap();
        assert_eq!(
            (f("src/lib.rs").staged, f("src/lib.rs").unstaged),
            (Some(ChangeKind::Modified), None)
        );
        assert_eq!(f("apagado.txt").unstaged, Some(ChangeKind::Deleted));
        assert_eq!(
            (f("com espaço.txt").staged, f("com espaço.txt").unstaged),
            (Some(ChangeKind::Added), Some(ChangeKind::Modified))
        );
        assert_eq!(f("novo.rs").orig_path.as_deref(), Some("velho.rs"));
        assert_eq!(f("novo.rs").staged, Some(ChangeKind::Renamed));
        assert!(f("conflito.txt").conflicted);
        assert_eq!(f("solto.md").unstaged, Some(ChangeKind::Untracked));
    }

    #[test]
    fn initial_and_detached() {
        let st = parse(b"# branch.oid (initial)\0# branch.head main\0").unwrap();
        assert_eq!((st.head, st.branch.as_deref()), (None, Some("main")));
        let st = parse(b"# branch.oid abc\0# branch.head (detached)\0").unwrap();
        assert_eq!((st.head.as_deref(), st.branch), (Some("abc"), None));
    }

    #[tokio::test]
    async fn real_repository() {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path();
        git.write(p, &["init", "-q", "-b", "main"]).await.unwrap();
        std::fs::write(p.join("a.txt"), "1\n").unwrap();
        let st = status(&git, p).await.unwrap();
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!(st.files[0].unstaged, Some(ChangeKind::Untracked));
    }

    #[tokio::test]
    async fn ignored_paths() {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path();
        git.write(p, &["init", "-q"]).await.unwrap();
        std::fs::write(p.join(".gitignore"), "/target\n*.log\n").unwrap();
        std::fs::write(p.join("rastreado.log"), "x\n").unwrap();
        git.write(p, &["add", "-f", "rastreado.log"]).await.unwrap();
        let paths: Vec<String> = [
            "target/debug/arauto",
            "src/main.rs",
            "build.log",
            "rastreado.log",
            "*",
        ]
        .map(String::from)
        .to_vec();
        let got = ignored(&git, p, &paths).await.unwrap();
        let mut got: Vec<_> = got.into_iter().collect();
        got.sort();
        assert_eq!(got, ["build.log", "target/debug/arauto"]);
        assert!(
            ignored(&git, p, &["src/a.rs".into()])
                .await
                .unwrap()
                .is_empty()
        );
    }
}
