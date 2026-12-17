use serde::Serialize;
use ts_rs::TS;

/// Categoria estável do erro. A interface decide a mensagem e a ação a partir dela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ErrorCode {
    GitNotFound,
    GitTooOld,
    GitFailed,
    /// Falha ao ler o repositório (gitoxide).
    RepoRead,
    /// Falha no cache local (SQLite).
    Cache,
    Cancelled,
    Io,
    /// Sem conexão, DNS, TLS ou tempo esgotado ao falar com o GitHub/GitLab.
    Network,
    /// Token ausente, inválido, expirado ou sem permissão.
    Auth,
    /// A API do GitHub/GitLab recusou a operação.
    Forge,
    /// O host do remoto não é de um provedor que o Arauto conheça.
    UnsupportedProvider,
    Internal,
    /// Uma pré-condição impede a operação (árvore suja, operação em andamento…).
    Blocked,
}

/// Erro que atravessa o IPC: código, mensagem legível e, quando houver, a ação sugerida.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS, thiserror::Error)]
#[error("{message}")]
#[ts(export)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub action: Option<String>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            action: None,
        }
    }

    pub fn with_action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }

    pub fn cancelled() -> Self {
        Self::new(ErrorCode::Cancelled, "Operação cancelada")
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::new(ErrorCode::Io, e.to_string())
    }
}
