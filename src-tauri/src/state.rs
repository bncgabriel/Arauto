use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use arauto_core::{AppError, ErrorCode, JobQueue};
use arauto_git::undo::UndoHistory;
use arauto_git::{GitCli, MIN_GIT_VERSION};
use arauto_repo::RepoSession;
use serde::Serialize;
use ts_rs::TS;

use crate::watcher::RepoWatcher;

/// Informações gerais mostradas na inicialização.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct AppInfo {
    pub version: String,
    pub min_git_version: String,
    /// Versão do `git` encontrada; ausente se não foi encontrado ou é antigo demais.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_version: Option<String>,
    /// Onde o `git` foi encontrado.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_path: Option<String>,
    /// O login pelo navegador no GitHub está disponível nesta versão.
    pub github_browser_login: bool,
    /// Problema com o `git` do sistema, com a ação sugerida.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_error: Option<AppError>,
}

pub(crate) fn build_app_info(git: &Result<GitCli, AppError>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        min_git_version: MIN_GIT_VERSION.to_string(),
        git_version: git.as_ref().ok().map(|g| g.version().to_string()),
        git_path: git
            .as_ref()
            .ok()
            .map(|g| g.program_path().to_string_lossy().into_owned()),
        git_error: git.as_ref().err().cloned(),
        github_browser_login: !arauto_forge::GITHUB_CLIENT_ID.is_empty(),
    }
}

/// Repositório aberto, como a interface o conhece.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct RepoSummary {
    pub id: u32,
    pub path: String,
    pub name: String,
    pub total_commits: u32,
    pub max_width: u32,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
}

impl RepoSummary {
    pub(crate) fn of(id: u32, s: &RepoSession) -> Self {
        Self {
            id,
            path: s.path().display().to_string(),
            name: s
                .path()
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            total_commits: s.len() as u32,
            max_width: s.max_width() as u32,
            head: s.head().map(|h| h.to_string()),
        }
    }
}

pub(crate) struct OpenRepo {
    pub session: Arc<RepoSession>,
    pub _watcher: Option<RepoWatcher>,
}

pub struct AppState {
    pub git: Result<GitCli, AppError>,
    pub jobs: JobQueue,
    pub(crate) repos: Mutex<HashMap<u32, OpenRepo>>,
    next_repo_id: AtomicU32,
    /// Desfazer/refazer por pasta do repositório; sobrevive a fechar e
    /// reabrir a aba durante a sessão.
    pub(crate) undo: Mutex<HashMap<PathBuf, UndoHistory>>,
}

impl AppState {
    pub fn new(git: Result<GitCli, AppError>, jobs: JobQueue) -> Self {
        Self {
            git,
            jobs,
            repos: Mutex::default(),
            next_repo_id: AtomicU32::new(1),
            undo: Mutex::default(),
        }
    }

    pub(crate) fn git(&self) -> Result<GitCli, AppError> {
        self.git.clone()
    }

    pub(crate) fn next_id(&self) -> u32 {
        self.next_repo_id.fetch_add(1, Ordering::Relaxed)
    }

    pub(crate) fn session(&self, id: u32) -> Result<Arc<RepoSession>, AppError> {
        self.repos
            .lock()
            .unwrap()
            .get(&id)
            .map(|r| r.session.clone())
            .ok_or_else(|| {
                AppError::new(
                    ErrorCode::Internal,
                    format!("repositório {id} não está aberto"),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_info_reports_git_problem() {
        let err = AppError::new(ErrorCode::GitTooOld, "velho").with_action("atualize");
        let info = build_app_info(&Err(err.clone()));
        assert_eq!(info.git_version, None);
        assert_eq!(info.git_error, Some(err));
        assert_eq!(info.min_git_version, "2.34.0");
        let json = serde_json::to_value(&info).unwrap();
        assert!(
            json.get("git_version").is_none(),
            "campo ausente não deve ir como null"
        );
    }
}
