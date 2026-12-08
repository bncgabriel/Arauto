//! Desfazer e refazer operações do app. Antes e depois de cada escrita o app
//! guarda onde estavam o HEAD, as branches e as tags; desfazer leva tudo de
//! volta ao "antes", refazer ao "depois". Só refs locais: push não se desfaz.

use std::collections::BTreeMap;
use std::path::Path;

use arauto_core::{AppError, ErrorCode};
use serde::Serialize;
use ts_rs::TS;

use crate::GitCli;

/// Onde o HEAD aponta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// Numa branch (`refs/heads/x`), que pode ainda não ter commits.
    Branch(String),
    Detached(String),
}

/// HEAD, branches e tags num momento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefState {
    pub head: Head,
    pub refs: BTreeMap<String, String>,
}

impl RefState {
    /// Commit do HEAD, se houver.
    fn head_commit(&self) -> Option<&str> {
        match &self.head {
            Head::Branch(b) => self.refs.get(b).map(String::as_str),
            Head::Detached(sha) => Some(sha),
        }
    }
}

/// Como o conteúdo volta junto com as refs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoMode {
    /// Só o HEAD anda; o index fica, e as mudanças do commit voltam ao stage.
    Soft,
    /// Árvore e index acompanham (`reset --keep`, que não perde mudanças locais).
    Keep,
}

#[derive(Debug, Clone)]
pub struct UndoEntry {
    pub label: String,
    pub mode: UndoMode,
    pub before: RefState,
    pub after: RefState,
}

/// O que dá para desfazer e refazer agora, para os rótulos do menu.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct UndoState {
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo: Option<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redo: Option<String>,
}

const MAX_ENTRIES: usize = 50;

/// Pilhas de desfazer e refazer de um repositório.
#[derive(Debug, Default)]
pub struct UndoHistory {
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
}

impl UndoHistory {
    /// Registra uma operação. `continued`: ela continuou ou abortou outra
    /// (merge, rebase…) que tinha parado; as duas viram uma entrada só.
    pub fn record(
        &mut self,
        label: &str,
        mode: UndoMode,
        before: RefState,
        after: RefState,
        continued: bool,
    ) {
        if continued && let Some(top) = self.undo.last_mut().filter(|t| t.after == before) {
            top.after = after;
            if top.before == top.after {
                self.undo.pop();
            }
            self.redo.clear();
            return;
        }
        if before == after {
            return;
        }
        // Algo mudou por fora desde a última operação: o histórico não vale mais.
        if self.undo.last().is_some_and(|t| t.after != before) {
            self.undo.clear();
        }
        self.undo.push(UndoEntry {
            label: label.to_owned(),
            mode,
            before,
            after,
        });
        if self.undo.len() > MAX_ENTRIES {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn state(&self) -> UndoState {
        UndoState {
            undo: self.undo.last().map(|e| e.label.clone()),
            redo: self.redo.last().map(|e| e.label.clone()),
        }
    }

    pub fn peek(&self, redo: bool) -> Option<&UndoEntry> {
        if redo {
            self.redo.last()
        } else {
            self.undo.last()
        }
    }

    /// Passa a entrada do topo para a outra pilha (depois de aplicada).
    pub fn shift(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(e) = from.pop() {
            to.push(e);
        }
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

fn invalid(msg: &str) -> AppError {
    AppError::new(ErrorCode::Internal, msg)
}

/// Lê HEAD, branches e tags.
pub async fn snapshot(git: &GitCli, repo: &Path) -> Result<RefState, AppError> {
    let list = git
        .read(
            repo,
            &[
                "for-each-ref",
                "--format=%(refname)%00%(objectname)",
                "refs/heads",
                "refs/tags",
            ],
        )
        .await?
        .stdout_str();
    let refs = list
        .lines()
        .filter_map(|l| l.split_once('\0'))
        .map(|(r, s)| (r.to_owned(), s.to_owned()))
        .collect();
    let sym = git.read(repo, &["symbolic-ref", "-q", "HEAD"]).await;
    let head = match sym {
        Ok(out) if !out.stdout_str().trim().is_empty() => {
            Head::Branch(out.stdout_str().trim().to_owned())
        }
        _ => Head::Detached(
            git.read(repo, &["rev-parse", "--verify", "-q", "HEAD"])
                .await?
                .stdout_str()
                .trim()
                .to_owned(),
        ),
    };
    Ok(RefState { head, refs })
}

/// Leva o repositório de `from` (o estado atual esperado) para `to`.
pub async fn restore(
    git: &GitCli,
    repo: &Path,
    from: &RefState,
    to: &RefState,
    mode: UndoMode,
) -> Result<(), AppError> {
    let git_dir = crate::refs::git_dir(git, repo).await?;
    if crate::refs::pending_op(&git_dir).is_some() {
        return Err(invalid(
            "Há um merge, rebase ou cherry-pick em andamento; termine ou aborte antes",
        ));
    }
    if &snapshot(git, repo).await? != from {
        return Err(invalid(
            "O repositório mudou desde essa operação; não dá para desfazer com segurança",
        ));
    }

    let mut done: Vec<&str> = Vec::new();
    match (&from.head, &to.head) {
        // Mesma branch: ela anda junto com o conteúdo.
        (Head::Branch(a), Head::Branch(b)) if a == b => {
            match (to.refs.get(b), mode) {
                (Some(sha), UndoMode::Soft) => {
                    git.write(repo, &["reset", "-q", "--soft", sha]).await?;
                }
                (Some(sha), UndoMode::Keep) => {
                    git.write(repo, &["reset", "-q", "--keep", sha]).await?;
                }
                // Antes do primeiro commit: a branch some e o index fica.
                (None, _) => {
                    let old = from.refs.get(b).map_or("", String::as_str);
                    git.write(repo, &["update-ref", "-d", b, old]).await?;
                }
            }
            done.push(b);
        }
        (_, Head::Branch(b)) => {
            let Some(sha) = to.refs.get(b) else {
                return Err(invalid("Não dá para voltar a uma branch sem commits"));
            };
            if from.refs.get(b) != Some(sha) {
                let old = from.refs.get(b).map_or("", String::as_str);
                git.write(repo, &["update-ref", b, sha, old]).await?;
            }
            let short = crate::ops::arg(b.strip_prefix("refs/heads/").unwrap_or(b))?;
            git.write(repo, &["switch", "-q", "--no-guess", short])
                .await?;
            done.push(b);
        }
        (_, Head::Detached(sha)) => {
            if from.head_commit() != Some(sha) || matches!(from.head, Head::Branch(_)) {
                let sha = crate::ops::arg(sha)?;
                git.write(repo, &["switch", "-q", "--detach", sha]).await?;
            }
        }
    }

    // Demais refs numa transação só, conferindo o valor antigo de cada uma.
    let mut script = String::new();
    for name in from.refs.keys().chain(to.refs.keys()) {
        if done.contains(&name.as_str()) {
            continue;
        }
        if name.contains(['\n', '\0', ' ']) {
            return Err(invalid("nome de ref inválido"));
        }
        match (from.refs.get(name), to.refs.get(name)) {
            (Some(a), Some(b)) if a != b => script.push_str(&format!("update {name} {b} {a}\n")),
            (None, Some(b)) => script.push_str(&format!("create {name} {b}\n")),
            (Some(a), None) => script.push_str(&format!("delete {name} {a}\n")),
            _ => {}
        }
        done.push(name);
    }
    if !script.is_empty() {
        git.run(
            repo,
            &["update-ref", "--stdin"],
            crate::RunOpts {
                stdin: Some(script.as_bytes()),
                ..Default::default()
            },
        )
        .await?;
    }
    Ok(())
}

/// Modo de desfazer pelo rótulo da operação.
pub fn mode_for(label: &str) -> UndoMode {
    if label == "Commit" {
        UndoMode::Soft
    } else {
        UndoMode::Keep
    }
}

#[cfg(test)]
#[path = "undo_tests.rs"]
mod tests;
