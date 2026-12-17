//! App Tauri: comandos IPC finos sobre os crates do Arauto. Nenhuma regra de
//! negócio mora aqui; cada comando só traduz entre a interface e os crates.

mod commands;
mod credential;
mod network;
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

/// No Linux com driver da NVIDIA, o renderizador DMA-BUF do WebKitGTK faz a
/// janela piscar e às vezes ficar em branco (problema conhecido do WebKitGTK,
/// afeta qualquer app Tauri). Desliga só esse renderizador; o resto continua
/// acelerado. Quem definir a variável por conta própria decide;
/// `ARAUTO_WEBKIT_DMABUF=1` mantém o padrão do WebKit.
#[cfg(target_os = "linux")]
fn linux_webkit_workarounds() {
    const VAR: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    let nvidia = std::path::Path::new("/proc/driver/nvidia/version").exists();
    if nvidia
        && std::env::var_os(VAR).is_none()
        && std::env::var_os("ARAUTO_WEBKIT_DMABUF").is_none()
    {
        // SAFETY: chamado no início de `run`, antes de criar qualquer thread
        // (tracing, tokio e a janela vêm depois), então ninguém lê o ambiente
        // ao mesmo tempo.
        unsafe { std::env::set_var(VAR, "1") };
    }
}

/// Lista de repositórios confiáveis, na pasta de dados do app. Se não abrir,
/// segue com uma lista vazia em memória: tudo em modo restrito (o lado seguro).
fn open_trust_store(app: &tauri::AppHandle) -> arauto_store::TrustStore {
    let opened = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())
        .and_then(|dir| {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            arauto_store::TrustStore::open(&dir.join("trust.sqlite")).map_err(|e| e.to_string())
        });
    opened.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "lista de repositórios confiáveis indisponível");
        arauto_store::TrustStore::open_in_memory().expect("SQLite em memória")
    })
}

pub fn run() {
    #[cfg(target_os = "linux")]
    linux_webkit_workarounds();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("ARAUTO_LOG")
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let git = tauri::async_runtime::block_on(GitCli::discover())
                .map(|g| g.with_credential_helper(credential::helper_command()));
            if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_some() {
                tracing::info!("renderizador DMA-BUF do WebKit desligado");
            }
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

            let trust = open_trust_store(app.handle());
            app.manage(AppState::new(git, jobs, trust));
            Ok(())
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("falha ao iniciar o Arauto");
}
