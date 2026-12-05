//! Tokens das contas no cofre de senhas do sistema (Secret Service no Linux,
//! Gerenciador de Credenciais no Windows, Keychain no macOS). Nunca em arquivo.

use arauto_core::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};

const SERVICE: &str = "dev.arauto.desktop";

/// O que fica guardado por host.
#[derive(Clone, Serialize, Deserialize)]
pub struct StoredAccount {
    pub login: String,
    pub token: String,
}

impl std::fmt::Debug for StoredAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredAccount")
            .field("login", &self.login)
            .finish_non_exhaustive()
    }
}

fn entry(host: &str) -> Result<keyring::Entry, AppError> {
    keyring::Entry::new(SERVICE, &format!("github:{host}")).map_err(vault_error)
}

fn vault_error(e: keyring::Error) -> AppError {
    AppError::new(
        ErrorCode::Auth,
        format!("Não foi possível usar o cofre de senhas do sistema: {e}"),
    )
    .with_action(
        "No Linux, confira se o chaveiro (GNOME Keyring ou KWallet) está instalado e desbloqueado",
    )
}

pub fn load(host: &str) -> Result<Option<StoredAccount>, AppError> {
    match entry(host)?.get_password() {
        Ok(json) => Ok(serde_json::from_str(&json).ok()),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(vault_error(e)),
    }
}

pub fn save(host: &str, account: &StoredAccount) -> Result<(), AppError> {
    let json = serde_json::to_string(account)
        .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
    entry(host)?.set_password(&json).map_err(vault_error)
}

pub fn delete(host: &str) -> Result<(), AppError> {
    match entry(host)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(vault_error(e)),
    }
}
