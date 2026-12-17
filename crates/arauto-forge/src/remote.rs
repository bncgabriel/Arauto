//! Leitura da URL de um remoto para descobrir provedor, dono e repositório.

use crate::types::Provider;

/// Repositório apontado por um remoto: `host/caminho`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRef {
    /// Minúsculo; com `:porta` só em http(s) e com porta não padrão.
    pub host: String,
    /// Todos os segmentos do caminho (`["grupo", "sub", "projeto"]`).
    pub path: Vec<String>,
    /// Tudo menos o último segmento, unido por `/` (no GitHub, só o dono).
    pub owner: String,
    /// Último segmento, sem `.git`.
    pub name: String,
    provider: Option<Provider>,
}

impl RemoteRef {
    /// Monta a partir do host e dos segmentos (ao menos um), com o palpite offline do provedor.
    pub fn new(host: &str, path: Vec<String>) -> Self {
        let mut r = Self {
            host: host.to_owned(),
            owner: String::new(),
            name: String::new(),
            provider: None,
            path,
        };
        if let Some((name, owner)) = r.path.split_last() {
            r.name = name.clone();
            r.owner = owner.join("/");
        }
        r.provider = Provider::from_host(host).or((r.path.len() >= 3).then_some(Provider::GitLab));
        r
    }

    /// Troca o provedor, para quando o cache de hosts sabe mais que o palpite.
    pub fn with_provider(mut self, provider: Option<Provider>) -> Self {
        self.provider = provider;
        self
    }

    /// Caminho completo: `grupo/sub/projeto`.
    pub fn full_path(&self) -> String {
        self.path.join("/")
    }

    pub fn is_github(&self) -> bool {
        self.provider == Some(Provider::GitHub)
    }

    /// Provedor do remoto, se já se sabe qual é.
    pub fn provider(&self) -> Option<Provider> {
        self.provider
    }
}

/// Endereço de uma instância, tirado de um host, URL ou remoto colado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceHost {
    pub host: String,
}

/// Pedaços de uma URL de remoto ou de instância.
struct Parts<'a> {
    host: String,
    /// Tudo depois do primeiro `/` (ou do `:` na forma scp).
    path: &'a str,
}

const MAX_SEGMENTS: usize = 21;

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// Host final: minúsculo, sem o `ssh.`/`altssh.` de SSH pela porta 443 e com
/// `:porta` só em http(s) com porta fora do padrão.
fn finish_host(host: &str, port: Option<&str>, default_port: Option<u16>) -> Option<String> {
    let host = host.to_ascii_lowercase();
    if !valid_host(&host) {
        return None;
    }
    let host = match host.as_str() {
        "ssh.github.com" => "github.com".to_owned(),
        "altssh.gitlab.com" => "gitlab.com".to_owned(),
        _ => host,
    };
    let port = match port {
        None => None,
        Some(p) => Some(p.parse::<u16>().ok().filter(|p| *p != 0)?),
    };
    Some(match (port, default_port) {
        (Some(p), Some(d)) if p != d => format!("{host}:{p}"),
        _ => host,
    })
}

/// Separa host e caminho de `https://`, `http://`, `ssh://`, `git+ssh://` ou
/// da forma scp. `instance` aceita também host puro e caminho ausente.
fn split_url(url: &str, instance: bool) -> Option<Parts<'_>> {
    let url = url.trim();
    if url.is_empty() || url.chars().any(char::is_whitespace) {
        return None;
    }
    let schemes: [(&str, bool, Option<u16>); 4] = [
        ("https://", true, Some(443)),
        ("http://", true, Some(80)),
        ("ssh://", false, None),
        ("git+ssh://", false, None),
    ];
    if let Some((rest, web, default_port)) = schemes
        .iter()
        .find_map(|(p, web, d)| url.strip_prefix(p).map(|r| (r, *web, *d)))
    {
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host_port = authority.rsplit('@').next()?;
        let (host, port) = match host_port.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (host_port, None),
        };
        // A porta do ssh:// é da conexão SSH, não da API.
        let port = if web { port } else { None };
        if !web && host_port.contains(':') {
            host_port.split_once(':')?.1.parse::<u16>().ok()?;
        }
        return Some(Parts {
            host: finish_host(host, port, default_port)?,
            path,
        });
    }
    if url.contains("://") {
        return None;
    }
    // Sem esquema: `host`, `host:porta` ou scp `[usuario@]host:caminho`.
    let first = url.split('/').next().unwrap_or(url);
    match first.split_once(':') {
        None if instance => Some(Parts {
            host: finish_host(first.rsplit('@').next()?, None, Some(443))?,
            path: &url[first.len()..],
        }),
        None => None,
        Some((left, after)) => {
            let host = left.rsplit('@').next()?;
            if instance && !after.is_empty() && after.bytes().all(|b| b.is_ascii_digit()) {
                return Some(Parts {
                    host: finish_host(host, Some(after), Some(443))?,
                    path: &url[first.len()..],
                });
            }
            // scp: o que vem depois dos dois-pontos é caminho, não porta. Um host
            // de 1 caractere seria letra de unidade do Windows (`C:/x/y`).
            if host.len() < 2 || (instance && !url.contains('/')) {
                return None;
            }
            Some(Parts {
                host: finish_host(host, None, None)?,
                path: &url[left.len() + 1..],
            })
        }
    }
}

/// Aceita um host puro (`host`, `host:8443`), uma URL web ou um remoto git
/// (`git@host:grupo/repo.git`); ignora credencial, caminho, consulta e fragmento.
pub fn parse_instance_input(input: &str) -> Option<InstanceHost> {
    split_url(input, true).map(|p| InstanceHost { host: p.host })
}

fn valid_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s != "-"
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// Aceita `https://host/dono/repo(.git)`, `git@host:dono/repo(.git)` e
/// `ssh://git@host(:porta)/dono/repo(.git)`. Credenciais na URL são ignoradas.
/// No GitLab o caminho pode ter subgrupos (até 21 segmentos); no GitHub
/// (github.com e GHE.com) são exatamente dois.
pub fn parse_remote(url: &str) -> Option<RemoteRef> {
    let Parts { host, path } = split_url(url, false)?;
    let mut path: Vec<String> = path
        .trim_matches('/')
        .split('/')
        .map(str::to_owned)
        .collect();
    let last = path.last_mut()?;
    if let Some(stripped) = last.strip_suffix(".git") {
        *last = stripped.to_owned();
    }
    if path.len() < 2 || path.len() > MAX_SEGMENTS || !path.iter().all(|s| valid_segment(s)) {
        return None;
    }
    let hostname = host.split(':').next().unwrap_or(&host);
    if Provider::from_host(hostname) == Some(Provider::GitHub) && path.len() != 2 {
        return None;
    }
    Some(RemoteRef::new(&host, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gh(owner: &str, name: &str) -> Option<RemoteRef> {
        Some(RemoteRef::new(
            "github.com",
            vec![owner.into(), name.into()],
        ))
    }

    fn parsed(url: &str) -> RemoteRef {
        parse_remote(url).unwrap_or_else(|| panic!("deveria aceitar {url}"))
    }

    fn path(r: &RemoteRef) -> Vec<&str> {
        r.path.iter().map(String::as_str).collect()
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
            "git+ssh://git@github.com/bncgabriel/Arauto",
            "https://GitHub.com/bncgabriel/Arauto/",
        ] {
            assert_eq!(parse_remote(url), gh("bncgabriel", "Arauto"), "{url}");
        }
    }

    #[test]
    fn gitlab_subgroups() {
        let r = parsed("git@gitlab.com:grupo/sub/projeto.git");
        assert_eq!(path(&r), ["grupo", "sub", "projeto"]);
        assert_eq!(r.owner, "grupo/sub");
        assert_eq!(r.name, "projeto");
        assert_eq!(r.provider(), Some(Provider::GitLab));
        assert_eq!(r.full_path(), "grupo/sub/projeto");

        let many = |n: usize| format!("https://gitlab.com/{}", vec!["a"; n].join("/"));
        assert!(parse_remote(&many(21)).is_some());
        assert!(parse_remote(&many(22)).is_none());

        // Host desconhecido: 3 segmentos só existem no GitLab; 2 segmentos não dizem nada.
        assert_eq!(
            parsed("https://git.empresa.com/a/b/c").provider(),
            Some(Provider::GitLab)
        );
        assert_eq!(parsed("https://git.empresa.com/a/b").provider(), None);
    }

    #[test]
    fn github_hosts_need_exactly_two_segments() {
        for url in [
            "https://github.com/a/b/c",
            "https://acme.ghe.com/a/b/c",
            "git@github.com:a/b/c.git",
        ] {
            assert_eq!(parse_remote(url), None, "{url}");
        }
    }

    #[test]
    fn ghe_com_forms() {
        for url in [
            "https://acme.ghe.com/org/repo.git",
            "acme@acme.ghe.com:org/repo.git",
            "ssh://acme@acme.ghe.com/org/repo",
        ] {
            let r = parsed(url);
            assert_eq!(r.host, "acme.ghe.com", "{url}");
            assert_eq!(path(&r), ["org", "repo"], "{url}");
            assert_eq!(r.provider(), Some(Provider::GitHub), "{url}");
            assert!(r.is_github());
        }
        for host in ["evil.ghe.com.attacker.io", "a.b.ghe.com", "ghe.com"] {
            let r = parsed(&format!("https://{host}/org/repo"));
            assert_eq!(r.provider(), None, "{host}");
        }
    }

    #[test]
    fn ports() {
        assert_eq!(parsed("https://host.dev:8443/g/p").host, "host.dev:8443");
        assert_eq!(parsed("https://host.dev:443/g/p").host, "host.dev");
        assert_eq!(parsed("http://host.dev:80/g/p").host, "host.dev");
        assert_eq!(parsed("http://host.dev:8080/g/p").host, "host.dev:8080");
        assert_eq!(parsed("ssh://git@host.dev:2222/g/p").host, "host.dev");
        assert_eq!(parsed("ssh://git@host.dev:22/g/p").host, "host.dev");
        assert_eq!(parse_remote("https://host.dev:abc/g/p"), None);
        assert_eq!(parse_remote("https://host.dev:99999/g/p"), None);
        assert_eq!(parse_remote("ssh://git@host.dev:abc/g/p"), None);
    }

    #[test]
    fn alternate_ssh_hosts() {
        assert_eq!(
            parsed("ssh://git@ssh.github.com:443/a/b").host,
            "github.com"
        );
        assert_eq!(
            parsed("ssh://git@altssh.gitlab.com:443/a/b").host,
            "gitlab.com"
        );
    }

    #[test]
    fn rejects_unsupported() {
        for url in [
            "",
            "/tmp/repo",
            "../linear",
            "file:///tmp/repo",
            "https://github.com/so-dono",
            "https://github.com/a/../b",
            "https://github.com/a/b%2Fc",
            "https://github.com/a//b",
            "https://github.com/a/b?x=1",
            "https://github.com/a/b#y",
            "https://gitlab.com/g/p/-/tree/main",
            "https://[::1]/a/b",
            "https://a..b/x/y",
            "https://.a/x/y",
            "https://host.dev",
            "https://host.dev/.git",
            "C:/Users/x/repo",
            "C:\\x\\y",
        ] {
            assert_eq!(parse_remote(url), None, "{url}");
        }
    }

    #[test]
    fn provider_of_remote() {
        assert_eq!(
            parsed("git@github.com:a/b.git").provider(),
            Some(Provider::GitHub)
        );
        assert_eq!(
            parsed("git@gitlab.com:a/b.git").provider(),
            Some(Provider::GitLab)
        );
        assert!(!parsed("git@gitlab.com:a/b.git").is_github());
        let r = parsed("https://ghes.empresa.com/a/b").with_provider(Some(Provider::GitHub));
        assert!(r.is_github());
    }

    #[test]
    fn owner_name_path_invariants() {
        for url in [
            "https://github.com/a/b.git",
            "git@gitlab.com:g/s/p.git",
            "https://host.dev:8443/x/y/z/w",
        ] {
            let r = parsed(url);
            assert_eq!(format!("{}/{}", r.owner, r.name), r.full_path(), "{url}");
        }
    }

    #[test]
    fn instance_input() {
        for (input, host) in [
            ("gitlab.empresa.com", "gitlab.empresa.com"),
            ("  GitLab.Empresa.com  ", "gitlab.empresa.com"),
            ("host.dev:8443", "host.dev:8443"),
            ("https://host.dev", "host.dev"),
            ("https://host.dev/qualquer/coisa?x=1#y", "host.dev"),
            ("https://host.dev:8443/g/p.git", "host.dev:8443"),
            ("https://user:segredo@host.dev/g/p", "host.dev"),
            ("git@host.dev:grupo/repo.git", "host.dev"),
            ("acme@acme.ghe.com:org/repo.git", "acme.ghe.com"),
            ("ssh://git@host.dev:2222/g/p", "host.dev"),
            ("http://host.dev/", "host.dev"),
            ("ssh://git@ssh.github.com:443/a/b", "github.com"),
        ] {
            assert_eq!(
                parse_instance_input(input),
                Some(InstanceHost { host: host.into() }),
                "{input}"
            );
        }
        for input in [
            "",
            "   ",
            "não válido",
            "C:\\x\\y",
            "https://[::1]/",
            "host:abc",
            "host:99999",
            "a b.com",
            "file:///tmp/x",
            "https://",
        ] {
            assert_eq!(parse_instance_input(input), None, "{input}");
        }
    }
}
