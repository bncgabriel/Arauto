//! Cliente da API REST do GitHub.

use std::time::Duration;

use arauto_core::{AppError, ErrorCode};
use reqwest::{Method, StatusCode, header};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::types::{AccountRepo, ForgeAccount};

/// Cliente autenticado com um token. O token nunca aparece em logs nem em erros.
pub struct GitHub {
    http: reqwest::Client,
    api: String,
    host: String,
    token: String,
}

impl std::fmt::Debug for GitHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHub")
            .field("api", &self.api)
            .finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct User {
    login: String,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Repo {
    full_name: String,
    description: Option<String>,
    private: bool,
    visibility: Option<String>,
    clone_url: String,
    ssh_url: String,
    pushed_at: Option<String>,
    updated_at: String,
}

#[derive(Deserialize)]
struct ApiError {
    message: String,
}

impl GitHub {
    /// `host` é `github.com`; a API fica em `api.github.com`.
    pub fn new(host: &str, token: &str) -> Result<Self, AppError> {
        let api = if host == "github.com" {
            "https://api.github.com".to_owned()
        } else {
            format!("https://{host}/api/v3")
        };
        Self::with_api(host, &api, token)
    }

    /// Com a URL da API explícita (testes contra um servidor falso).
    pub fn with_api(host: &str, api: &str, token: &str) -> Result<Self, AppError> {
        let token = token.trim();
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(AppError::new(
                ErrorCode::Auth,
                "Token vazio ou com caracteres inválidos",
            ));
        }
        let http = reqwest::Client::builder()
            .user_agent(concat!("Arauto/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| AppError::new(ErrorCode::Network, format!("Cliente HTTP: {e}")))?;
        Ok(Self {
            http,
            api: api.trim_end_matches('/').to_owned(),
            host: host.to_owned(),
            token: token.to_owned(),
        })
    }

    /// Conta dona do token; serve para validar o token ao conectar.
    pub async fn user(&self) -> Result<ForgeAccount, AppError> {
        let u: User = self.request(Method::GET, "/user").await?;
        Ok(ForgeAccount {
            host: self.host.clone(),
            login: u.login,
            name: u.name.filter(|n| !n.is_empty()),
        })
    }

    /// Repositórios a que a conta tem acesso, do mais recente ao mais antigo
    /// (só a primeira página, até 100).
    pub async fn repos(&self) -> Result<Vec<AccountRepo>, AppError> {
        let repos: Vec<Repo> = self
            .request(
                Method::GET,
                "/user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member",
            )
            .await?;
        Ok(repos
            .into_iter()
            .map(|r| AccountRepo {
                full_name: r.full_name,
                description: r.description.filter(|d| !d.is_empty()),
                visibility: r
                    .visibility
                    .unwrap_or_else(|| if r.private { "private" } else { "public" }.to_owned()),
                clone_url: r.clone_url,
                ssh_url: r.ssh_url,
                updated_at: r.pushed_at.unwrap_or(r.updated_at),
            })
            .collect())
    }

    async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
    ) -> Result<T, AppError> {
        let resp = self
            .http
            .request(method, format!("{}{path}", self.api))
            .bearer_auth(&self.token)
            .header(header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(network)?;
        let status = resp.status();
        if status.is_success() {
            return resp.json().await.map_err(network);
        }
        let rate_limited = resp
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|v| v == "0");
        let message = resp
            .json::<ApiError>()
            .await
            .map(|e| e.message)
            .unwrap_or_default();
        Err(api_error(status, rate_limited, &message))
    }
}

fn network(e: reqwest::Error) -> AppError {
    // Sem a URL: ela não tem segredo, mas a mensagem fica mais limpa.
    AppError::new(
        ErrorCode::Network,
        format!("Não foi possível falar com o GitHub: {}", e.without_url()),
    )
    .with_action("Verifique a conexão e o proxy e tente de novo")
}

fn api_error(status: StatusCode, rate_limited: bool, message: &str) -> AppError {
    match status {
        StatusCode::UNAUTHORIZED => AppError::new(ErrorCode::Auth, "O GitHub recusou o token")
            .with_action(
                "O token pode ter expirado ou sido revogado; gere outro e conecte de novo",
            ),
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS if rate_limited => {
            AppError::new(ErrorCode::Forge, "Limite de requisições do GitHub atingido")
                .with_action("Espere alguns minutos e tente de novo")
        }
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => {
            AppError::new(ErrorCode::Auth, format!("Sem acesso no GitHub: {message}"))
                .with_action("Confira se o token dá acesso a este repositório")
        }
        _ => AppError::new(
            ErrorCode::Forge,
            format!("O GitHub respondeu {}: {message}", status.as_u16()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn user_sends_token_and_reads_login() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/user"))
            .and(header("authorization", "Bearer tok123"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"login": "octo", "name": "Octo Cat"})),
            )
            .expect(1)
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), " tok123\n").unwrap();
        let acc = gh.user().await.unwrap();
        assert_eq!(acc.login, "octo");
        assert_eq!(acc.name.as_deref(), Some("Octo Cat"));
        assert_eq!(acc.host, "github.com");
    }

    #[tokio::test]
    async fn repos_lists_visibility_and_last_push() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/user/repos"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"full_name": "octo/app", "description": "", "private": true,
                 "clone_url": "https://github.com/octo/app.git",
                 "ssh_url": "git@github.com:octo/app.git",
                 "pushed_at": "2026-12-01T10:00:00Z", "updated_at": "2026-11-01T10:00:00Z"},
                {"full_name": "org/lib", "description": "Uma lib", "private": false,
                 "visibility": "internal", "clone_url": "https://github.com/org/lib.git",
                 "ssh_url": "git@github.com:org/lib.git", "pushed_at": null,
                 "updated_at": "2026-10-01T10:00:00Z"}
            ])))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let repos = gh.repos().await.unwrap();
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].visibility, "private");
        assert_eq!(repos[0].description, None);
        assert_eq!(repos[0].updated_at, "2026-12-01T10:00:00Z");
        assert_eq!(repos[1].visibility, "internal");
        assert_eq!(repos[1].updated_at, "2026-10-01T10:00:00Z");
    }

    #[tokio::test]
    async fn maps_errors_without_leaking_token() {
        let server = MockServer::start().await;
        Mock::given(path("/user"))
            .respond_with(
                ResponseTemplate::new(401)
                    .set_body_json(serde_json::json!({"message": "Bad credentials"})),
            )
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "segredo-xyz").unwrap();
        let err = gh.user().await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Auth);
        assert!(!format!("{err:?}").contains("segredo-xyz"));
        assert!(!format!("{gh:?}").contains("segredo-xyz"));

        assert!(GitHub::new("github.com", "  ").is_err());
        assert!(GitHub::new("github.com", "abc\ndef").is_err());
    }

    #[tokio::test]
    async fn rate_limit_is_reported() {
        let server = MockServer::start().await;
        Mock::given(path("/user"))
            .respond_with(
                ResponseTemplate::new(403)
                    .insert_header("x-ratelimit-remaining", "0")
                    .set_body_json(serde_json::json!({"message": "API rate limit exceeded"})),
            )
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "t").unwrap();
        let err = gh.user().await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Forge);
        assert!(err.message.contains("Limite"));
    }
}
