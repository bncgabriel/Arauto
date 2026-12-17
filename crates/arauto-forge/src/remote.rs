//! Leitura da URL de um remoto para descobrir provedor, dono e repositório.

use crate::types::Provider;

/// Repositório apontado por um remoto: `host/dono/nome`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRef {
    pub host: String,
    pub owner: String,
    pub name: String,
}

impl RemoteRef {
    /// Só github.com por enquanto; GHES, GHE.com e GitLab vêm com a F3 completa.
    pub fn is_github(&self) -> bool {
        self.host == "github.com"
    }

    /// Provedor do host, se for um que o Arauto conhece.
    pub fn provider(&self) -> Option<Provider> {
        Provider::from_host(&self.host)
    }
}

/// Aceita `https://host/dono/repo(.git)`, `git@host:dono/repo(.git)` e
/// `ssh://git@host(:porta)/dono/repo(.git)`. Credenciais na URL são ignoradas.
/// Caminhos com mais de dois segmentos (subgrupos do GitLab) ficam de fora.
pub fn parse_remote(url: &str) -> Option<RemoteRef> {
    let url = url.trim();
    let (authority, path) = if let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("ssh://"))
        .or_else(|| url.strip_prefix("git+ssh://"))
    {
        rest.split_once('/')?
    } else if !url.contains("://") {
        // Forma scp: [usuario@]host:caminho
        let (authority, path) = url.split_once(':')?;
        if authority.contains('/') {
            return None;
        }
        (authority, path)
    } else {
        return None;
    };
    let host = authority.rsplit('@').next()?;
    let host = host.split(':').next()?.to_ascii_lowercase();
    let mut parts = path.trim_matches('/').split('/');
    let owner = parts.next()?.to_owned();
    let name = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let name = name.strip_suffix(".git").unwrap_or(name).to_owned();
    let valid = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    if host.is_empty() || !valid(&owner) || !valid(&name) {
        return None;
    }
    Some(RemoteRef { host, owner, name })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gh(owner: &str, name: &str) -> Option<RemoteRef> {
        Some(RemoteRef {
            host: "github.com".into(),
            owner: owner.into(),
            name: name.into(),
        })
    }

    #[test]
    fn parses_common_forms() {
        for url in [
            "https://github.com/bncgabriel/Arauto.git",
            "https://github.com/bncgabriel/Arauto",
            "https://user:token@github.com/bncgabriel/Arauto.git",
            "git@github.com:bncgabriel/Arauto.git",
            "ssh://git@github.com/bncgabriel/Arauto.git",
            "ssh://git@github.com:22/bncgabriel/Arauto",
            "https://GitHub.com/bncgabriel/Arauto/",
        ] {
            assert_eq!(parse_remote(url), gh("bncgabriel", "Arauto"), "{url}");
        }
    }

    #[test]
    fn rejects_unsupported() {
        for url in [
            "",
            "/tmp/repo",
            "../linear",
            "file:///tmp/repo",
            "https://gitlab.com/grupo/sub/projeto.git",
            "https://github.com/so-dono",
            "https://github.com/a/../b",
            "https://github.com/a/b%2Fc",
        ] {
            assert_eq!(parse_remote(url), None, "{url}");
        }
        assert!(!parse_remote("git@gitlab.com:a/b.git").unwrap().is_github());
    }

    #[test]
    fn provider_of_remote() {
        use crate::types::Provider;
        let gh = parse_remote("git@github.com:a/b.git").unwrap();
        assert_eq!(gh.provider(), Some(Provider::GitHub));
        let gl = parse_remote("git@gitlab.com:a/b.git").unwrap();
        assert_eq!(gl.provider(), None);
    }
}
