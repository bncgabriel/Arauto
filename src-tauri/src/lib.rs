//! App Tauri: comandos IPC finos sobre os crates do Arauto. Nenhuma regra de
//! negócio mora aqui; cada comando só traduz entre a interface e os crates.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use arauto_core::{AppError, ErrorCode, JobKind, JobQueue};
use arauto_git::{GitCli, MIN_GIT_VERSION};
use arauto_repo::RepoSession;
use serde::Serialize;
use tauri::{Emitter, Manager};
use ts_rs::TS;

/// Nome do evento com as mudanças da fila de operações (`JobEvent`).
pub const JOB_EVENT: &str = "job://event";

pub struct AppState {
    pub git: Result<GitCli, AppError>,
    pub jobs: JobQueue,
    repos: Mutex<HashMap<u32, Arc<RepoSession>>>,
    next_repo_id: AtomicU32,
}

impl AppState {
    fn repo(&self, id: u32) -> Result<Arc<RepoSession>, AppError> {
        self.repos.lock().unwrap().get(&id).cloned().ok_or_else(|| {
            AppError::new(
                ErrorCode::Internal,
                format!("repositório {id} não está aberto"),
            )
        })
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

fn internal(e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::Internal, e.to_string())
}

/// Abre o repositório e calcula o grafo, pela fila de operações (com progresso).
#[tauri::command]
async fn repo_open(
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<RepoSummary, AppError> {
    let target = PathBuf::from(&path);
    let (_, handle) = state.jobs.submit(
        path,
        JobKind::Read,
        "Abrir repositório",
        move |ctx| async move {
            tauri::async_runtime::spawn_blocking(move || {
                RepoSession::open(&target, |n| {
                    ctx.progress(format!("{n} commits lidos"), None)
                })
            })
            .await
            .map_err(internal)?
        },
    );
    let session = handle.await.map_err(internal)??;

    let id = state.next_repo_id.fetch_add(1, Ordering::Relaxed);
    let summary = RepoSummary {
        id,
        path: session.path().display().to_string(),
        name: session
            .path()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        total_commits: session.len() as u32,
        max_width: session.max_width() as u32,
        head: session.head().map(|h| h.to_string()),
    };
    state.repos.lock().unwrap().insert(id, session);
    Ok(summary)
}

/// Linhas `start..start + count` do grafo no formato binário de `arauto_repo::wire`.
#[tauri::command]
async fn graph_window(
    state: tauri::State<'_, AppState>,
    repo: u32,
    start: u32,
    count: u32,
) -> Result<tauri::ipc::Response, AppError> {
    let session = state.repo(repo)?;
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let (start, count) = (start as usize, count.min(2000) as usize);
        let rows = session.window(start, count)?;
        Ok::<_, AppError>(arauto_repo::wire::encode_window(
            start,
            session.len(),
            session.max_width(),
            &rows,
        ))
    })
    .await
    .map_err(internal)??;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn repo_close(state: tauri::State<'_, AppState>, repo: u32) {
    state.repos.lock().unwrap().remove(&repo);
}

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
    /// Problema com o `git` do sistema, com a ação sugerida.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_error: Option<AppError>,
}

fn build_app_info(git: &Result<GitCli, AppError>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        min_git_version: MIN_GIT_VERSION.to_string(),
        git_version: git.as_ref().ok().map(|g| g.version().to_string()),
        git_error: git.as_ref().err().cloned(),
    }
}

#[tauri::command]
fn app_info(state: tauri::State<'_, AppState>) -> AppInfo {
    build_app_info(&state.git)
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("ARAUTO_LOG")
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    tauri::Builder::default()
        .setup(|app| {
            let git = tauri::async_runtime::block_on(GitCli::discover());
            match &git {
                Ok(g) => tracing::info!(version = %g.version(), "git encontrado"),
                Err(e) => tracing::warn!(error = %e, "problema com o git do sistema"),
            }
            let jobs = JobQueue::new();

            let mut events = jobs.subscribe();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                use tokio::sync::broadcast::error::RecvError;
                loop {
                    match events.recv().await {
                        Ok(ev) => {
                            let _ = handle.emit(JOB_EVENT, ev);
                        }
                        Err(RecvError::Lagged(n)) => {
                            tracing::warn!(n, "eventos de job descartados")
                        }
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            app.manage(AppState {
                git,
                jobs,
                repos: Mutex::default(),
                next_repo_id: AtomicU32::new(1),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            repo_open,
            graph_window,
            repo_close
        ])
        .run(tauri::generate_context!())
        .expect("falha ao iniciar o Arauto");
}

#[cfg(test)]
mod tests {
    use super::*;
    use arauto_core::ErrorCode;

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
