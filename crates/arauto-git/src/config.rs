//! Configurações do git que o app mostra e muda. Só escreve na config local
//! do repositório (`.git/config`); a global e a do sistema são só lidas.

use std::path::{Path, PathBuf};

use arauto_core::{AppError, ErrorCode};
use serde::Serialize;
use ts_rs::TS;

use crate::GitCli;

/// Chaves que a tela de configurações pode mudar, e os valores aceitos
/// (vazio = texto livre).
const EDITABLE: &[(&str, &[&str])] = &[
    ("user.name", &[]),
    ("user.email", &[]),
    ("commit.gpgsign", &["true", "false"]),
    ("gpg.format", &["openpgp", "ssh", "x509"]),
    ("user.signingkey", &[]),
    ("pull.rebase", &["true", "false", "merges"]),
    ("core.autocrlf", &["true", "false", "input"]),
];

/// Git e Git LFS encontrados.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct GitSetup {
    pub git_path: String,
    pub git_version: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lfs_version: Option<String>,
}

pub async fn setup(git: &GitCli) -> GitSetup {
    let lfs = git
        .read(&std::env::temp_dir(), &["lfs", "version"])
        .await
        .ok()
        .and_then(|o| parse_lfs_version(&o.stdout_str()));
    GitSetup {
        git_path: git.program_path().display().to_string(),
        git_version: git.version().to_string(),
        lfs_version: lfs,
    }
}

/// "git-lfs/3.4.1 (GitHub; linux amd64; go 1.22.2)" → "3.4.1".
fn parse_lfs_version(text: &str) -> Option<String> {
    let rest = text.trim().strip_prefix("git-lfs/")?;
    let v = rest.split_whitespace().next()?;
    (!v.is_empty()).then(|| v.to_owned())
}

/// Valor de uma chave: o que vale no repositório e o que está gravado nele.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ConfigEntry {
    pub key: String,
    /// Valor em uso (local, global ou do sistema).
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Valor gravado só neste repositório.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local: Option<String>,
}

async fn get(git: &GitCli, repo: &Path, scope: Option<&str>, key: &str) -> Option<String> {
    let mut args = vec!["config"];
    args.extend(scope);
    args.extend(["--get", key]);
    git.read(repo, &args)
        .await
        .ok()
        .map(|o| o.stdout_str().trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// As chaves editáveis, com o valor em uso e o local.
pub async fn repo_config(git: &GitCli, repo: &Path) -> Vec<ConfigEntry> {
    let mut out = Vec::with_capacity(EDITABLE.len());
    for (key, _) in EDITABLE {
        out.push(ConfigEntry {
            key: (*key).to_owned(),
            value: get(git, repo, None, key).await,
            local: get(git, repo, Some("--local"), key).await,
        });
    }
    out
}

fn invalid(msg: String) -> AppError {
    AppError::new(ErrorCode::Internal, msg)
}

/// Grava (ou apaga, com `None`) a chave na config local do repositório.
pub async fn set_repo_config(
    git: &GitCli,
    repo: &Path,
    key: &str,
    value: Option<&str>,
) -> Result<(), AppError> {
    let Some((_, allowed)) = EDITABLE.iter().find(|(k, _)| *k == key) else {
        return Err(invalid(format!("configuração não editável: {key}")));
    };
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => {
            if v.contains(['\n', '\0']) || (!allowed.is_empty() && !allowed.contains(&v)) {
                return Err(invalid(format!("valor inválido para {key}")));
            }
            git.write(repo, &["config", "--local", "--", key, v])
                .await?;
        }
        None => {
            if get(git, repo, Some("--local"), key).await.is_some() {
                git.write(repo, &["config", "--local", "--unset-all", "--", key])
                    .await?;
            }
        }
    }
    Ok(())
}

/// Chaves SSH públicas em `~/.ssh` (só os caminhos; o conteúdo não é lido).
pub fn ssh_public_keys(home: &Path) -> Vec<String> {
    let dir: PathBuf = home.join(".ssh");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut keys: Vec<String> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "pub") && p.is_file())
        .map(|p| p.display().to_string())
        .collect();
    keys.sort();
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn repo() -> (tempfile::TempDir, GitCli, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path().join("r");
        crate::ops::init(&git, &p, None).await.unwrap();
        (dir, git, p)
    }

    #[test]
    fn reads_lfs_version() {
        assert_eq!(
            parse_lfs_version("git-lfs/3.4.1 (GitHub; linux amd64; go 1.22.2)\n").as_deref(),
            Some("3.4.1")
        );
        assert_eq!(parse_lfs_version("git: 'lfs' is not a git command"), None);
    }

    #[tokio::test]
    async fn writes_only_local_and_allowed_keys() {
        let (_d, git, p) = repo().await;
        set_repo_config(&git, &p, "user.name", Some("Ana Souza"))
            .await
            .unwrap();
        set_repo_config(&git, &p, "pull.rebase", Some("true"))
            .await
            .unwrap();
        let cfg = repo_config(&git, &p).await;
        let name = cfg.iter().find(|e| e.key == "user.name").unwrap();
        assert_eq!(name.local.as_deref(), Some("Ana Souza"));
        assert_eq!(name.value.as_deref(), Some("Ana Souza"));

        assert!(
            set_repo_config(&git, &p, "core.sshCommand", Some("x"))
                .await
                .is_err()
        );
        assert!(
            set_repo_config(&git, &p, "pull.rebase", Some("sempre"))
                .await
                .is_err()
        );
        assert!(
            set_repo_config(&git, &p, "user.name", Some("a\nb"))
                .await
                .is_err()
        );

        set_repo_config(&git, &p, "user.name", None).await.unwrap();
        // Apagar de novo não é erro.
        set_repo_config(&git, &p, "user.name", None).await.unwrap();
        let cfg = repo_config(&git, &p).await;
        let name = cfg.iter().find(|e| e.key == "user.name").unwrap();
        assert_eq!(name.local, None);
    }

    #[test]
    fn lists_only_public_keys() {
        let home = tempfile::tempdir().unwrap();
        let ssh = home.path().join(".ssh");
        std::fs::create_dir(&ssh).unwrap();
        for f in [
            "id_ed25519",
            "id_ed25519.pub",
            "trabalho.pub",
            "known_hosts",
        ] {
            std::fs::write(ssh.join(f), "x").unwrap();
        }
        let keys = ssh_public_keys(home.path());
        assert_eq!(keys.len(), 2);
        assert!(keys[0].ends_with("id_ed25519.pub"));
        assert!(ssh_public_keys(&home.path().join("nada")).is_empty());
    }
}
