//! App Tauri: comandos IPC finos sobre os crates do Arauto. Nenhuma regra de
//! negócio mora aqui; cada comando só traduz entre a interface e os crates.

pub mod askpass;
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
/// O limite de requisições da API do provedor foi atingido (`RateLimit`).
pub const FORGE_RATE_LIMIT: &str = "forge://rate-limit";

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

/// Liga o cache HTTP da API e o aviso de limite. Cache que não abre vira "sem
/// cache": o aviso de limite continua valendo.
fn install_http_cache(app: &tauri::AppHandle, dir: &std::path::Path) {
    let cache = std::fs::create_dir_all(dir)
        .map_err(Into::into)
        .and_then(|()| arauto_store::HttpCacheDb::open(&dir.join("http-cache.sqlite")))
        .map(arauto_forge::HttpCache::new)
        .map_err(|e: arauto_core::AppError| {
            tracing::warn!(error = %e, "cache http indisponível");
        })
        .ok();
    let handle = app.clone();
    let sink: arauto_forge::RateLimitSink = std::sync::Arc::new(move |ev| {
        let _ = handle.emit(FORGE_RATE_LIMIT, ev);
    });
    arauto_forge::install(cache, Some(sink));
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
            let runs = std::sync::Arc::new(arauto_git::AskpassRuns::default());
            let req_handle = app.handle().clone();
            let close_handle = app.handle().clone();
            let broker = std::sync::Arc::new(askpass::Broker::new(
                move |req| {
                    let _ = req_handle.emit(askpass::REQUEST_EVENT, req);
                },
                move |id| {
                    let _ = close_handle.emit(askpass::CLOSE_EVENT, id);
                },
                std::time::Duration::from_secs(120),
                runs.clone(),
            ));
            let askpass_server =
                tauri::async_runtime::block_on(async { askpass::start(broker.clone()) });
            let askpass_cfg = match (&askpass_server, std::env::current_exe()) {
                (Ok(srv), Ok(exe)) => Some(arauto_git::Askpass::new(
                    exe,
                    srv.endpoint(),
                    srv.token(),
                    runs,
                )),
                (Err(e), _) => {
                    tracing::warn!(error = %e, "falha ao iniciar servidor de askpass");
                    None
                }
                _ => None,
            };
            if let Ok(srv) = askpass_server {
                app.manage(srv);
            }
            app.manage(broker);

            let git = tauri::async_runtime::block_on(GitCli::discover()).map(|g| {
                g.with_credential_helper(credential::helper_command())
                    .with_askpass(askpass_cfg)
            });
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

            if let Ok(dir) = app.path().app_data_dir() {
                commands::set_host_cache_file(dir.join("hosts.sqlite"));
                install_http_cache(app.handle(), &dir);
            }
            let trust = open_trust_store(app.handle());
            app.manage(AppState::new(git, jobs, trust));
            Ok(())
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("falha ao iniciar o Arauto");
}
