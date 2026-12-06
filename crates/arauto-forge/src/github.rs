//! Cliente da API REST do GitHub.

use std::time::Duration;

use arauto_core::{AppError, ErrorCode};
use reqwest::{Method, StatusCode, header};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::types::{
    AccountRepo, ForgeAccount, Issue, IssueOptions, IssueState, Label, Milestone, NewIssue,
};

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
struct Login {
    login: String,
}

#[derive(Deserialize)]
struct ApiLabel {
    name: String,
    #[serde(default)]
    color: String,
}

#[derive(Deserialize)]
struct ApiMilestone {
    number: u32,
    title: String,
}

#[derive(Deserialize)]
struct ApiIssue {
    number: u32,
    title: String,
    body: Option<String>,
    user: Option<Login>,
    state: String,
    #[serde(default)]
    labels: Vec<ApiLabel>,
    #[serde(default)]
    assignees: Vec<Login>,
    milestone: Option<ApiMilestone>,
    #[serde(default)]
    comments: u32,
    html_url: String,
    created_at: String,
    /// Presente quando o item é um pull request (a API de issues lista os dois).
    pull_request: Option<serde_json::Value>,
}

impl From<ApiIssue> for Issue {
    fn from(i: ApiIssue) -> Self {
        Issue {
            number: i.number,
            title: i.title,
            body: i.body.unwrap_or_default(),
            author: i.user.map(|u| u.login).unwrap_or_default(),
            state: i.state,
            labels: i.labels.into_iter().map(Label::from).collect(),
            assignees: i.assignees.into_iter().map(|a| a.login).collect(),
            milestone: i.milestone.map(Milestone::from),
            comments: i.comments,
            url: i.html_url,
            created_at: i.created_at,
        }
    }
}

impl From<ApiLabel> for Label {
    fn from(l: ApiLabel) -> Self {
        Label {
            name: l.name,
            color: l.color,
        }
    }
}

impl From<ApiMilestone> for Milestone {
    fn from(m: ApiMilestone) -> Self {
        Milestone {
            number: m.number,
            title: m.title,
        }
    }
}

#[derive(Serialize)]
struct Assignees<'a> {
    assignees: [&'a str; 1],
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

    /// Issues do repositório (sem os pull requests), as mais recentes primeiro;
    /// `assignee` filtra pelas atribuídas a esse login. Só a primeira página.
    pub async fn issues(
        &self,
        owner: &str,
        repo: &str,
        state: IssueState,
        assignee: Option<&str>,
    ) -> Result<Vec<Issue>, AppError> {
        let state = match state {
            IssueState::Open => "open",
            IssueState::Closed => "closed",
        };
        let mut path = format!(
            "/repos/{}/{}/issues?state={state}&per_page=100&sort=created",
            segment(owner)?,
            segment(repo)?
        );
        if let Some(a) = assignee {
            path.push_str(&format!("&assignee={}", segment(a)?));
        }
        let items: Vec<ApiIssue> = self.request(Method::GET, &path).await?;
        Ok(items
            .into_iter()
            .filter(|i| i.pull_request.is_none())
            .map(Issue::from)
            .collect())
    }

    /// Atribui a issue a `login` (mantém quem já estava).
    pub async fn assign_issue(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        login: &str,
    ) -> Result<Issue, AppError> {
        let path = format!(
            "/repos/{}/{}/issues/{number}/assignees",
            segment(owner)?,
            segment(repo)?
        );
        let issue: ApiIssue = self
            .send(Method::POST, &path, Some(&Assignees { assignees: [login] }))
            .await?;
        Ok(issue.into())
    }

    pub async fn create_issue(
        &self,
        owner: &str,
        repo: &str,
        issue: &NewIssue,
    ) -> Result<Issue, AppError> {
        if issue.title.trim().is_empty() {
            return Err(AppError::new(
                ErrorCode::Forge,
                "A issue precisa de um título",
            ));
        }
        let path = format!("/repos/{}/{}/issues", segment(owner)?, segment(repo)?);
        let created: ApiIssue = self.send(Method::POST, &path, Some(issue)).await?;
        Ok(created.into())
    }

    /// Labels e milestones abertas do repositório, para o formulário.
    pub async fn issue_options(&self, owner: &str, repo: &str) -> Result<IssueOptions, AppError> {
        let base = format!("/repos/{}/{}", segment(owner)?, segment(repo)?);
        let labels: Vec<ApiLabel> = self
            .request(Method::GET, &format!("{base}/labels?per_page=100"))
            .await?;
        let milestones: Vec<ApiMilestone> = self
            .request(
                Method::GET,
                &format!("{base}/milestones?state=open&per_page=100"),
            )
            .await?;
        Ok(IssueOptions {
            labels: labels.into_iter().map(Label::from).collect(),
            milestones: milestones.into_iter().map(Milestone::from).collect(),
        })
    }

    async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
    ) -> Result<T, AppError> {
        self.send::<T, ()>(method, path, None).await
    }

    async fn send<T: DeserializeOwned, B: Serialize + ?Sized>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<T, AppError> {
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.api))
            .bearer_auth(&self.token)
            .header(header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = req.send().await.map_err(network)?;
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

/// Nome de dono, repositório ou login: só os caracteres que o GitHub aceita,
/// para não montar um caminho de API diferente do pedido.
fn segment(s: &str) -> Result<&str, AppError> {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && s != "."
        && s != ".."
    {
        Ok(s)
    } else {
        Err(AppError::new(
            ErrorCode::Forge,
            format!("Nome inválido para o GitHub: {s}"),
        ))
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
    use wiremock::matchers::{body_partial_json, header, method, path, query_param};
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
    async fn issues_skip_pull_requests_and_map_fields() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/issues"))
            .and(query_param("state", "open"))
            .and(query_param("assignee", "octo"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"number": 31, "title": "Milestone de grupo", "body": "Texto",
                 "user": {"login": "ana"}, "state": "open",
                 "labels": [{"name": "forge", "color": "1d76db"}],
                 "assignees": [{"login": "octo"}],
                 "milestone": {"number": 3, "title": "v0.3"}, "comments": 2,
                 "html_url": "https://github.com/octo/app/issues/31",
                 "created_at": "2026-12-01T10:00:00Z"},
                {"number": 30, "title": "Um PR", "body": null, "user": {"login": "x"},
                 "state": "open", "html_url": "https://github.com/octo/app/pull/30",
                 "created_at": "2026-12-01T09:00:00Z", "pull_request": {}}
            ])))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let issues = gh
            .issues("octo", "app", IssueState::Open, Some("octo"))
            .await
            .unwrap();
        assert_eq!(issues.len(), 1);
        let i = &issues[0];
        assert_eq!(i.number, 31);
        assert_eq!(i.author, "ana");
        assert_eq!(i.labels[0].color, "1d76db");
        assert_eq!(i.assignees, ["octo"]);
        assert_eq!(i.milestone.as_ref().unwrap().title, "v0.3");
        assert_eq!(i.comments, 2);
    }

    #[tokio::test]
    async fn create_and_assign_send_json() {
        let server = MockServer::start().await;
        let created = serde_json::json!({"number": 40, "title": "Nova", "body": "b",
            "user": {"login": "octo"}, "state": "open", "assignees": [{"login": "octo"}],
            "html_url": "https://github.com/octo/app/issues/40",
            "created_at": "2026-12-06T10:00:00Z"});
        Mock::given(method("POST"))
            .and(path("/repos/octo/app/issues"))
            .and(body_partial_json(
                serde_json::json!({"title": "Nova", "labels": ["ui"]}),
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(created.clone()))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/repos/octo/app/issues/40/assignees"))
            .and(body_partial_json(
                serde_json::json!({"assignees": ["octo"]}),
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(created))
            .expect(1)
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let new = NewIssue {
            title: "Nova".into(),
            body: "b".into(),
            labels: vec!["ui".into()],
            assignees: vec![],
            milestone: None,
        };
        assert_eq!(
            gh.create_issue("octo", "app", &new).await.unwrap().number,
            40
        );
        let i = gh.assign_issue("octo", "app", 40, "octo").await.unwrap();
        assert_eq!(i.assignees, ["octo"]);
    }

    #[tokio::test]
    async fn rejects_odd_path_segments() {
        let gh = GitHub::with_api("github.com", "http://127.0.0.1:9", "tok").unwrap();
        let err = gh
            .issues("octo", "../x", IssueState::Open, None)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Forge);
        let blank = NewIssue {
            title: "  ".into(),
            body: String::new(),
            labels: vec![],
            assignees: vec![],
            milestone: None,
        };
        assert!(gh.create_issue("octo", "app", &blank).await.is_err());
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
