//! Cliente da API REST do GitHub.

use arauto_core::{AppError, ErrorCode};
use arauto_store::CachedResponse;
use reqwest::{Method, StatusCode, header};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::http_cache::{self, HttpCache, RateLimit, RateLimitSink, RetryPolicy};
use crate::types::{
    AccountRepo, AutoMerge, Check, Collaborator, Comparison, CreatedPull, ForgeAccount, Issue,
    IssueOptions, IssueState, Label, MergeMethod, Milestone, MyWork, NewIssue, NewPull, PrComment,
    PrCommit, PrDetails, PrFile, PrReview, PrState, PullRequest, ReviewEvent, WorkItem,
};

/// Cliente autenticado com um token. O token nunca aparece em logs nem em erros.
pub struct GitHub {
    pub(crate) http: reqwest::Client,
    pub(crate) api: String,
    host: String,
    pub(crate) token: String,
    /// `host/login` em minúsculas; sem ele não há cache (só o tratamento do limite).
    account: Option<String>,
    cache: Option<HttpCache>,
    sink: Option<RateLimitSink>,
    policy: RetryPolicy,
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

#[derive(Deserialize)]
struct ApiBranch {
    #[serde(rename = "ref")]
    name: String,
    sha: String,
    repo: Option<ApiBranchRepo>,
}

#[derive(Deserialize)]
struct ApiBranchRepo {
    full_name: String,
}

#[derive(Deserialize)]
struct ApiPull {
    number: u32,
    title: String,
    body: Option<String>,
    user: Option<Login>,
    head: ApiBranch,
    base: ApiBranch,
    #[serde(default)]
    draft: bool,
    state: String,
    merged_at: Option<String>,
    html_url: String,
    updated_at: String,
    #[serde(default)]
    requested_reviewers: Vec<Login>,
    #[serde(default)]
    labels: Vec<ApiLabel>,
    #[serde(default)]
    assignees: Vec<Login>,
    milestone: Option<ApiMilestone>,
    mergeable: Option<bool>,
    mergeable_state: Option<String>,
    #[serde(default)]
    additions: u32,
    #[serde(default)]
    deletions: u32,
    #[serde(default)]
    node_id: Option<String>,
    #[serde(default)]
    auto_merge: Option<ApiAutoMerge>,
}

#[derive(Deserialize)]
struct ApiAutoMerge {
    enabled_by: Option<Login>,
    #[serde(default)]
    merge_method: String,
}

impl ApiPull {
    fn summary(&self) -> PullRequest {
        let state = if self.merged_at.is_some() {
            PrState::Merged
        } else if self.state == "open" {
            PrState::Open
        } else {
            PrState::Closed
        };
        let same_repo = match (&self.head.repo, &self.base.repo) {
            (Some(h), Some(b)) => h.full_name == b.full_name,
            _ => false,
        };
        PullRequest {
            number: self.number,
            title: self.title.clone(),
            author: self
                .user
                .as_ref()
                .map(|u| u.login.clone())
                .unwrap_or_default(),
            head: self.head.name.clone(),
            base: self.base.name.clone(),
            same_repo,
            draft: self.draft,
            state,
            url: self.html_url.clone(),
            updated_at: self.updated_at.clone(),
            requested_reviewers: self
                .requested_reviewers
                .iter()
                .map(|r| r.login.clone())
                .collect(),
            auto_merge: self.auto_merge.as_ref().map(|a| AutoMerge {
                enabled_by: a
                    .enabled_by
                    .as_ref()
                    .map(|u| u.login.clone())
                    .unwrap_or_default(),
                method: match a.merge_method.as_str() {
                    "squash" => MergeMethod::Squash,
                    "rebase" => MergeMethod::Rebase,
                    _ => MergeMethod::Merge,
                },
            }),
        }
    }
}

#[derive(Deserialize)]
struct ApiReview {
    user: Option<Login>,
    state: String,
    #[serde(default)]
    body: Option<String>,
    submitted_at: Option<String>,
}

#[derive(Deserialize)]
struct ApiComment {
    user: Option<Login>,
    #[serde(default)]
    body: Option<String>,
    created_at: String,
}

#[derive(Deserialize)]
struct ApiCommit {
    sha: String,
    commit: ApiCommitInfo,
    author: Option<Login>,
}

#[derive(Deserialize)]
struct ApiCommitInfo {
    message: String,
    author: Option<ApiCommitAuthor>,
}

#[derive(Deserialize)]
struct ApiCommitAuthor {
    name: String,
}

impl From<ApiCommit> for PrCommit {
    fn from(c: ApiCommit) -> Self {
        PrCommit {
            summary: c
                .commit
                .message
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned(),
            author: c
                .author
                .map(|a| a.login)
                .or(c.commit.author.map(|a| a.name))
                .unwrap_or_default(),
            sha: c.sha,
        }
    }
}

#[derive(Deserialize)]
struct ApiFile {
    filename: String,
    previous_filename: Option<String>,
    status: String,
    patch: Option<String>,
}

#[derive(Deserialize)]
struct ApiCheckRuns {
    check_runs: Vec<ApiCheck>,
}

#[derive(Deserialize)]
struct ApiCheck {
    name: String,
    status: String,
    conclusion: Option<String>,
    html_url: Option<String>,
}

#[derive(Deserialize)]
struct ApiCompare {
    ahead_by: u32,
    behind_by: u32,
    #[serde(default)]
    commits: Vec<ApiCommit>,
    #[serde(default)]
    files: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct SearchResult {
    items: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
    number: u32,
    title: String,
    user: Option<Login>,
    #[serde(default)]
    draft: bool,
    html_url: String,
    repository_url: String,
    updated_at: String,
    pull_request: Option<serde_json::Value>,
}

impl From<SearchItem> for WorkItem {
    fn from(i: SearchItem) -> Self {
        // `https://api.github.com/repos/dono/nome` → `dono/nome`.
        let repo = i
            .repository_url
            .rsplitn(3, '/')
            .take(2)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("/");
        WorkItem {
            is_pull: i.pull_request.is_some(),
            repo,
            number: i.number,
            title: i.title,
            author: i.user.map(|u| u.login).unwrap_or_default(),
            draft: i.draft,
            url: i.html_url,
            updated_at: i.updated_at,
        }
    }
}

#[derive(Serialize)]
struct CreatePull<'a> {
    title: &'a str,
    body: &'a str,
    head: &'a str,
    base: &'a str,
    draft: bool,
}

#[derive(Serialize)]
struct IssueMeta<'a> {
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    labels: &'a [String],
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    assignees: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    milestone: Option<u32>,
}

#[derive(Serialize)]
struct Reviewers<'a> {
    reviewers: &'a [String],
}

#[derive(Serialize)]
struct Body<'a> {
    body: &'a str,
}

#[derive(Serialize)]
struct Review<'a> {
    event: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    body: &'a str,
}

#[derive(Serialize)]
struct Merge {
    merge_method: &'static str,
}

#[derive(Serialize)]
struct Assignees<'a> {
    assignees: [&'a str; 1],
}

#[derive(Deserialize)]
struct ApiError {
    message: String,
}

#[derive(Deserialize)]
struct GraphqlReply {
    data: Option<serde_json::Value>,
    errors: Option<Vec<GraphqlError>>,
}

#[derive(Deserialize)]
struct GraphqlError {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    message: String,
}

impl GitHub {
    /// `host` é github.com, `SUB.ghe.com` ou um GHES; a API fica onde `api_base_for_host` diz.
    pub fn new(host: &str, token: &str) -> Result<Self, AppError> {
        Self::with_api(host, &crate::detect::api_base_for_host(host), token)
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
        let http = crate::net::http_client()?;
        let shared = http_cache::shared();
        Ok(Self {
            http,
            api: api.trim_end_matches('/').to_owned(),
            host: host.to_owned(),
            token: token.to_owned(),
            account: None,
            cache: shared.cache,
            sink: shared.sink,
            policy: shared.policy,
        })
    }

    /// Diz de quem é o token (`login`): liga o cache das leituras por conta.
    /// O token nunca entra na chave.
    #[must_use]
    pub fn with_account(mut self, login: &str) -> Self {
        self.account = Some(http_cache::account_id(&self.host, login));
        self
    }

    /// Troca o cache, o aviso de limite e a política de espera (testes).
    #[must_use]
    pub fn with_http_cache(
        mut self,
        cache: Option<HttpCache>,
        sink: Option<RateLimitSink>,
        policy: RetryPolicy,
    ) -> Self {
        self.cache = cache;
        self.sink = sink;
        self.policy = policy;
        self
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

    /// PRs pedindo a revisão da pessoa, PRs dela e issues atribuídas a ela,
    /// em todos os repositórios (busca do GitHub, até 50 de cada).
    pub async fn my_work(&self) -> Result<MyWork, AppError> {
        let search = |q: &'static str| {
            let path = format!("/search/issues?q={q}&sort=updated&order=desc&per_page=50");
            async move { self.request::<SearchResult>(Method::GET, &path).await }
        };
        let (review, authored, assigned) = tokio::join!(
            search("is:open+is:pr+review-requested:@me+archived:false"),
            search("is:open+is:pr+author:@me+archived:false"),
            search("is:open+is:issue+assignee:@me+archived:false"),
        );
        let items = |r: SearchResult| r.items.into_iter().map(WorkItem::from).collect();
        Ok(MyWork {
            host: self.host.clone(),
            review: items(review?),
            authored: items(authored?),
            assigned: items(assigned?),
        })
    }

    pub(crate) fn repo_path(owner: &str, repo: &str) -> Result<String, AppError> {
        Ok(format!("/repos/{}/{}", segment(owner)?, segment(repo)?))
    }

    /// Pull requests do repositório (abertos ou fechados), os mais recentes primeiro.
    pub async fn pulls(
        &self,
        owner: &str,
        repo: &str,
        state: IssueState,
    ) -> Result<Vec<PullRequest>, AppError> {
        let state = match state {
            IssueState::Open => "open",
            IssueState::Closed => "closed",
        };
        let path = format!(
            "{}/pulls?state={state}&per_page=100&sort=updated&direction=desc",
            Self::repo_path(owner, repo)?
        );
        let pulls: Vec<ApiPull> = self.request(Method::GET, &path).await?;
        Ok(pulls.iter().map(ApiPull::summary).collect())
    }

    /// Tudo o que a tela de detalhe mostra: conversa, revisões, commits,
    /// arquivos e checks do último commit.
    pub async fn pull(&self, owner: &str, repo: &str, number: u32) -> Result<PrDetails, AppError> {
        let base = Self::repo_path(owner, repo)?;
        let p: ApiPull = self
            .request(Method::GET, &format!("{base}/pulls/{number}"))
            .await?;
        let reviews_path = format!("{base}/pulls/{number}/reviews?per_page=100");
        let comments_path = format!("{base}/issues/{number}/comments?per_page=100");
        let commits_path = format!("{base}/pulls/{number}/commits?per_page=100");
        let files_path = format!("{base}/pulls/{number}/files?per_page=100");
        let checks_path = format!("{base}/commits/{}/check-runs?per_page=100", p.head.sha);
        let (reviews, comments, commits, files, checks) = tokio::join!(
            self.request::<Vec<ApiReview>>(Method::GET, &reviews_path),
            self.request::<Vec<ApiComment>>(Method::GET, &comments_path),
            self.request::<Vec<ApiCommit>>(Method::GET, &commits_path),
            self.request::<Vec<ApiFile>>(Method::GET, &files_path),
            self.request::<ApiCheckRuns>(Method::GET, &checks_path),
        );
        let pr = p.summary();
        Ok(PrDetails {
            pr,
            body: p.body.unwrap_or_default(),
            head_sha: p.head.sha,
            mergeable: p.mergeable,
            mergeable_state: p.mergeable_state.unwrap_or_else(|| "unknown".into()),
            additions: p.additions,
            deletions: p.deletions,
            labels: p.labels.into_iter().map(Label::from).collect(),
            assignees: p.assignees.into_iter().map(|a| a.login).collect(),
            milestone: p.milestone.map(Milestone::from),
            requested_reviewers: p.requested_reviewers.into_iter().map(|r| r.login).collect(),
            reviews: reviews?
                .into_iter()
                .filter(|r| r.state != "PENDING")
                .map(|r| PrReview {
                    author: r.user.map(|u| u.login).unwrap_or_default(),
                    state: r.state,
                    body: r.body.unwrap_or_default(),
                    submitted_at: r.submitted_at,
                })
                .collect(),
            comments: comments?
                .into_iter()
                .map(|c| PrComment {
                    author: c.user.map(|u| u.login).unwrap_or_default(),
                    body: c.body.unwrap_or_default(),
                    created_at: c.created_at,
                })
                .collect(),
            commits: commits?.into_iter().map(PrCommit::from).collect(),
            // Sem permissão para checks (token sem o escopo) não impede o resto.
            checks: checks
                .map(|c| {
                    c.check_runs
                        .into_iter()
                        .map(|c| Check {
                            name: c.name,
                            status: c.status,
                            conclusion: c.conclusion,
                            url: c.html_url,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            files: files?
                .into_iter()
                .map(|f| PrFile {
                    filename: f.filename,
                    previous_filename: f.previous_filename,
                    status: f.status,
                    patch: f.patch,
                })
                .collect(),
        })
    }

    /// Cria o PR e depois aplica labels, responsáveis, milestone e revisores.
    /// O que falhar nessa segunda parte volta em `failed`, sem desfazer o PR.
    pub async fn create_pull(
        &self,
        owner: &str,
        repo: &str,
        new: &NewPull,
    ) -> Result<CreatedPull, AppError> {
        if new.title.trim().is_empty() {
            return Err(AppError::new(ErrorCode::Forge, "O PR precisa de um título"));
        }
        let base = Self::repo_path(owner, repo)?;
        let p: ApiPull = self
            .send(
                Method::POST,
                &format!("{base}/pulls"),
                Some(&CreatePull {
                    title: new.title.trim(),
                    body: &new.body,
                    head: &new.head,
                    base: &new.base,
                    draft: new.draft,
                }),
            )
            .await?;
        let mut failed = Vec::new();
        if !new.labels.is_empty() || !new.assignees.is_empty() || new.milestone.is_some() {
            let meta = IssueMeta {
                labels: &new.labels,
                assignees: &new.assignees,
                milestone: new.milestone,
            };
            let r: Result<serde_json::Value, _> = self
                .send(
                    Method::PATCH,
                    &format!("{base}/issues/{}", p.number),
                    Some(&meta),
                )
                .await;
            if r.is_err() {
                failed.push("labels, responsáveis e milestone".to_owned());
            }
        }
        if !new.reviewers.is_empty() {
            let r: Result<serde_json::Value, _> = self
                .send(
                    Method::POST,
                    &format!("{base}/pulls/{}/requested_reviewers", p.number),
                    Some(&Reviewers {
                        reviewers: &new.reviewers,
                    }),
                )
                .await;
            if r.is_err() {
                failed.push("revisores".to_owned());
            }
        }
        Ok(CreatedPull {
            pr: p.summary(),
            failed,
        })
    }

    /// Commits de `head` que ainda não estão em `base`, no provedor.
    pub async fn compare(
        &self,
        owner: &str,
        repo: &str,
        base: &str,
        head: &str,
    ) -> Result<Comparison, AppError> {
        let path = format!(
            "{}/compare/{}...{}",
            Self::repo_path(owner, repo)?,
            ref_segment(base)?,
            ref_segment(head)?
        );
        let c: ApiCompare = self.request(Method::GET, &path).await?;
        Ok(Comparison {
            ahead_by: c.ahead_by,
            behind_by: c.behind_by,
            files: u32::try_from(c.files.len()).unwrap_or(u32::MAX),
            commits: c.commits.into_iter().map(PrCommit::from).collect(),
        })
    }

    /// Quem pode ser revisor ou responsável (colaboradores do repositório).
    pub async fn collaborators(
        &self,
        owner: &str,
        repo: &str,
    ) -> Result<Vec<Collaborator>, AppError> {
        let path = format!(
            "{}/collaborators?per_page=100",
            Self::repo_path(owner, repo)?
        );
        let people: Vec<Login> = self.request(Method::GET, &path).await?;
        Ok(people
            .into_iter()
            .map(|p| Collaborator { login: p.login })
            .collect())
    }

    /// Comentário na conversa do PR ou da issue.
    pub async fn comment(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        body: &str,
    ) -> Result<(), AppError> {
        if body.trim().is_empty() {
            return Err(AppError::new(ErrorCode::Forge, "Comentário vazio"));
        }
        let path = format!("{}/issues/{number}/comments", Self::repo_path(owner, repo)?);
        let _: serde_json::Value = self.send(Method::POST, &path, Some(&Body { body })).await?;
        Ok(())
    }

    pub async fn review(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        event: ReviewEvent,
        body: &str,
    ) -> Result<(), AppError> {
        let event = match event {
            ReviewEvent::Approve => "APPROVE",
            ReviewEvent::RequestChanges => "REQUEST_CHANGES",
            ReviewEvent::Comment => "COMMENT",
        };
        let path = format!("{}/pulls/{number}/reviews", Self::repo_path(owner, repo)?);
        let _: serde_json::Value = self
            .send(Method::POST, &path, Some(&Review { event, body }))
            .await?;
        Ok(())
    }

    /// Faz o merge e, se pedido (e a branch for deste repositório), apaga a
    /// branch de origem no remoto.
    pub async fn merge(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        method: MergeMethod,
        delete_branch: Option<&str>,
    ) -> Result<(), AppError> {
        let base = Self::repo_path(owner, repo)?;
        // Valida antes do merge, para não fazer o merge e só então recusar.
        let delete_path = delete_branch
            .map(|b| Ok::<_, AppError>(format!("{base}/git/refs/heads/{}", ref_segment(b)?)))
            .transpose()?;
        let merge_method = match method {
            MergeMethod::Merge => "merge",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase",
        };
        let _: serde_json::Value = self
            .send(
                Method::PUT,
                &format!("{base}/pulls/{number}/merge"),
                Some(&Merge { merge_method }),
            )
            .await?;
        if let Some(path) = delete_path {
            // Apagar a branch é um extra: o merge já foi feito.
            let _ = self.delete(&path).await;
        }
        Ok(())
    }

    /// Liga (`Some`) ou desliga (`None`) o merge automático do PR. O GraphQL
    /// pede o id global do PR, que vem do REST (`node_id`).
    pub async fn set_auto_merge(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        method: Option<MergeMethod>,
    ) -> Result<(), AppError> {
        let base = Self::repo_path(owner, repo)?;
        let pull: ApiPull = self
            .request(Method::GET, &format!("{base}/pulls/{number}"))
            .await?;
        let id = pull.node_id.filter(|n| !n.is_empty()).ok_or_else(|| {
            AppError::new(
                ErrorCode::Forge,
                "O GitHub não devolveu o identificador do PR",
            )
            .with_action("Esta versão do GitHub pode não ter merge automático")
        })?;
        match method {
            Some(m) => {
                let method = match m {
                    MergeMethod::Merge => "MERGE",
                    MergeMethod::Squash => "SQUASH",
                    MergeMethod::Rebase => "REBASE",
                };
                self.graphql(
                    "mutation($id: ID!, $method: PullRequestMergeMethod!) { \
                     enablePullRequestAutoMerge(input: {pullRequestId: $id, mergeMethod: $method}) { \
                     pullRequest { number autoMergeRequest { enabledBy { login } mergeMethod } } } }",
                    serde_json::json!({"id": id, "method": method}),
                )
                .await
            }
            None => {
                self.graphql(
                    "mutation($id: ID!) { \
                     disablePullRequestAutoMerge(input: {pullRequestId: $id}) { \
                     pullRequest { number } } }",
                    serde_json::json!({"id": id}),
                )
                .await
            }
        }
    }

    /// Mutação GraphQL. O GitHub responde 200 mesmo quando recusa: o erro vem
    /// no corpo (`errors`), então é lido aqui. Nunca repete (é escrita).
    async fn graphql(&self, query: &str, variables: serde_json::Value) -> Result<(), AppError> {
        let body = serde_json::to_vec(&serde_json::json!({"query": query, "variables": variables}))
            .map_err(|e| AppError::new(ErrorCode::Forge, format!("Corpo inválido: {e}")))?;
        let resp = self
            .raw_url(Method::POST, &graphql_url(&self.api), Some(body), None)
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let message = resp
                .json::<ApiError>()
                .await
                .map(|e| e.message)
                .unwrap_or_default();
            return Err(api_error(status, false, &message));
        }
        let reply: GraphqlReply = resp.json().await.map_err(network)?;
        if let Some(e) = reply.errors.unwrap_or_default().into_iter().next() {
            return Err(auto_merge_error(e.kind.as_deref(), &e.message));
        }
        if reply.data.is_none_or(|d| d.is_null()) {
            return Err(AppError::new(
                ErrorCode::Forge,
                "O GitHub respondeu sem dados",
            ));
        }
        Ok(())
    }

    pub(crate) async fn delete(&self, path: &str) -> Result<(), AppError> {
        let resp = self.raw(Method::DELETE, path, None, None).await?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(api_error(resp.status(), false, ""))
        }
    }

    pub(crate) async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
    ) -> Result<T, AppError> {
        self.send::<T, ()>(method, path, None).await
    }

    /// Chamada com o cache das leituras: manda o validador guardado, usa o
    /// corpo guardado no 304 e grava o 200 que traz `ETag`/`Last-Modified`.
    pub(crate) async fn send<T: DeserializeOwned, B: Serialize + ?Sized>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<T, AppError> {
        let body = body
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|e| AppError::new(ErrorCode::Forge, format!("Corpo inválido: {e}")))?;
        let url = format!("{}{path}", self.api);
        let key = match (&self.cache, &self.account) {
            (Some(cache), Some(account)) if method == Method::GET => {
                Some((cache, account.as_str(), url.as_str()))
            }
            _ => None,
        };
        let stored = match key {
            Some((cache, account, url)) => cache.get(account, url).await,
            None => None,
        };
        let resp = self
            .raw(method.clone(), path, body.clone(), stored.as_ref())
            .await?;
        if resp.status() == StatusCode::NOT_MODIFIED
            && let (Some((cache, account, url)), Some(stored)) = (key, stored)
        {
            if let Ok(value) = serde_json::from_slice(&stored.body) {
                let etag = resp
                    .headers()
                    .get(header::ETAG)
                    .and_then(|v| v.to_str().ok());
                cache.touch(account, url, etag.map(str::to_owned)).await;
                return Ok(value);
            }
            // Corpo guardado que o tipo não lê (versão nova do app): descarta.
            tracing::warn!("cache http: corpo guardado ilegível; refazendo a chamada");
            cache.remove(account, url).await;
        } else if resp.status() == StatusCode::NOT_MODIFIED && key.is_some() {
            // 304 sem entrada local (apagada no meio do caminho): refaz sem condicional.
            tracing::warn!("cache http: 304 sem entrada guardada; refazendo a chamada");
        } else {
            return self.decode(resp, key).await;
        }
        let resp = self.raw(method, path, body, None).await?;
        self.decode(resp, key).await
    }

    async fn decode<T: DeserializeOwned>(
        &self,
        resp: reqwest::Response,
        key: Option<(&HttpCache, &str, &str)>,
    ) -> Result<T, AppError> {
        let status = resp.status();
        if status.is_success() {
            let header_text = |name| {
                resp.headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned)
            };
            let etag = header_text(header::ETAG);
            let last_modified = header_text(header::LAST_MODIFIED);
            let bytes = resp.bytes().await.map_err(network)?;
            let value = serde_json::from_slice(&bytes).map_err(|e| {
                AppError::new(
                    ErrorCode::Network,
                    format!("Resposta do GitHub ilegível: {e}"),
                )
            })?;
            if let Some((cache, account, url)) = key
                && (etag.is_some() || last_modified.is_some())
            {
                let stored = CachedResponse {
                    etag,
                    last_modified,
                    body: bytes.to_vec(),
                };
                cache.put(account, url, stored).await;
            }
            return Ok(value);
        }
        let message = resp
            .json::<ApiError>()
            .await
            .map(|e| e.message)
            .unwrap_or_default();
        Err(api_error(status, false, &message))
    }

    /// O único caminho das chamadas à API. Trata o limite de requisições:
    /// leituras (`GET`) esperam e repetem, até `policy.attempts` tentativas no
    /// total; escritas nunca repetem. Quando acaba em erro de limite, avisa o
    /// `sink` e devolve o erro. Qualquer outra resposta volta ao chamador.
    pub(crate) async fn raw(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        validator: Option<&CachedResponse>,
    ) -> Result<reqwest::Response, AppError> {
        self.raw_url(method, &format!("{}{path}", self.api), body, validator)
            .await
    }

    /// Como `raw`, com a URL completa (o GraphQL não fica sob a base do REST).
    async fn raw_url(
        &self,
        method: Method,
        url: &str,
        body: Option<Vec<u8>>,
        validator: Option<&CachedResponse>,
    ) -> Result<reqwest::Response, AppError> {
        let is_read = method == Method::GET;
        let mut attempt = 1;
        loop {
            let mut req = self
                .http
                .request(method.clone(), url)
                .bearer_auth(&self.token)
                .header(header::ACCEPT, "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28");
            if let Some(v) = validator {
                if let Some(etag) = &v.etag {
                    req = req.header(header::IF_NONE_MATCH, etag);
                } else if let Some(stamp) = &v.last_modified {
                    req = req.header(header::IF_MODIFIED_SINCE, stamp);
                }
            }
            if let Some(b) = &body {
                req = req
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(b.clone());
            }
            let resp = req.send().await.map_err(network)?;
            let now = http_cache::now_secs();
            let Some(hit) = http_cache::limit_hit(resp.status(), resp.headers(), now) else {
                return Ok(resp);
            };
            let wait = hit.wait.max(self.policy.backoff(attempt));
            if is_read && attempt < self.policy.attempts && hit.wait <= self.policy.max_wait {
                tokio::time::sleep(wait).await;
                attempt += 1;
                continue;
            }
            if let Some(sink) = &self.sink {
                sink(RateLimit {
                    reset_at: hit.reset_at,
                });
            }
            return Err(api_error(resp.status(), true, ""));
        }
    }
}

/// URL do GraphQL a partir da base da API REST.
pub(crate) fn graphql_url(api: &str) -> String {
    match api.strip_suffix("/api/v3") {
        Some(root) => format!("{root}/api/graphql"),
        None => format!("{}/graphql", api.trim_end_matches('/')),
    }
}

/// Erro do GraphQL (`type` e mensagem do GitHub) em mensagem em português.
///
/// O texto em inglês varia entre versões do GitHub: o que não for reconhecido
/// mantém a mensagem original no fim.
pub(crate) fn auto_merge_error(kind: Option<&str>, message: &str) -> AppError {
    let lower = message.to_lowercase();
    match kind {
        Some("RATE_LIMITED") => {
            AppError::new(ErrorCode::Forge, "Limite de requisições do GitHub atingido")
                .with_action("Espere alguns minutos e tente de novo")
        }
        Some("FORBIDDEN") => AppError::new(
            ErrorCode::Auth,
            "O token não tem permissão para mudar este PR",
        )
        .with_action("Gere um token com escrita em pull requests e conecte de novo"),
        Some("NOT_FOUND") => api_error(StatusCode::NOT_FOUND, false, message),
        Some("UNPROCESSABLE") if lower.contains("auto merge is not allowed")
            || lower.contains("auto-merge is not allowed") =>
        {
            AppError::new(ErrorCode::Forge, "Este repositório não permite merge automático")
                .with_action(
                    "Peça a quem administra para ligar \"Allow auto-merge\" nas configurações do repositório",
                )
        }
        Some("UNPROCESSABLE") if lower.contains("clean status") => AppError::new(
            ErrorCode::Forge,
            "O PR já está pronto para merge, então não há o que esperar",
        )
        .with_action("Faça o merge agora"),
        Some("UNPROCESSABLE") if lower.contains("draft") => {
            AppError::new(ErrorCode::Forge, "Rascunho não aceita merge automático")
                .with_action("Marque o PR como pronto para revisão")
        }
        Some("UNPROCESSABLE") if lower.contains("protected branch") => AppError::new(
            ErrorCode::Forge,
            "A branch de destino não exige checks nem revisões, então o merge automático não se aplica",
        )
        .with_action("Configure uma regra de proteção na branch de destino"),
        Some("UNPROCESSABLE") => AppError::new(
            ErrorCode::Forge,
            format!("O GitHub não aceitou o merge automático: {message}"),
        ),
        _ => AppError::new(ErrorCode::Forge, format!("O GitHub respondeu: {message}")),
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

/// Nome de branch num caminho de API: as barras ficam, o resto que o git
/// aceita e uma URL não aceita é recusado.
fn ref_segment(s: &str) -> Result<&str, AppError> {
    if !s.is_empty()
        && !s.contains("..")
        && !s.starts_with('/')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
    {
        Ok(s)
    } else {
        Err(AppError::new(
            ErrorCode::Forge,
            format!("Nome de branch não suportado aqui: {s}"),
        ))
    }
}

pub(crate) fn network(e: reqwest::Error) -> AppError {
    // Sem a URL: ela não tem segredo, mas a mensagem fica mais limpa.
    AppError::new(
        ErrorCode::Network,
        format!("Não foi possível falar com o GitHub: {}", e.without_url()),
    )
    .with_action("Verifique a conexão e o proxy e tente de novo")
}

pub(crate) fn api_error(status: StatusCode, rate_limited: bool, message: &str) -> AppError {
    match status {
        StatusCode::UNAUTHORIZED => AppError::new(ErrorCode::Auth, "O GitHub recusou o token")
            .with_action(
                "O token pode ter expirado ou sido revogado; gere outro e conecte de novo",
            ),
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS if rate_limited => {
            AppError::new(ErrorCode::Forge, "Limite de requisições do GitHub atingido")
                .with_action("Espere até o limite voltar e tente de novo")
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
    use wiremock::matchers::{
        body_partial_json, body_string_contains, header, method, path, query_param,
    };
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn new_uses_the_api_base_of_each_kind_of_host() {
        for (host, api) in [
            ("github.com", "https://api.github.com"),
            ("acme.ghe.com", "https://api.acme.ghe.com"),
            ("ghes.empresa.com", "https://ghes.empresa.com/api/v3"),
        ] {
            assert_eq!(GitHub::new(host, "tok").unwrap().api, api, "{host}");
        }
    }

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

    fn pull_json(number: u32, merged: bool) -> serde_json::Value {
        serde_json::json!({
            "number": number, "title": "feat: x", "body": "corpo", "user": {"login": "ana"},
            "head": {"ref": "feat/x", "sha": "abc123", "repo": {"full_name": "octo/app"}},
            "base": {"ref": "main", "sha": "def456", "repo": {"full_name": "octo/app"}},
            "draft": false, "state": if merged { "closed" } else { "open" },
            "merged_at": if merged { serde_json::json!("2026-12-05T10:00:00Z") } else { serde_json::Value::Null },
            "html_url": format!("https://github.com/octo/app/pull/{number}"),
            "updated_at": "2026-12-05T10:00:00Z",
            "requested_reviewers": [{"login": "octo"}],
            "labels": [{"name": "ui", "color": "aaaaaa"}],
            "mergeable": true, "mergeable_state": "clean", "additions": 10, "deletions": 2
        })
    }

    #[tokio::test]
    async fn pulls_map_state_and_reviewers() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/pulls"))
            .and(query_param("state", "closed"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!([pull_json(7, true), pull_json(8, false)])),
            )
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let pulls = gh.pulls("octo", "app", IssueState::Closed).await.unwrap();
        assert_eq!(pulls[0].state, PrState::Merged);
        assert_eq!(pulls[1].state, PrState::Open);
        assert!(pulls[0].same_repo);
        assert_eq!(pulls[0].requested_reviewers, ["octo"]);
    }

    #[tokio::test]
    async fn github_through_dyn_forge_behaves_like_before() {
        use crate::forge::Forge;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/pulls"))
            .and(query_param("state", "closed"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!([pull_json(7, true), pull_json(8, false)])),
            )
            .expect(2)
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let direct = gh.pulls("octo", "app", IssueState::Closed).await.unwrap();
        let forge: Box<dyn Forge> = Box::new(gh);
        let via_trait = forge
            .pulls("octo", "app", IssueState::Closed)
            .await
            .unwrap();
        assert_eq!(direct, via_trait);
        assert_eq!(via_trait[0].state, PrState::Merged);
    }

    #[tokio::test]
    async fn pull_details_gather_everything_and_tolerate_missing_checks() {
        let server = MockServer::start().await;
        let get = |p: &str, body: serde_json::Value| {
            Mock::given(method("GET"))
                .and(path(p.to_owned()))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
        };
        get("/repos/octo/app/pulls/7", pull_json(7, false))
            .mount(&server)
            .await;
        get(
            "/repos/octo/app/pulls/7/reviews",
            serde_json::json!([
                {"user": {"login": "bia"}, "state": "APPROVED", "body": "", "submitted_at": "2026-12-05T11:00:00Z"},
                {"user": {"login": "eu"}, "state": "PENDING", "body": ""}
            ]),
        )
        .mount(&server)
        .await;
        get(
            "/repos/octo/app/issues/7/comments",
            serde_json::json!([{"user": {"login": "bia"}, "body": "ok", "created_at": "2026-12-05T11:00:00Z"}]),
        )
        .mount(&server)
        .await;
        get(
            "/repos/octo/app/pulls/7/commits",
            serde_json::json!([{"sha": "abc123", "commit": {"message": "feat: x\n\ncorpo", "author": {"name": "Ana"}}, "author": null}]),
        )
        .mount(&server)
        .await;
        get(
            "/repos/octo/app/pulls/7/files",
            serde_json::json!([{"filename": "a.rs", "status": "modified", "patch": "@@ -1 +1 @@\n-a\n+b"}]),
        )
        .mount(&server)
        .await;
        Mock::given(path("/repos/octo/app/commits/abc123/check-runs"))
            .respond_with(
                ResponseTemplate::new(403).set_body_json(serde_json::json!({"message": "no"})),
            )
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let d = gh.pull("octo", "app", 7).await.unwrap();
        assert_eq!(d.reviews.len(), 1);
        assert_eq!(d.comments[0].body, "ok");
        assert_eq!(d.commits[0].summary, "feat: x");
        assert_eq!(d.commits[0].author, "Ana");
        assert_eq!(d.files[0].filename, "a.rs");
        assert!(d.checks.is_empty());
        assert_eq!(d.mergeable, Some(true));
    }

    #[tokio::test]
    async fn create_pull_reports_metadata_that_failed() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/repos/octo/app/pulls"))
            .and(body_partial_json(
                serde_json::json!({"head": "feat/x", "base": "main", "draft": true}),
            ))
            .respond_with(ResponseTemplate::new(201).set_body_json(pull_json(9, false)))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path("/repos/octo/app/issues/9"))
            .and(body_partial_json(
                serde_json::json!({"labels": ["ui"], "milestone": 2}),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/repos/octo/app/pulls/9/requested_reviewers"))
            .respond_with(
                ResponseTemplate::new(422).set_body_json(serde_json::json!({"message": "no"})),
            )
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let new = NewPull {
            title: "feat: x".into(),
            body: String::new(),
            head: "feat/x".into(),
            base: "main".into(),
            draft: true,
            labels: vec!["ui".into()],
            assignees: vec![],
            reviewers: vec!["bia".into()],
            milestone: Some(2),
        };
        let out = gh.create_pull("octo", "app", &new).await.unwrap();
        assert_eq!(out.pr.number, 9);
        assert_eq!(out.failed, ["revisores"]);
    }

    #[tokio::test]
    async fn merge_then_delete_branch() {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path("/repos/octo/app/pulls/9/merge"))
            .and(body_partial_json(
                serde_json::json!({"merge_method": "squash"}),
            ))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"merged": true})),
            )
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path("/repos/octo/app/git/refs/heads/feat/x"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        gh.merge("octo", "app", 9, MergeMethod::Squash, Some("feat/x"))
            .await
            .unwrap();
        assert!(
            gh.merge("octo", "app", 9, MergeMethod::Squash, Some("../x"))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn review_and_compare() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/repos/octo/app/pulls/9/reviews"))
            .and(body_partial_json(serde_json::json!({"event": "APPROVE"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/compare/main...feat/x"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ahead_by": 2, "behind_by": 0, "files": [{}, {}, {}],
                "commits": [{"sha": "a1", "commit": {"message": "um"}, "author": {"login": "ana"}}]
            })))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        gh.review("octo", "app", 9, ReviewEvent::Approve, "")
            .await
            .unwrap();
        let c = gh.compare("octo", "app", "main", "feat/x").await.unwrap();
        assert_eq!((c.ahead_by, c.files), (2, 3));
        assert_eq!(c.commits[0].author, "ana");
    }

    #[tokio::test]
    async fn my_work_runs_three_searches() {
        let server = MockServer::start().await;
        let item = |n: u32, pull: bool| {
            let mut v = serde_json::json!({
                "number": n, "title": format!("t{n}"), "user": {"login": "ana"},
                "html_url": format!("https://github.com/octo/app/issues/{n}"),
                "repository_url": "https://api.github.com/repos/octo/app",
                "updated_at": "2026-12-05T10:00:00Z"
            });
            if pull {
                v["pull_request"] = serde_json::json!({});
                v["draft"] = serde_json::json!(true);
            }
            v
        };
        for (q, body) in [
            (
                "is:open is:pr review-requested:@me archived:false",
                serde_json::json!({"items": [item(1, true)]}),
            ),
            (
                "is:open is:pr author:@me archived:false",
                serde_json::json!({"items": [item(2, true), item(3, true)]}),
            ),
            (
                "is:open is:issue assignee:@me archived:false",
                serde_json::json!({"items": [item(4, false)]}),
            ),
        ] {
            Mock::given(method("GET"))
                .and(path("/search/issues"))
                .and(query_param("q", q))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .expect(1)
                .mount(&server)
                .await;
        }
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let w = gh.my_work().await.unwrap();
        assert_eq!(w.review.len(), 1);
        assert!(w.review[0].is_pull && w.review[0].draft);
        assert_eq!(w.authored.len(), 2);
        assert_eq!(w.assigned[0].repo, "octo/app");
        assert!(!w.assigned[0].is_pull);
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

    // --- Merge automático ---

    fn node_pull_json(number: u32, node: Option<&str>) -> serde_json::Value {
        let mut v = pull_json(number, false);
        if let Some(n) = node {
            v["node_id"] = serde_json::json!(n);
        }
        v
    }

    async fn mock_node(server: &MockServer, number: u32, node: Option<&str>) {
        Mock::given(method("GET"))
            .and(path(format!("/repos/octo/app/pulls/{number}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(node_pull_json(number, node)))
            .expect(1)
            .mount(server)
            .await;
    }

    fn gql_errors(kind: &str, message: &str) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": {"enablePullRequestAutoMerge": null},
            "errors": [{"type": kind, "message": message, "path": ["enablePullRequestAutoMerge"]}]
        }))
    }

    #[tokio::test]
    async fn enable_auto_merge_sends_mutation_with_node_id_and_method() {
        let server = MockServer::start().await;
        mock_node(&server, 9, Some("PR_node9")).await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(header("authorization", "Bearer tok"))
            .and(body_string_contains("enablePullRequestAutoMerge"))
            .and(body_partial_json(
                serde_json::json!({"variables": {"id": "PR_node9", "method": "SQUASH"}}),
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": {"enablePullRequestAutoMerge": {"pullRequest": {
                    "number": 9,
                    "autoMergeRequest": {"mergeMethod": "SQUASH", "enabledBy": {"login": "ana"}}
                }}}
            })))
            .expect(1)
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        gh.set_auto_merge("octo", "app", 9, Some(MergeMethod::Squash))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn enable_auto_merge_maps_each_method() {
        for (m, name) in [
            (MergeMethod::Merge, "MERGE"),
            (MergeMethod::Squash, "SQUASH"),
            (MergeMethod::Rebase, "REBASE"),
        ] {
            let server = MockServer::start().await;
            mock_node(&server, 3, Some("PR_n3")).await;
            Mock::given(method("POST"))
                .and(path("/graphql"))
                .and(body_partial_json(
                    serde_json::json!({"variables": {"method": name}}),
                ))
                .respond_with(ResponseTemplate::new(200).set_body_json(
                    serde_json::json!({"data": {"enablePullRequestAutoMerge": {"pullRequest": {"number": 3}}}}),
                ))
                .expect(1)
                .mount(&server)
                .await;
            let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
            gh.set_auto_merge("octo", "app", 3, Some(m)).await.unwrap();
        }
    }

    #[tokio::test]
    async fn disable_auto_merge_sends_disable_mutation() {
        let server = MockServer::start().await;
        mock_node(&server, 9, Some("PR_node9")).await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("disablePullRequestAutoMerge"))
            .and(body_partial_json(
                serde_json::json!({"variables": {"id": "PR_node9"}}),
            ))
            // Desligar devolve `autoMergeRequest: null`; é sucesso.
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": {"disablePullRequestAutoMerge": {"pullRequest": {
                    "number": 9, "autoMergeRequest": null
                }}}
            })))
            .expect(1)
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        gh.set_auto_merge("octo", "app", 9, None).await.unwrap();
    }

    #[tokio::test]
    async fn unprocessable_errors_become_portuguese_messages() {
        for (english, expected) in [
            (
                "Pull request Auto merge is not allowed for this repository",
                "não permite merge automático",
            ),
            ("Pull request is in clean status", "já está pronto"),
            ("Pull request is a draft", "Rascunho"),
            (
                "Pull request Protected branch rules not configured for this branch",
                "não exige",
            ),
        ] {
            let server = MockServer::start().await;
            mock_node(&server, 9, Some("PR_node9")).await;
            Mock::given(method("POST"))
                .and(path("/graphql"))
                .respond_with(gql_errors("UNPROCESSABLE", english))
                .mount(&server)
                .await;
            let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
            let err = gh
                .set_auto_merge("octo", "app", 9, Some(MergeMethod::Merge))
                .await
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::Forge, "{english}");
            assert!(err.message.contains(expected), "{english}: {}", err.message);
        }
    }

    #[tokio::test]
    async fn unknown_unprocessable_keeps_the_github_text() {
        let server = MockServer::start().await;
        mock_node(&server, 9, Some("PR_node9")).await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .respond_with(gql_errors(
                "UNPROCESSABLE",
                "Algo novo que o GitHub inventou",
            ))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let err = gh
            .set_auto_merge("octo", "app", 9, Some(MergeMethod::Merge))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Forge);
        assert!(err.message.contains("não aceitou"));
        assert!(err.message.contains("Algo novo que o GitHub inventou"));
    }

    #[tokio::test]
    async fn forbidden_graphql_error_is_auth() {
        let server = MockServer::start().await;
        mock_node(&server, 9, Some("PR_node9")).await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .respond_with(gql_errors(
                "FORBIDDEN",
                "Resource not accessible by personal access token",
            ))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let err = gh
            .set_auto_merge("octo", "app", 9, Some(MergeMethod::Merge))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Auth);
        assert!(err.message.contains("permissão"));
    }

    #[tokio::test]
    async fn rate_limited_graphql_error_is_the_limit_message() {
        let server = MockServer::start().await;
        mock_node(&server, 9, Some("PR_node9")).await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .respond_with(gql_errors("RATE_LIMITED", "API rate limit exceeded"))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let err = gh
            .set_auto_merge("octo", "app", 9, Some(MergeMethod::Merge))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Forge);
        assert!(err.message.contains("Limite"));
    }

    #[tokio::test]
    async fn graphql_http_401_is_auth() {
        let server = MockServer::start().await;
        mock_node(&server, 9, Some("PR_node9")).await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .respond_with(
                ResponseTemplate::new(401)
                    .set_body_json(serde_json::json!({"message": "Bad credentials"})),
            )
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let err = gh
            .set_auto_merge("octo", "app", 9, Some(MergeMethod::Merge))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Auth);
    }

    #[tokio::test]
    async fn auto_merge_without_node_id_fails_without_graphql_call() {
        let server = MockServer::start().await;
        mock_node(&server, 9, None).await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .respond_with(ResponseTemplate::new(200))
            .expect(0)
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let err = gh
            .set_auto_merge("octo", "app", 9, Some(MergeMethod::Merge))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Forge);
        assert!(err.message.contains("identificador"));
    }

    #[tokio::test]
    async fn graphql_data_null_without_errors_is_forge_error() {
        let server = MockServer::start().await;
        mock_node(&server, 9, Some("PR_node9")).await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": null})),
            )
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let err = gh
            .set_auto_merge("octo", "app", 9, Some(MergeMethod::Merge))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Forge);
    }

    #[tokio::test]
    async fn pulls_and_pull_map_auto_merge() {
        let on = |method: &str, by: serde_json::Value| {
            let mut v = pull_json(7, false);
            v["auto_merge"] = serde_json::json!({
                "enabled_by": by, "merge_method": method,
                "commit_title": "t", "commit_message": "m"
            });
            v
        };
        let off = pull_json(8, false);
        let mut off_null = pull_json(9, false);
        off_null["auto_merge"] = serde_json::Value::Null;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/pulls"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                on("squash", serde_json::json!({"login": "ana"})),
                off,
                off_null,
                on("estranho", serde_json::Value::Null),
            ])))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let pulls = gh.pulls("octo", "app", IssueState::Open).await.unwrap();
        assert_eq!(
            pulls[0].auto_merge,
            Some(AutoMerge {
                enabled_by: "ana".into(),
                method: MergeMethod::Squash
            })
        );
        assert_eq!(pulls[1].auto_merge, None);
        assert_eq!(pulls[2].auto_merge, None);
        // Método desconhecido e conta apagada: ainda assim está ligado.
        assert_eq!(
            pulls[3].auto_merge,
            Some(AutoMerge {
                enabled_by: String::new(),
                method: MergeMethod::Merge
            })
        );
    }

    #[test]
    fn graphql_url_follows_api_base() {
        assert_eq!(
            graphql_url("https://api.github.com"),
            "https://api.github.com/graphql"
        );
        assert_eq!(
            graphql_url("https://api.acme.ghe.com"),
            "https://api.acme.ghe.com/graphql"
        );
        assert_eq!(
            graphql_url("https://ghes.empresa.com/api/v3"),
            "https://ghes.empresa.com/api/graphql"
        );
        assert_eq!(
            graphql_url("https://ghes.empresa.com:8443/api/v3"),
            "https://ghes.empresa.com:8443/api/graphql"
        );
        assert_eq!(
            graphql_url("http://127.0.0.1:1234"),
            "http://127.0.0.1:1234/graphql"
        );
    }

    #[tokio::test]
    async fn auto_merge_rejects_odd_path_segments() {
        let gh = GitHub::with_api("github.com", "http://127.0.0.1:9", "tok").unwrap();
        for (o, r) in [("octo", "../x"), ("o/x", "app"), ("", "app")] {
            let err = gh
                .set_auto_merge(o, r, 1, Some(MergeMethod::Merge))
                .await
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::Forge, "{o}/{r}");
            assert!(err.message.contains("Nome inválido"), "{o}/{r}");
        }
    }
}
