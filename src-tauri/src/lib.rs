//! App Tauri: comandos IPC finos sobre os crates do Arauto. Nenhuma regra de
//! negócio mora aqui; cada comando só traduz entre a interface e os crates.

use arauto_core::{AppError, JobQueue};
use arauto_git::{GitCli, MIN_GIT_VERSION};
use serde::Serialize;
use tauri::{Emitter, Manager};
use ts_rs::TS;

/// Nome do evento com as mudanças da fila de operações (`JobEvent`).
pub const JOB_EVENT: &str = "job://event";

pub struct AppState {
    pub git: Result<GitCli, AppError>,
    pub jobs: JobQueue,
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

            app.manage(AppState { git, jobs });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![app_info])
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
