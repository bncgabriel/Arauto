//! Observa a pasta do repositório e avisa a interface quando algo muda fora
//! do app (terminal, editor). Eventos agrupados em janelas de 300 ms.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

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

/// Classifica um caminho alterado: (refs, arquivos). Objetos e logs do git não contam.
fn classify(git_dir: &Path, path: &Path) -> (bool, bool) {
    match path.strip_prefix(git_dir) {
        Ok(rel) => {
            let first = rel
                .components()
                .next()
                .map(|c| c.as_os_str().to_string_lossy().into_owned());
            match first.as_deref() {
                Some("objects" | "logs" | "hooks" | "info" | "lfs") => (false, false),
                Some("index") => (false, true),
                Some(name) if name.ends_with(".lock") => (false, false),
                Some(_) => (true, false), // HEAD, refs, packed-refs, MERGE_HEAD, rebase-merge…
                None => (false, false),
            }
        }
        Err(_) => (false, true),
    }
}

pub fn watch(
    app: AppHandle,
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
            let (mut refs, mut files) = (false, false);
            let mut apply = |ev: notify::Result<notify::Event>| {
                if let Ok(ev) = ev {
                    for p in &ev.paths {
                        let (r, f) = classify(&git_dir, p);
                        refs |= r;
                        files |= f;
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
    fn classifies_git_internals() {
        let g = Path::new("/r/.git");
        assert_eq!(
            classify(g, Path::new("/r/.git/refs/heads/main")),
            (true, false)
        );
        assert_eq!(classify(g, Path::new("/r/.git/HEAD")), (true, false));
        assert_eq!(classify(g, Path::new("/r/.git/index")), (false, true));
        assert_eq!(
            classify(g, Path::new("/r/.git/objects/ab/cd")),
            (false, false)
        );
        assert_eq!(classify(g, Path::new("/r/.git/HEAD.lock")), (false, false));
        assert_eq!(classify(g, Path::new("/r/src/main.rs")), (false, true));
    }
}
