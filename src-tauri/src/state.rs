use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use arauto_core::{AppError, ErrorCode, JobQueue};
use arauto_git::undo::UndoHistory;
use arauto_git::{GitCli, MIN_GIT_VERSION};
use arauto_repo::RepoSession;
use arauto_store::TrustStore;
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
    /// A pessoa confia neste repositório; sem isso ele roda em modo restrito
    /// (sem hooks nem filtros do repositório).
    pub trusted: bool,
}

impl RepoSummary {
    pub(crate) fn of(id: u32, s: &RepoSession, trusted: bool) -> Self {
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
            trusted,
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
    /// Repositórios confiáveis (`Connection` não é `Sync`, daí o `Mutex`).
    trust: Mutex<TrustStore>,
}

impl AppState {
    pub fn new(git: Result<GitCli, AppError>, jobs: JobQueue, trust: TrustStore) -> Self {
        Self {
            git,
            jobs,
            repos: Mutex::default(),
            next_repo_id: AtomicU32::new(1),
            undo: Mutex::default(),
            trust: Mutex::new(trust),
        }
    }

    pub(crate) fn git(&self) -> Result<GitCli, AppError> {
        self.git.clone()
    }

    /// `git` para escrever em `path`: em modo restrito se o repositório não é confiável.
    pub(crate) fn git_for(&self, path: &Path) -> Result<GitCli, AppError> {
        let git = self.git()?;
        Ok(if self.is_trusted(path) {
            git
        } else {
            git.restricted()
        })
    }

    /// Erro ao consultar a lista conta como "não confiável" (o lado seguro).
    pub(crate) fn is_trusted(&self, path: &Path) -> bool {
        let trusted = self.trust.lock().unwrap().is_trusted(path);
        trusted.unwrap_or(false)
    }

    pub(crate) fn trust(&self, path: &Path) -> Result<(), AppError> {
        self.trust.lock().unwrap().trust(path)
    }

    pub(crate) fn untrust(&self, path: &Path) -> Result<(), AppError> {
        self.trust.lock().unwrap().untrust(path)
    }

    pub(crate) fn trusted_list(&self) -> Result<Vec<PathBuf>, AppError> {
        self.trust.lock().unwrap().list()
    }

    pub(crate) fn summary(&self, id: u32, s: &RepoSession) -> RepoSummary {
        RepoSummary::of(id, s, self.is_trusted(s.path()))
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

    async fn state() -> AppState {
        AppState::new(
            GitCli::discover().await,
            JobQueue::new(),
            TrustStore::open_in_memory().unwrap(),
        )
    }

    #[tokio::test]
    async fn git_for_restricts_untrusted_paths() {
        let dir = tempfile::tempdir().unwrap();
        let state = state().await;
        assert!(state.git_for(dir.path()).unwrap().is_restricted());
        state.trust(dir.path()).unwrap();
        assert!(!state.git_for(dir.path()).unwrap().is_restricted());
        state.untrust(dir.path()).unwrap();
        assert!(state.git_for(dir.path()).unwrap().is_restricted());
    }

    /// O que `repo_clone` e `repo_init` fazem: confiam e só então montam o resumo.
    #[tokio::test]
    async fn summary_carries_trusted_flag() {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        arauto_git::ops::init(&git, dir.path(), None).await.unwrap();
        let session = RepoSession::open(dir.path(), |_| {}).unwrap();
        let state = state().await;
        assert!(!state.summary(1, &session).trusted);
        state.trust(dir.path()).unwrap();
        assert!(state.summary(1, &session).trusted);
    }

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
