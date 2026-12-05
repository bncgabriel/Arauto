//! App Tauri: comandos IPC finos sobre os crates do Arauto. Nenhuma regra de
//! negócio mora aqui; cada comando só traduz entre a interface e os crates.

mod commands;
mod credential;
mod secrets;
mod state;
mod watcher;

use arauto_core::JobQueue;
use arauto_git::GitCli;
use tauri::{Emitter, Manager};

pub use state::{AppInfo, AppState, RepoSummary};

/// Mudanças da fila de operações (`JobEvent`).
pub const JOB_EVENT: &str = "job://event";
/// Algo mudou no repositório (`RepoChanged`).
pub const REPO_CHANGED: &str = "repo://changed";

/// Modo ajudante de credencial do git (`arauto --git-credential <ação>`).
pub fn git_credential(action: Option<&str>) -> i32 {
    credential::run(action)
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("ARAUTO_LOG")
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let git = tauri::async_runtime::block_on(GitCli::discover())
                .map(|g| g.with_credential_helper(credential::helper_command()));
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

            app.manage(AppState::new(git, jobs));
            Ok(())
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("falha ao iniciar o Arauto");
}
