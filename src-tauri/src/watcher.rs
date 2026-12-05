//! Observa a pasta do repositório e avisa a interface quando algo muda fora
//! do app (terminal, editor). Eventos agrupados em janelas de 300 ms.
//! Mudanças só em arquivos ignorados pelo git (`target/`, `node_modules/`,
//! saída de build) não geram aviso: com um build rodando dentro do
//! repositório, elas chegam várias vezes por segundo.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use arauto_git::GitCli;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use ts_rs::TS;

use crate::REPO_CHANGED;

/// Evento `repo://changed`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct RepoChanged {
    pub repo: u32,
    /// Refs ou HEAD mudaram: o grafo precisa ser recalculado.
    pub refs: bool,
    /// Arquivos da árvore de trabalho ou o index mudaram.
    pub files: bool,
}

pub struct RepoWatcher {
    _inner: RecommendedWatcher,
}

/// O que um caminho alterado afeta.
#[derive(Debug, PartialEq, Eq)]
enum Change {
    None,
    Refs,
    /// O index do git.
    Index,
    /// Arquivo da árvore de trabalho, relativo à raiz.
    File(String),
}

fn classify(workdir: &Path, git_dir: &Path, path: &Path) -> Change {
    match path.strip_prefix(git_dir) {
        Ok(rel) => {
            let first = rel
                .components()
                .next()
                .map(|c| c.as_os_str().to_string_lossy().into_owned());
            match first.as_deref() {
                Some("index") => Change::Index,
                Some(name) if name.ends_with(".lock") => Change::None,
                // O que muda o grafo ou o estado de uma operação em andamento.
                // FETCH_HEAD, ORIG_HEAD, config, COMMIT_EDITMSG e afins não:
                // o VS Code e outros clientes mexem neles o tempo todo.
                Some(
                    "HEAD" | "refs" | "packed-refs" | "MERGE_HEAD" | "CHERRY_PICK_HEAD"
                    | "REVERT_HEAD" | "REBASE_HEAD" | "rebase-merge" | "rebase-apply" | "sequencer"
                    | "BISECT_LOG",
                ) => Change::Refs,
                _ => Change::None,
            }
        }
        Err(_) => match path.strip_prefix(workdir) {
            Ok(rel) => match rel.to_str() {
                Some("") => Change::None,
                // Separador `/` para o git, também no Windows.
                Some(rel) => Change::File(rel.replace('\\', "/")),
                // Nome que não é UTF-8: sem como perguntar ao git; conta como mudança.
                None => Change::File(String::new()),
            },
            Err(_) => Change::None,
        },
    }
}

/// Alguma das mudanças na árvore de trabalho não é ignorada pelo git?
fn any_relevant(git: &GitCli, workdir: &Path, files: &BTreeSet<String>) -> bool {
    if files.contains("") {
        return true;
    }
    let paths: Vec<String> = files.iter().cloned().collect();
    match tauri::async_runtime::block_on(arauto_git::status::ignored(git, workdir, &paths)) {
        Ok(ignored) => paths.iter().any(|p| !ignored.contains(p)),
        // Na dúvida, avisa: perder uma atualização é pior que recarregar à toa.
        Err(_) => true,
    }
}

pub fn watch(
    app: AppHandle,
    git: GitCli,
    repo: u32,
    workdir: PathBuf,
    git_dir: PathBuf,
) -> notify::Result<RepoWatcher> {
    let (tx, rx) = mpsc::channel::<notify::Result<notify::Event>>();
    let mut inner = notify::recommended_watcher(tx)?;
    inner.watch(&workdir, RecursiveMode::Recursive)?;
    if !git_dir.starts_with(&workdir) {
        inner.watch(&git_dir, RecursiveMode::Recursive)?; // worktrees e .git separado
    }
    std::thread::spawn(move || {
        while let Ok(first) = rx.recv() {
            let (mut refs, mut index) = (false, false);
            let mut changed = BTreeSet::new();
            let mut apply = |ev: notify::Result<notify::Event>| {
                if let Ok(ev) = ev {
                    for p in &ev.paths {
                        match classify(&workdir, &git_dir, p) {
                            Change::None => {}
                            Change::Refs => refs = true,
                            Change::Index => index = true,
                            Change::File(rel) => {
                                changed.insert(rel);
                            }
                        }
                    }
                }
            };
            apply(first);
            // Junta tudo que chegar nos próximos 300 ms.
            let deadline = std::time::Instant::now() + Duration::from_millis(300);
            while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
                match rx.recv_timeout(left) {
                    Ok(ev) => apply(ev),
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            let files = index || (!changed.is_empty() && any_relevant(&git, &workdir, &changed));
            if refs || files {
                let _ = app.emit(REPO_CHANGED, RepoChanged { repo, refs, files });
            }
        }
    });
    Ok(RepoWatcher { _inner: inner })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_paths() {
        let (w, g) = (Path::new("/r"), Path::new("/r/.git"));
        let c = |p: &str| classify(w, g, Path::new(p));
        assert_eq!(c("/r/.git/refs/heads/main"), Change::Refs);
        assert_eq!(c("/r/.git/HEAD"), Change::Refs);
        assert_eq!(c("/r/.git/index"), Change::Index);
        assert_eq!(c("/r/.git/objects/ab/cd"), Change::None);
        assert_eq!(c("/r/.git/HEAD.lock"), Change::None);
        assert_eq!(c("/r/.git/FETCH_HEAD"), Change::None);
        assert_eq!(c("/r/.git/config"), Change::None);
        assert_eq!(c("/r/.git/rebase-merge/done"), Change::Refs);
        assert_eq!(c("/r/src/main.rs"), Change::File("src/main.rs".into()));
        assert_eq!(c("/r"), Change::None);
        assert_eq!(c("/outro/x"), Change::None);
    }
}
