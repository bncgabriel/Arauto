//! Branches, tags, stashes e o estado de operações em andamento.

use std::path::{Path, PathBuf};

use arauto_core::AppError;
use serde::Serialize;
use ts_rs::TS;

use crate::{GitCli, RunOpts};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct RefInfo {
    pub kind: RefKind,
    /// Nome curto: `main`, `origin/main`, `v1.0`.
    pub name: String,
    /// Nome completo: `refs/heads/main`.
    pub full_name: String,
    /// Commit (tags anotadas já resolvidas).
    pub target: String,
    pub is_head: bool,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// O upstream configurado não existe mais no remoto.
    pub upstream_gone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct StashInfo {
    pub index: u32,
    pub id: String,
    pub message: String,
    /// Segundos desde a época Unix.
    pub time: i64,
}

fn parse_track(track: &str) -> (u32, u32, bool) {
    if track == "gone" {
        return (0, 0, true);
    }
    let (mut ahead, mut behind) = (0, 0);
    for part in track.split(", ") {
        if let Some(n) = part.strip_prefix("ahead ") {
            ahead = n.parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            behind = n.parse().unwrap_or(0);
        }
    }
    (ahead, behind, false)
}

pub fn parse_refs(out: &str) -> Vec<RefInfo> {
    out.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\0').collect();
            let [full, object, peeled, upstream, track, head] = f[..] else {
                return None;
            };
            let (kind, name) = if let Some(n) = full.strip_prefix("refs/heads/") {
                (RefKind::Local, n)
            } else if let Some(n) = full.strip_prefix("refs/remotes/") {
                if n.ends_with("/HEAD") {
                    return None;
                }
                (RefKind::Remote, n)
            } else {
                (RefKind::Tag, full.strip_prefix("refs/tags/")?)
            };
            let (ahead, behind, gone) = parse_track(track);
            Some(RefInfo {
                kind,
                name: name.to_owned(),
                full_name: full.to_owned(),
                target: if peeled.is_empty() { object } else { peeled }.to_owned(),
                is_head: head == "*",
                upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
                ahead,
                behind,
                upstream_gone: gone,
            })
        })
        .collect()
}

pub async fn list_refs(git: &GitCli, repo: &Path) -> Result<Vec<RefInfo>, AppError> {
    let format = "%(refname)%00%(objectname)%00%(*objectname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(HEAD)";
    let out = git
        .run(
            repo,
            &[
                "for-each-ref",
                &format!("--format={format}"),
                "refs/heads",
                "refs/remotes",
                "refs/tags",
            ],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(parse_refs(&out.stdout_str()))
}

pub async fn list_stashes(git: &GitCli, repo: &Path) -> Result<Vec<StashInfo>, AppError> {
    let out = git
        .run(
            repo,
            &["stash", "list", "--format=%H%x00%ct%x00%gs"],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(out
        .stdout_str()
        .lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let mut f = line.splitn(3, '\0');
            Some(StashInfo {
                index: i as u32,
                id: f.next()?.to_owned(),
                time: f.next()?.parse().ok()?,
                message: f.next()?.to_owned(),
            })
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PendingOp {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

pub async fn git_dir(git: &GitCli, repo: &Path) -> Result<PathBuf, AppError> {
    let out = git
        .run(
            repo,
            &["rev-parse", "--absolute-git-dir"],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(PathBuf::from(out.stdout_str().trim()))
}

/// Operação interrompida (por conflito ou porque o app/terminal fechou no meio).
pub fn pending_op(git_dir: &Path) -> Option<PendingOp> {
    let has = |name: &str| git_dir.join(name).exists();
    if has("rebase-merge") || has("rebase-apply") {
        Some(PendingOp::Rebase)
    } else if has("MERGE_HEAD") {
        Some(PendingOp::Merge)
    } else if has("CHERRY_PICK_HEAD") {
        Some(PendingOp::CherryPick)
    } else if has("REVERT_HEAD") {
        Some(PendingOp::Revert)
    } else if has("BISECT_LOG") {
        Some(PendingOp::Bisect)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branches_remotes_and_tags() {
        let out = concat!(
            "refs/heads/main\0aaa\0\0origin/main\0ahead 2, behind 1\0*\n",
            "refs/heads/velha\0bbb\0\0origin/velha\0gone\0 \n",
            "refs/remotes/origin/HEAD\0aaa\0\0\0\0 \n",
            "refs/remotes/origin/main\0ccc\0\0\0\0 \n",
            "refs/tags/v1\0ddd\0eee\0\0\0 \n",
        );
        let refs = parse_refs(out);
        assert_eq!(refs.len(), 4);
        assert_eq!(
            (
                refs[0].name.as_str(),
                refs[0].is_head,
                refs[0].ahead,
                refs[0].behind
            ),
            ("main", true, 2, 1)
        );
        assert!(refs[1].upstream_gone);
        assert_eq!(
            (refs[2].kind, refs[2].name.as_str()),
            (RefKind::Remote, "origin/main")
        );
        assert_eq!(
            (refs[3].kind, refs[3].target.as_str()),
            (RefKind::Tag, "eee"),
            "tag anotada resolvida"
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct CommitDetails {
    pub id: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_name: String,
    pub committer_email: String,
    pub committer_time: i64,
    pub message: String,
}

pub async fn commit_details(
    git: &GitCli,
    repo: &Path,
    rev: &str,
) -> Result<CommitDetails, AppError> {
    if !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AppError::new(
            arauto_core::ErrorCode::Internal,
            "id de commit inválido",
        ));
    }
    let out = git
        .run(
            repo,
            &[
                "show",
                "-s",
                "--format=%H%x00%P%x00%an%x00%ae%x00%at%x00%cn%x00%ce%x00%ct%x00%B",
                rev,
            ],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    let text = out.stdout_str();
    let f: Vec<&str> = text.splitn(9, '\0').collect();
    let [id, parents, an, ae, at, cn, ce, ct, message] = f[..] else {
        return Err(AppError::new(
            arauto_core::ErrorCode::GitFailed,
            "saída inesperada do git show",
        ));
    };
    Ok(CommitDetails {
        id: id.to_owned(),
        parents: parents.split_whitespace().map(str::to_owned).collect(),
        author_name: an.to_owned(),
        author_email: ae.to_owned(),
        author_time: at.parse().unwrap_or(0),
        committer_name: cn.to_owned(),
        committer_email: ce.to_owned(),
        committer_time: ct.parse().unwrap_or(0),
        message: message.trim_end().to_owned(),
    })
}
