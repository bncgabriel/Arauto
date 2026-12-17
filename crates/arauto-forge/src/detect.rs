//! Descobre qual provedor (e qual versão) responde num host: GitHub.com,
//! GHE.com, GitHub Enterprise Server ou GitLab.

use std::time::Duration;

use arauto_core::AppError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::types::{Capabilities, Provider};

/// Que tipo de instância é.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InstanceKind {
    GithubCom,
    GheCom,
    Ghes,
    GitlabCom,
    GitlabSelfManaged,
    Unknown,
}

/// Instância reconhecida (ou não) a partir de um endereço.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Instance {
    pub kind: InstanceKind,
    /// `None` só quando `kind` é `Unknown`.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub provider: Option<Provider>,
    pub host: String,
    /// `None` só quando `kind` é `Unknown`.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub api_base: Option<String>,
    /// `3.19.1`, `17.8.1`...; `None` quando não se sabe.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub version: Option<String>,
    pub capabilities: Capabilities,
    /// Por que não foi reconhecida; só quando `kind` é `Unknown`.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub message: Option<String>,
}

/// Versão `major.minor`; o resto não muda nenhum recurso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
}

impl Version {
    /// `17.8.1-ee`, `3.19`, `v3.19.1`: lê `major.minor` do começo; sem os dois, `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_start_matches('v');
        let mut parts = text.splitn(3, '.');
        let major = parts.next()?;
        let minor = parts.next()?;
        let digits = |s: &str| -> Option<u32> {
            let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            s[..end].parse().ok()
        };
        // `major` precisa ser só número; `minor` pode vir seguido de `-pre` etc.
        major.bytes().all(|b| b.is_ascii_digit()).then_some(())?;
        Some(Self {
            major: major.parse().ok()?,
            minor: digits(minor)?,
        })
    }
}

/// Base da API REST do GitHub para um host (github.com, GHE.com ou GHES).
pub fn api_base_for_host(host: &str) -> String {
    match guess_kind(host) {
        Some(InstanceKind::GithubCom) => "https://api.github.com".to_owned(),
        Some(InstanceKind::GheCom) => format!("https://api.{host}"),
        _ => format!("https://{host}/api/v3"),
    }
}

/// O que se sabe só pelo nome do host, sem rede.
pub fn guess_kind(host: &str) -> Option<InstanceKind> {
    match (Provider::from_host(host)?, host) {
        (Provider::GitHub, "github.com") => Some(InstanceKind::GithubCom),
        (Provider::GitHub, _) => Some(InstanceKind::GheCom),
        (Provider::GitLab, _) => Some(InstanceKind::GitlabCom),
    }
}

/// O que a instância suporta, pela versão. Sem versão, GitLab auto-hospedado
/// não promete nada que dependa dela.
pub fn capabilities_for(kind: InstanceKind, version: Option<Version>) -> Capabilities {
    let github = Provider::GitHub.capabilities();
    let gitlab = |device_flow, merge_after| Capabilities {
        draft: true,
        auto_merge: true,
        merge_after,
        reviewers_teams: false,
        device_flow,
    };
    match kind {
        InstanceKind::GithubCom => github,
        // O Arauto não tem OAuth app registrado em instâncias próprias.
        InstanceKind::GheCom | InstanceKind::Ghes => Capabilities {
            device_flow: false,
            ..github
        },
        InstanceKind::GitlabCom => gitlab(true, true),
        InstanceKind::GitlabSelfManaged => gitlab(
            version.is_some_and(|v| {
                v >= Version {
                    major: 17,
                    minor: 1,
                }
            }),
            version.is_some_and(|v| {
                v >= Version {
                    major: 17,
                    minor: 8,
                }
            }),
        ),
        InstanceKind::Unknown => Capabilities {
            draft: false,
            auto_merge: false,
            merge_after: false,
            reviewers_teams: false,
            device_flow: false,
        },
    }
}

fn instance(kind: InstanceKind, host: &str, api_base: String, version: Option<String>) -> Instance {
    let provider = match kind {
        InstanceKind::GitlabCom | InstanceKind::GitlabSelfManaged => Provider::GitLab,
        _ => Provider::GitHub,
    };
    let parsed = version.as_deref().and_then(Version::parse);
    Instance {
        kind,
        provider: Some(provider),
        host: host.to_owned(),
        api_base: Some(api_base),
        version,
        capabilities: capabilities_for(kind, parsed),
        message: None,
    }
}

fn unknown(host: &str, message: impl Into<String>) -> Instance {
    Instance {
        kind: InstanceKind::Unknown,
        provider: None,
        host: host.to_owned(),
        api_base: None,
        version: None,
        capabilities: capabilities_for(InstanceKind::Unknown, None),
        message: Some(message.into()),
    }
}

/// Resposta de uma sondagem: status e corpo, se for JSON.
struct Reply {
    status: u16,
    json: Option<serde_json::Value>,
}

impl Reply {
    fn field(&self, name: &str) -> Option<&serde_json::Value> {
        self.json.as_ref()?.as_object()?.get(name)
    }

    fn is_object(&self) -> bool {
        self.json.as_ref().is_some_and(serde_json::Value::is_object)
    }
}

/// Casou com GHES? `Some(versão)` (que pode ser `None`) quando sim.
fn match_ghes(r: &Reply) -> Option<Option<String>> {
    match r.status {
        200 => match r.field("installed_version").and_then(|v| v.as_str()) {
            Some(v) => Some(Some(v.to_owned())),
            None => r.field("verifiable_password_authentication").map(|_| None),
        },
        // GHES em modo privado: pede login até para o `/meta`.
        401 => r.field("documentation_url").map(|_| None),
        _ => None,
    }
}

/// Casou com GitLab? O `/version` exige login: 401 com a mensagem do GitLab já basta.
fn match_gitlab(r: &Reply) -> Option<Option<String>> {
    match r.status {
        200 => r
            .field("version")
            .and_then(|v| v.as_str())
            .map(|v| Some(v.to_owned())),
        401 => (r.field("message").and_then(|v| v.as_str()) == Some("401 Unauthorized"))
            .then_some(None),
        _ => None,
    }
}

const NOT_RECOGNISED: &str = "O endereço respondeu, mas não parece GitHub nem GitLab";

pub struct Detector {
    http: reqwest::Client,
    timeout: Duration,
    base: Option<String>,
}

impl Detector {
    pub fn new() -> Result<Self, AppError> {
        Ok(Self {
            http: crate::net::http_client()?,
            timeout: Duration::from_secs(8),
            base: None,
        })
    }

    /// Manda todas as sondas para `base` (servidor falso), mantendo o caminho.
    pub fn for_tests(base: &str, timeout: Duration) -> Self {
        Self {
            http: reqwest::Client::new(),
            timeout,
            base: Some(base.trim_end_matches('/').to_owned()),
        }
    }

    fn url(&self, authority: &str, path: &str) -> String {
        match &self.base {
            Some(base) => format!("{base}{path}"),
            None => format!("https://{authority}{path}"),
        }
    }

    /// GET sem credencial; devolve a resposta ou o motivo da falha.
    async fn get(&self, url: String) -> Result<Reply, String> {
        let resp = self
            .http
            .get(url)
            .timeout(self.timeout)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| crate::net::describe(&e))?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|e| crate::net::describe(&e))?;
        Ok(Reply {
            status,
            json: serde_json::from_slice(&bytes).ok(),
        })
    }

    /// Reconhece a instância do endereço. Nunca falha: o que não se reconhece
    /// volta como `Unknown`, com a razão em `message`.
    pub async fn detect(&self, input: &str) -> Instance {
        let Some(found) = crate::remote::parse_instance_input(input) else {
            return unknown("", "Endereço inválido");
        };
        let host = found.host;
        match guess_kind(&host) {
            Some(InstanceKind::GithubCom) => {
                return instance(
                    InstanceKind::GithubCom,
                    &host,
                    api_base_for_host(&host),
                    None,
                );
            }
            Some(InstanceKind::GitlabCom) => {
                return instance(
                    InstanceKind::GitlabCom,
                    &host,
                    format!("https://{host}/api/v4"),
                    None,
                );
            }
            Some(InstanceKind::GheCom) => {
                let api = api_base_for_host(&host);
                return match self.get(self.url(&format!("api.{host}"), "/meta")).await {
                    Ok(r) if r.status == 200 && r.is_object() => {
                        instance(InstanceKind::GheCom, &host, api, None)
                    }
                    Ok(_) => unknown(&host, NOT_RECOGNISED),
                    Err(e) => unknown(&host, format!("Não foi possível falar com {host}: {e}")),
                };
            }
            _ => {}
        }
        let (meta, version) = tokio::join!(
            self.get(self.url(&host, "/api/v3/meta")),
            self.get(self.url(&host, "/api/v4/version")),
        );
        if let Some(v) = meta.as_ref().ok().and_then(match_ghes) {
            return instance(InstanceKind::Ghes, &host, api_base_for_host(&host), v);
        }
        if let Some(v) = version.as_ref().ok().and_then(match_gitlab) {
            return instance(
                InstanceKind::GitlabSelfManaged,
                &host,
                format!("https://{host}/api/v4"),
                v,
            );
        }
        match (meta, version) {
            (Err(e), _) | (_, Err(e)) => {
                unknown(&host, format!("Não foi possível falar com {host}: {e}"))
            }
            _ => unknown(&host, NOT_RECOGNISED),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    const T: Duration = Duration::from_millis(250);

    fn v(major: u32, minor: u32) -> Option<Version> {
        Some(Version { major, minor })
    }

    #[test]
    fn version_parse_and_order() {
        assert_eq!(Version::parse("17.8.1-ee"), v(17, 8));
        assert_eq!(Version::parse("17.1.0-pre"), v(17, 1));
        assert_eq!(Version::parse("3.19"), v(3, 19));
        assert_eq!(Version::parse("v3.19.1"), v(3, 19));
        assert_eq!(Version::parse("17"), None);
        assert_eq!(Version::parse("lixo"), None);
        assert_eq!(Version::parse(""), None);
        assert!(Version::parse("17.10").unwrap() > Version::parse("17.8").unwrap());
    }

    #[test]
    fn capabilities_by_version() {
        use InstanceKind::*;
        let c = |k, ver| capabilities_for(k, ver);
        // GitLab auto-hospedado: device grant ≥ 17.1, merge_after ≥ 17.8.
        assert!(!c(GitlabSelfManaged, v(17, 0)).device_flow);
        assert!(c(GitlabSelfManaged, v(17, 1)).device_flow);
        assert!(!c(GitlabSelfManaged, v(17, 1)).merge_after);
        assert!(!c(GitlabSelfManaged, v(17, 7)).merge_after);
        assert!(c(GitlabSelfManaged, v(17, 8)).merge_after);
        assert!(c(GitlabSelfManaged, v(17, 10)).merge_after);
        assert!(c(GitlabSelfManaged, v(18, 0)).device_flow);
        let unknown_version = c(GitlabSelfManaged, None);
        assert!(!unknown_version.device_flow && !unknown_version.merge_after);
        assert!(unknown_version.draft && unknown_version.auto_merge);
        assert!(!unknown_version.reviewers_teams);
        // GitLab.com é sempre a versão mais recente.
        let com = c(GitlabCom, None);
        assert!(com.device_flow && com.merge_after);
        // GHES: base do GitHub, sem login pelo navegador.
        let ghes = c(Ghes, v(3, 19));
        let base = Provider::GitHub.capabilities();
        assert_eq!(
            ghes,
            Capabilities {
                device_flow: false,
                ..base
            }
        );
        assert_eq!(c(Ghes, None), ghes);
        assert!(!ghes.merge_after && ghes.draft && ghes.auto_merge);
        assert_eq!(c(GheCom, None), ghes);
        assert_eq!(c(GithubCom, None), base);
        // Desconhecido: nada.
        let none = c(Unknown, None);
        assert!(!none.draft && !none.auto_merge && !none.merge_after);
        assert!(!none.reviewers_teams && !none.device_flow);
    }

    #[test]
    fn api_base_for_host_cases() {
        assert_eq!(api_base_for_host("github.com"), "https://api.github.com");
        assert_eq!(
            api_base_for_host("acme.ghe.com"),
            "https://api.acme.ghe.com"
        );
        assert_eq!(
            api_base_for_host("ghes.empresa.com"),
            "https://ghes.empresa.com/api/v3"
        );
        assert_eq!(
            api_base_for_host("ghes.empresa.com:8443"),
            "https://ghes.empresa.com:8443/api/v3"
        );
    }

    #[test]
    fn guess_kind_is_offline_and_strict() {
        assert_eq!(guess_kind("github.com"), Some(InstanceKind::GithubCom));
        assert_eq!(guess_kind("acme.ghe.com"), Some(InstanceKind::GheCom));
        assert_eq!(guess_kind("gitlab.com"), Some(InstanceKind::GitlabCom));
        for host in ["git.empresa.com", "evil.ghe.com.attacker.io", "a.b.ghe.com"] {
            assert_eq!(guess_kind(host), None, "{host}");
        }
    }

    async fn serve(p: &str, status: u16, body: serde_json::Value, server: &MockServer) {
        Mock::given(method("GET"))
            .and(path(p))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(server)
            .await;
    }

    async fn detect(server: &MockServer, input: &str) -> Instance {
        Detector::for_tests(&server.uri(), T).detect(input).await
    }

    #[tokio::test]
    async fn known_hosts_need_no_network() {
        let server = MockServer::start().await;
        Mock::given(wiremock::matchers::any())
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&server)
            .await;
        let gh = detect(&server, "https://github.com/a/b").await;
        assert_eq!(gh.kind, InstanceKind::GithubCom);
        assert_eq!(gh.provider, Some(Provider::GitHub));
        assert_eq!(gh.api_base.as_deref(), Some("https://api.github.com"));
        let gl = detect(&server, "git@gitlab.com:g/s/p.git").await;
        assert_eq!(gl.kind, InstanceKind::GitlabCom);
        assert_eq!(gl.provider, Some(Provider::GitLab));
        assert_eq!(gl.api_base.as_deref(), Some("https://gitlab.com/api/v4"));
        assert!(gl.capabilities.merge_after);
    }

    #[tokio::test]
    async fn ghes_meta_reads_installed_version() {
        let server = MockServer::start().await;
        serve(
            "/api/v3/meta",
            200,
            json!({"installed_version": "3.19", "verifiable_password_authentication": true}),
            &server,
        )
        .await;
        let i = detect(&server, "https://ghes.empresa.com").await;
        assert_eq!(i.kind, InstanceKind::Ghes);
        assert_eq!(i.provider, Some(Provider::GitHub));
        assert_eq!(i.version.as_deref(), Some("3.19"));
        assert_eq!(i.host, "ghes.empresa.com");
        assert_eq!(
            i.api_base.as_deref(),
            Some("https://ghes.empresa.com/api/v3")
        );
        assert_eq!(i.message, None);
        assert!(!i.capabilities.device_flow && i.capabilities.draft);
    }

    #[tokio::test]
    async fn ghes_private_mode_is_recognised_without_version() {
        let server = MockServer::start().await;
        serve(
            "/api/v3/meta",
            401,
            json!({"message": "Requires authentication",
                   "documentation_url": "https://docs.github.com/enterprise-server@3.19/rest"}),
            &server,
        )
        .await;
        let i = detect(&server, "ghes.empresa.com").await;
        assert_eq!(i.kind, InstanceKind::Ghes);
        assert_eq!(i.version, None);
    }

    #[tokio::test]
    async fn ghe_com_uses_the_api_subdomain_meta() {
        let server = MockServer::start().await;
        serve(
            "/meta",
            200,
            json!({"verifiable_password_authentication": false}),
            &server,
        )
        .await;
        let i = detect(&server, "acme@acme.ghe.com:org/repo.git").await;
        assert_eq!(i.kind, InstanceKind::GheCom);
        assert_eq!(i.provider, Some(Provider::GitHub));
        assert_eq!(i.host, "acme.ghe.com");
        assert_eq!(i.api_base.as_deref(), Some("https://api.acme.ghe.com"));

        let missing = MockServer::start().await;
        let i = detect(&missing, "acme.ghe.com").await;
        assert_eq!(i.kind, InstanceKind::Unknown);
        assert!(i.message.is_some_and(|m| !m.is_empty()));
    }

    #[tokio::test]
    async fn gitlab_version_with_and_without_login() {
        let server = MockServer::start().await;
        serve(
            "/api/v4/version",
            200,
            json!({"version": "17.8.1-ee", "revision": "abc"}),
            &server,
        )
        .await;
        let i = detect(&server, "https://git.empresa.com/grupo/projeto").await;
        assert_eq!(i.kind, InstanceKind::GitlabSelfManaged);
        assert_eq!(i.provider, Some(Provider::GitLab));
        assert_eq!(i.version.as_deref(), Some("17.8.1-ee"));
        assert_eq!(
            i.api_base.as_deref(),
            Some("https://git.empresa.com/api/v4")
        );
        assert!(i.capabilities.merge_after && i.capabilities.device_flow);

        let locked = MockServer::start().await;
        serve(
            "/api/v4/version",
            401,
            json!({"message": "401 Unauthorized"}),
            &locked,
        )
        .await;
        let i = detect(&locked, "git.empresa.com").await;
        assert_eq!(i.kind, InstanceKind::GitlabSelfManaged);
        assert_eq!(i.version, None);
        assert!(!i.capabilities.merge_after && !i.capabilities.device_flow);
    }

    #[tokio::test]
    async fn github_wins_when_both_probes_match() {
        let server = MockServer::start().await;
        serve(
            "/api/v3/meta",
            200,
            json!({"installed_version": "3.19.1"}),
            &server,
        )
        .await;
        serve(
            "/api/v4/version",
            200,
            json!({"version": "17.8.1"}),
            &server,
        )
        .await;
        assert_eq!(detect(&server, "x.dev").await.kind, InstanceKind::Ghes);
    }

    #[tokio::test]
    async fn unknown_hosts_get_a_message() {
        let not_found = MockServer::start().await; // 404 em tudo
        let html = MockServer::start().await;
        for p in ["/api/v3/meta", "/api/v4/version"] {
            Mock::given(method("GET"))
                .and(path(p))
                .respond_with(
                    ResponseTemplate::new(200)
                        .insert_header("content-type", "text/html")
                        .set_body_string("<html>entrar</html>"),
                )
                .mount(&html)
                .await;
        }
        let other = MockServer::start().await;
        serve("/api/v3/meta", 200, json!({"outra": "coisa"}), &other).await;
        serve(
            "/api/v4/version",
            401,
            json!({"error": "nao sou gitlab"}),
            &other,
        )
        .await;
        for server in [&not_found, &html, &other] {
            let i = detect(server, "intranet.empresa.com").await;
            assert_eq!(i.kind, InstanceKind::Unknown);
            assert_eq!(i.provider, None);
            assert_eq!(i.api_base, None);
            assert_eq!(
                i.capabilities,
                capabilities_for(InstanceKind::Unknown, None)
            );
            let m = i.message.expect("mensagem");
            assert!(m.contains("não parece GitHub nem GitLab"), "{m}");
        }
    }

    #[tokio::test]
    async fn timeout_does_not_hang() {
        let server = MockServer::start().await;
        Mock::given(wiremock::matchers::any())
            .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(5)))
            .mount(&server)
            .await;
        let t = Instant::now();
        let i = detect(&server, "lento.empresa.com").await;
        assert!(
            t.elapsed() < T * 2 + Duration::from_millis(500),
            "{:?}",
            t.elapsed()
        );
        assert_eq!(i.kind, InstanceKind::Unknown);
        assert!(i.message.unwrap().contains("tempo esgotado"));
    }

    #[tokio::test]
    async fn connection_refused_is_unknown() {
        // Porta que acabou de ser liberada: ninguém escuta nela.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let uri = format!("http://127.0.0.1:{port}");
        let i = Detector::for_tests(&uri, T)
            .detect("fora.empresa.com")
            .await;
        assert_eq!(i.kind, InstanceKind::Unknown);
        let m = i.message.unwrap();
        assert!(m.contains("Não foi possível falar com"), "{m}");
    }

    #[tokio::test]
    async fn probes_run_once_without_credentials() {
        let server = MockServer::start().await;
        serve("/api/v3/meta", 404, json!({}), &server).await;
        serve(
            "/api/v4/version",
            200,
            json!({"version": "17.0.0"}),
            &server,
        )
        .await;
        let i = detect(&server, "https://zeca:SEGREDO123@git.empresa.com/g/p.git").await;
        assert_eq!(i.kind, InstanceKind::GitlabSelfManaged);
        let reqs = server.received_requests().await.unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(
            reqs.iter()
                .all(|r| !r.headers.contains_key("authorization"))
        );
        let dumped = serde_json::to_string(&i).unwrap();
        assert!(!dumped.contains("SEGREDO123") && !dumped.contains("zeca"));
    }

    #[tokio::test]
    async fn invalid_input_makes_no_request() {
        let server = MockServer::start().await;
        for input in ["não válido", "https://zeca:SEGREDO123@[::1]/", "host:abc"] {
            let i = detect(&server, input).await;
            assert_eq!(i.kind, InstanceKind::Unknown, "{input}");
            assert_eq!(i.message.as_deref(), Some("Endereço inválido"), "{input}");
            // Nada do que foi digitado (credencial incluída) entra no resultado.
            assert_eq!(i.host, "", "{input}");
        }
        assert!(server.received_requests().await.unwrap().is_empty());
    }
}
