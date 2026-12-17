//! Worktrees: listar, criar, remover e limpar as órfãs. Tudo pelo `git` do
//! sistema (`git worktree`); o app nunca mexe em `.git/worktrees` à mão.

use std::path::Path;

use arauto_core::{AppError, ErrorCode};
use serde::Serialize;
use ts_rs::TS;

use crate::ops::arg;
use crate::{GitCli, RunOpts};

/// Uma pasta de trabalho do repositório (a principal ou uma ligada).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Worktree {
    pub path: String,
    /// Commit do HEAD; some em repositório bare.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// Nome curto da branch; `None` em HEAD solto (detached) ou bare.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub bare: bool,
    /// A primeira da lista: a do repositório original.
    pub main: bool,
    /// A pasta do repositório aberto no app.
    pub current: bool,
    pub locked: bool,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_reason: Option<String>,
    /// A pasta sumiu ou o vínculo está quebrado: `prune` limpa.
    pub prunable: bool,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prune_reason: Option<String>,
}

/// `worktree list -z` existe a partir da 2.36; o mínimo do app é a 2.34.
const MIN_Z: crate::GitVersion = crate::GitVersion {
    major: 2,
    minor: 36,
    patch: 0,
};

fn fail(message: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::GitFailed, message)
}

/// Interpreta a saída de `git worktree list --porcelain` (com `-z`, campos
/// separados por NUL; sem, por quebra de linha). Campo vazio fecha o registro.
pub fn parse_porcelain(out: &[u8]) -> Vec<Worktree> {
    let text = String::from_utf8_lossy(out);
    let sep = if text.contains('\0') { '\0' } else { '\n' };
    let mut list: Vec<Worktree> = Vec::new();
    let mut open = false;
    for field in text.split(sep) {
        if field.is_empty() {
            open = false;
            continue;
        }
        let (key, value) = field.split_once(' ').unwrap_or((field, ""));
        if key == "worktree" {
            list.push(Worktree {
                path: value.to_owned(),
                head: None,
                branch: None,
                bare: false,
                main: list.is_empty(),
                current: false,
                locked: false,
                lock_reason: None,
                prunable: false,
                prune_reason: None,
            });
            open = true;
            continue;
        }
        let Some(w) = list.last_mut().filter(|_| open) else {
            continue;
        };
        let reason = (!value.is_empty()).then(|| value.to_owned());
        match key {
            "HEAD" => w.head = reason,
            "branch" => {
                w.branch = Some(
                    value
                        .strip_prefix("refs/heads/")
                        .unwrap_or(value)
                        .to_owned(),
                )
            }
            "bare" => w.bare = true,
            "locked" => {
                w.locked = true;
                w.lock_reason = reason;
            }
            "prunable" => {
                w.prunable = true;
                w.prune_reason = reason;
            }
            _ => {}
        }
    }
    list
}

/// Mesmo lugar no disco (resolve links e `..`); sem a pasta, compara o texto.
fn same_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

pub async fn list_worktrees(git: &GitCli, repo: &Path) -> Result<Vec<Worktree>, AppError> {
    let z = git.version() >= MIN_Z;
    let args: &[&str] = if z {
        &["worktree", "list", "--porcelain", "-z"]
    } else {
        &["worktree", "list", "--porcelain"]
    };
    let out = git
        .run(
            repo,
            args,
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    let mut list = parse_porcelain(&out.stdout);
    for w in &mut list {
        w.current = same_path(Path::new(&w.path), repo);
    }
    Ok(list)
}

/// Worktree, que não seja a atual, em que a branch está em uso.
pub fn branch_in_use<'a>(list: &'a [Worktree], branch: &str) -> Option<&'a Worktree> {
    list.iter()
        .find(|w| !w.current && w.branch.as_deref() == Some(branch))
}

fn in_use_error(branch: &str, w: &Worktree) -> AppError {
    fail(format!(
        "A branch {branch} está em uso na worktree {}",
        w.path
    ))
    .with_action("Abra essa worktree ou escolha outra branch")
}

async fn branch_exists(git: &GitCli, repo: &Path, branch: &str) -> bool {
    git.read(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
    .await
    .is_ok()
}

pub async fn add(
    git: &GitCli,
    repo: &Path,
    path: &Path,
    branch: &str,
    new_branch: bool,
) -> Result<(), AppError> {
    let branch = arg(branch)?;
    if !path.is_absolute() {
        return Err(fail("Escolha uma pasta com caminho completo"));
    }
    let Some(path_str) = path.to_str() else {
        return Err(fail("O caminho da pasta tem caracteres inválidos"));
    };
    let list = list_worktrees(git, repo).await?;
    if new_branch {
        if branch_exists(git, repo, branch).await {
            return Err(fail(format!("A branch {branch} já existe"))
                .with_action("Use outro nome ou desmarque \"Criar branch nova\""));
        }
    } else {
        if !branch_exists(git, repo, branch).await {
            return Err(fail(format!("A branch {branch} não existe"))
                .with_action("Marque \"Criar branch nova\" para criá-la"));
        }
        if let Some(w) = list.iter().find(|w| w.branch.as_deref() == Some(branch)) {
            return Err(in_use_error(branch, w));
        }
    }
    let occupied = match std::fs::read_dir(path) {
        Ok(mut it) => it.next().is_some(),
        Err(_) => path.exists(),
    };
    if occupied {
        return Err(
            fail(format!("A pasta {path_str} já existe e não está vazia"))
                .with_action("Escolha uma pasta nova ou vazia"),
        );
    }
    let args = if new_branch {
        vec!["worktree", "add", "-b", branch, "--", path_str]
    } else {
        vec!["worktree", "add", "--", path_str, branch]
    };
    git.write(repo, &args).await.map(drop)
}

pub async fn remove(git: &GitCli, repo: &Path, path: &Path, force: bool) -> Result<(), AppError> {
    let list = list_worktrees(git, repo).await?;
    let Some(w) = list.iter().find(|w| same_path(Path::new(&w.path), path)) else {
        return Err(fail("Essa pasta não é uma worktree deste repositório"));
    };
    if w.main {
        return Err(fail("A worktree principal não pode ser removida"));
    }
    if w.current {
        return Err(fail("Essa worktree está aberta no Arauto")
            .with_action("Abra outra worktree e remova esta de lá"));
    }
    if w.locked {
        let why = w
            .lock_reason
            .as_deref()
            .map(|r| format!(" ({r})"))
            .unwrap_or_default();
        return Err(fail(format!("A worktree {} está travada{why}", w.path))
            .with_action("Destrave com git worktree unlock e tente de novo"));
    }
    if !force && !w.prunable {
        let dirty = git
            .read(Path::new(&w.path), &["status", "--porcelain"])
            .await?;
        if !dirty.stdout.is_empty() {
            return Err(fail(format!(
                "A worktree {} tem alterações não commitadas",
                w.path
            ))
            .with_action("Faça commit ou descarte as alterações, ou marque Forçar para removê-la mesmo assim"));
        }
    }
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push("--");
    args.push(&w.path);
    git.write(repo, &args).await.map(drop)
}

pub async fn prune(git: &GitCli, repo: &Path) -> Result<(), AppError> {
    git.write(repo, &["worktree", "prune"]).await.map(drop)
}

/// Recusa, com o caminho, a branch que já está aberta em outra worktree.
/// `ops::checkout` chama antes do `git switch`.
pub async fn ensure_branch_free(git: &GitCli, repo: &Path, branch: &str) -> Result<(), AppError> {
    let list = list_worktrees(git, repo).await?;
    match branch_in_use(&list, branch) {
        Some(w) => Err(in_use_error(branch, w)),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "worktree_tests.rs"]
mod tests;
