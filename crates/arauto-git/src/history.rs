//! Histórico de um arquivo (seguindo renomeações) e autoria linha a linha
//! (`git blame`).

use std::path::Path;

use arauto_core::{AppError, ErrorCode};
use serde::Serialize;
use ts_rs::TS;

use crate::GitCli;

/// Commit que mexeu no arquivo, com o nome que o arquivo tinha nele.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct FileCommit {
    pub sha: String,
    pub summary: String,
    pub author: String,
    pub email: String,
    /// Segundos desde a época Unix.
    #[ts(type = "number")]
    pub time: i64,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct BlameCommit {
    pub sha: String,
    pub summary: String,
    pub author: String,
    #[ts(type = "number")]
    pub time: i64,
    /// Linhas ainda não commitadas (só na autoria da árvore de trabalho).
    pub uncommitted: bool,
}

/// Linhas seguidas que vieram do mesmo commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct BlameHunk {
    /// Índice em `Blame::commits`.
    pub commit: u32,
    /// Primeira linha (a partir de 1).
    pub start: u32,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Blame {
    pub commits: Vec<BlameCommit>,
    pub hunks: Vec<BlameHunk>,
    /// Arquivo cortado em `MAX_BLAME_LINES`.
    pub truncated: bool,
}

const MAX_HISTORY: u32 = 2000;
const MAX_BLAME_LINES: usize = 20_000;

fn invalid(msg: &str) -> AppError {
    AppError::new(ErrorCode::Internal, msg)
}

fn check_path(path: &str) -> Result<&str, AppError> {
    if path.is_empty() || path.contains('\0') {
        return Err(invalid("caminho inválido"));
    }
    Ok(path)
}

fn check_rev(rev: &str) -> Result<&str, AppError> {
    if rev.is_empty() || !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid("id de commit inválido"));
    }
    Ok(rev)
}

/// Commits que alteraram `path`, do mais novo ao mais antigo, seguindo
/// renomeações.
pub async fn file_history(
    git: &GitCli,
    repo: &Path,
    path: &str,
    limit: u32,
) -> Result<Vec<FileCommit>, AppError> {
    let max = format!("--max-count={}", limit.clamp(1, MAX_HISTORY));
    let out = git
        .read(
            repo,
            &[
                "-c",
                "core.quotePath=false",
                "log",
                "--follow",
                "-z",
                "--name-only",
                "--format=%H%x1f%s%x1f%an%x1f%ae%x1f%at",
                &max,
                "--",
                check_path(path)?,
            ],
        )
        .await?
        .stdout_str();
    Ok(parse_history(&out, path))
}

/// Saída de `log -z --name-only`: cabeçalho, NUL, `\n` + nome, NUL. Merges
/// podem vir sem nome; ficam com o nome do commit mais novo seguinte.
fn parse_history(out: &str, path: &str) -> Vec<FileCommit> {
    let mut commits: Vec<FileCommit> = Vec::new();
    let mut named = true;
    for token in out.split('\0') {
        if let Some(name) = token.strip_prefix('\n') {
            if let Some(last) = commits.last_mut().filter(|_| !named) {
                last.path = name.to_owned();
                named = true;
            }
            continue;
        }
        let mut f = token.split('\x1f');
        let (Some(sha), Some(summary), Some(author), Some(email), Some(time)) =
            (f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let current = commits.last().map_or(path, |c| c.path.as_str()).to_owned();
        commits.push(FileCommit {
            sha: sha.to_owned(),
            summary: summary.to_owned(),
            author: author.to_owned(),
            email: email.to_owned(),
            time: time.trim().parse().unwrap_or(0),
            path: current,
        });
        named = false;
    }
    commits
}

/// Autoria de cada linha de `path` em `rev`, ou na árvore de trabalho sem `rev`.
pub async fn blame(
    git: &GitCli,
    repo: &Path,
    path: &str,
    rev: Option<&str>,
) -> Result<Blame, AppError> {
    let mut args = vec!["blame", "--porcelain"];
    if let Some(rev) = rev {
        args.push(check_rev(rev)?);
    }
    args.extend(["--", check_path(path)?]);
    let out = git.read(repo, &args).await?;
    Ok(parse_blame(&String::from_utf8_lossy(&out.stdout)))
}

fn parse_blame(out: &str) -> Blame {
    let mut commits: Vec<BlameCommit> = Vec::new();
    let mut hunks: Vec<BlameHunk> = Vec::new();
    let mut current: Option<(usize, u32)> = None;
    let mut total = 0;
    let mut truncated = false;
    for line in out.lines() {
        if let Some(text) = line.strip_prefix('\t') {
            let Some((idx, number)) = current.take() else {
                continue;
            };
            if total == MAX_BLAME_LINES {
                truncated = true;
                break;
            }
            total += 1;
            match hunks.last_mut() {
                Some(h) if h.commit as usize == idx && h.start + h.lines.len() as u32 == number => {
                    h.lines.push(text.to_owned());
                }
                _ => hunks.push(BlameHunk {
                    commit: idx as u32,
                    start: number,
                    lines: vec![text.to_owned()],
                }),
            }
            continue;
        }
        let mut words = line.split(' ');
        let first = words.next().unwrap_or_default();
        if first.len() >= 40 && first.bytes().all(|b| b.is_ascii_hexdigit()) {
            let number = words.nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
            let idx = commits
                .iter()
                .position(|c| c.sha == first)
                .unwrap_or_else(|| {
                    commits.push(BlameCommit {
                        sha: first.to_owned(),
                        summary: String::new(),
                        author: String::new(),
                        time: 0,
                        uncommitted: first.bytes().all(|b| b == b'0'),
                    });
                    commits.len() - 1
                });
            current = Some((idx, number));
            continue;
        }
        let Some((idx, _)) = current else { continue };
        let c = &mut commits[idx];
        let value = line.split_once(' ').map_or("", |(_, v)| v);
        match first {
            "author" => c.author = value.to_owned(),
            "author-time" => c.time = value.parse().unwrap_or(0),
            "summary" => c.summary = value.to_owned(),
            _ => {}
        }
    }
    Blame {
        commits,
        hunks,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn run(git: &GitCli, p: &Path, args: &[&str]) {
        git.write(p, args).await.unwrap();
    }

    #[tokio::test]
    async fn history_follows_renames_and_blame_groups_lines() {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path().join("repo");
        std::fs::create_dir(&p).unwrap();
        run(&git, &p, &["init", "-q", "-b", "main"]).await;
        for (k, v) in [
            ("user.name", "Ana"),
            ("user.email", "a@e"),
            ("commit.gpgsign", "false"),
        ] {
            run(&git, &p, &["config", k, v]).await;
        }
        std::fs::write(p.join("x.txt"), "a\nb\nc\n").unwrap();
        run(&git, &p, &["add", "."]).await;
        run(&git, &p, &["commit", "-qm", "um"]).await;
        run(&git, &p, &["mv", "x.txt", "y z.txt"]).await;
        std::fs::write(p.join("y z.txt"), "a\nB\nc\n").unwrap();
        run(&git, &p, &["add", "."]).await;
        run(&git, &p, &["commit", "-qm", "dois"]).await;

        let hist = file_history(&git, &p, "y z.txt", 100).await.unwrap();
        let seen: Vec<_> = hist
            .iter()
            .map(|c| (c.summary.as_str(), c.path.as_str()))
            .collect();
        assert_eq!(seen, [("dois", "y z.txt"), ("um", "x.txt")]);
        assert_eq!(hist[0].author, "Ana");
        assert!(hist[0].time > 0);

        let b = blame(&git, &p, "y z.txt", Some(&hist[0].sha))
            .await
            .unwrap();
        let shape: Vec<_> = b
            .hunks
            .iter()
            .map(|h| {
                (
                    b.commits[h.commit as usize].summary.as_str(),
                    h.start,
                    h.lines.len(),
                )
            })
            .collect();
        assert_eq!(shape, [("um", 1, 1), ("dois", 2, 1), ("um", 3, 1)]);
        assert!(!b.truncated);

        // Árvore de trabalho: linha nova aparece como não commitada.
        std::fs::write(p.join("y z.txt"), "a\nB\nc\nd\n").unwrap();
        let b = blame(&git, &p, "y z.txt", None).await.unwrap();
        let last = b.hunks.last().unwrap();
        assert!(b.commits[last.commit as usize].uncommitted);
        assert_eq!(last.lines, ["d"]);

        assert!(
            blame(&git, &p, "y z.txt", Some("--output=/tmp/x"))
                .await
                .is_err()
        );
    }
}
