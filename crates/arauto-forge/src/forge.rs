//! A trait `Forge`: o que a interface precisa de um provedor, sem depender de qual seja.

use arauto_core::{AppError, ErrorCode};
use async_trait::async_trait;

use crate::github::GitHub;
use crate::remote::RemoteRef;
use crate::types::{
    AccountRepo, Capabilities, Collaborator, Comparison, CreatedPull, ForgeAccount, Issue,
    IssueOptions, IssueState, JobLog, MergeMethod, MyWork, NewIssue, NewPull, NewReview,
    PipelineJob, PipelineRun, PrDetails, PrHead, Provider, PullRequest, ReviewEvent, ReviewThread,
};

/// Um provedor (GitHub, GitLab...) visto pela interface. Os comandos só falam
/// com esta trait; cada provedor traduz para a API dele e devolve os tipos neutros.
#[async_trait]
pub trait Forge: Send + Sync {
    fn provider(&self) -> Provider;
    fn capabilities(&self) -> Capabilities;

    /// Conta dona do token; serve para validar o token ao conectar.
    async fn user(&self) -> Result<ForgeAccount, AppError>;
    async fn repos(&self) -> Result<Vec<AccountRepo>, AppError>;
    async fn issues(
        &self,
        owner: &str,
        repo: &str,
        state: IssueState,
        assignee: Option<&str>,
    ) -> Result<Vec<Issue>, AppError>;
    async fn assign_issue(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        login: &str,
    ) -> Result<Issue, AppError>;
    async fn create_issue(
        &self,
        owner: &str,
        repo: &str,
        issue: &NewIssue,
    ) -> Result<Issue, AppError>;
    async fn issue_options(&self, owner: &str, repo: &str) -> Result<IssueOptions, AppError>;
    async fn my_work(&self) -> Result<MyWork, AppError>;
    async fn pulls(
        &self,
        owner: &str,
        repo: &str,
        state: IssueState,
    ) -> Result<Vec<PullRequest>, AppError>;
    async fn pull(&self, owner: &str, repo: &str, number: u32) -> Result<PrDetails, AppError>;
    async fn create_pull(
        &self,
        owner: &str,
        repo: &str,
        new: &NewPull,
    ) -> Result<CreatedPull, AppError>;
    async fn compare(
        &self,
        owner: &str,
        repo: &str,
        base: &str,
        head: &str,
    ) -> Result<Comparison, AppError>;
    async fn collaborators(&self, owner: &str, repo: &str) -> Result<Vec<Collaborator>, AppError>;
    async fn comment(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        body: &str,
    ) -> Result<(), AppError>;
    async fn review(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        event: ReviewEvent,
        body: &str,
    ) -> Result<(), AppError>;
    async fn merge(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        method: MergeMethod,
        delete_branch: Option<&str>,
    ) -> Result<(), AppError>;

    /// Conversas de revisão do PR, ancoradas nas linhas do diff.
    async fn review_threads(
        &self,
        _owner: &str,
        _repo: &str,
        _number: u32,
    ) -> Result<Vec<ReviewThread>, AppError> {
        Err(inline_review_unsupported())
    }

    /// Envia uma revisão com os comentários na linha num pedido só.
    async fn review_submit(
        &self,
        _owner: &str,
        _repo: &str,
        _number: u32,
        _review: &NewReview,
    ) -> Result<(), AppError> {
        Err(inline_review_unsupported())
    }

    /// Responde a uma conversa de revisão (`comment_id` é o da raiz).
    async fn review_reply(
        &self,
        _owner: &str,
        _repo: &str,
        _number: u32,
        _comment_id: u64,
        _body: &str,
    ) -> Result<(), AppError> {
        Err(inline_review_unsupported())
    }

    /// Resolve (`true`) ou reabre (`false`) uma conversa de revisão.
    async fn review_resolve(&self, _thread_id: &str, _resolved: bool) -> Result<(), AppError> {
        Err(inline_review_unsupported())
    }

    /// Liga (`Some`) ou desliga (`None`) o merge automático de um PR. Provedor
    /// sem o recurso devolve erro (ver `Capabilities::auto_merge`).
    async fn set_auto_merge(
        &self,
        _owner: &str,
        _repo: &str,
        _number: u32,
        _method: Option<MergeMethod>,
    ) -> Result<(), AppError> {
        Err(AppError::new(
            ErrorCode::Forge,
            "Este provedor ainda não tem merge automático",
        ))
    }

    /// PRs abertos com o CI do commit de topo, para o selo no grafo. Quem não
    /// tem isso (ainda) devolve vazio e o grafo fica sem selo.
    async fn pr_heads(&self, _owner: &str, _repo: &str) -> Result<Vec<PrHead>, AppError> {
        Ok(Vec::new())
    }

    // Pipelines (Actions no GitHub).
    async fn runs(&self, owner: &str, repo: &str) -> Result<Vec<PipelineRun>, AppError>;
    async fn run_jobs(
        &self,
        owner: &str,
        repo: &str,
        run: u64,
    ) -> Result<Vec<PipelineJob>, AppError>;
    async fn job_log(&self, owner: &str, repo: &str, job: u64) -> Result<JobLog, AppError>;
    async fn cancel_run(&self, owner: &str, repo: &str, run: u64) -> Result<(), AppError>;
    async fn rerun_failed(&self, owner: &str, repo: &str, run: u64) -> Result<(), AppError>;
    async fn rerun_job(&self, owner: &str, repo: &str, job: u64) -> Result<(), AppError>;
}

fn inline_review_unsupported() -> AppError {
    AppError::new(
        ErrorCode::Forge,
        "Este provedor ainda não suporta comentários na linha",
    )
}

/// Cliente do provedor do remoto, autenticado com o token.
pub fn forge_for(remote: &RemoteRef, token: &str) -> Result<Box<dyn Forge>, AppError> {
    match remote.provider() {
        Some(Provider::GitHub) => Ok(Box::new(GitHub::new(&remote.host, token)?)),
        Some(Provider::GitLab) | None => Err(unsupported_provider(&remote.host)),
    }
}

/// Igual a `forge_for`, para quando só se tem o host (login, "meu trabalho", clonar).
/// Mais permissivo: o login aceita uma instância própria do GitHub (Enterprise
/// Server), como sempre aceitou; só o que é de outro provedor é recusado.
pub fn forge_for_host(host: &str, token: &str) -> Result<Box<dyn Forge>, AppError> {
    if host == "gitlab.com" {
        return Err(unsupported_provider(host));
    }
    Ok(Box::new(GitHub::new(host, token)?))
}

/// Como `forge_for`, para uma conta conhecida (`login`): liga o cache HTTP
/// por conta. Sem conta (ex.: validar um token novo) usa-se `forge_for`.
pub fn forge_for_account(
    remote: &RemoteRef,
    token: &str,
    login: &str,
) -> Result<Box<dyn Forge>, AppError> {
    match remote.provider() {
        Some(Provider::GitHub) => Ok(Box::new(
            GitHub::new(&remote.host, token)?.with_account(login),
        )),
        Some(Provider::GitLab) | None => Err(unsupported_provider(&remote.host)),
    }
}

/// Como `forge_for_host`, para uma conta conhecida (`login`).
pub fn forge_for_host_account(
    host: &str,
    token: &str,
    login: &str,
) -> Result<Box<dyn Forge>, AppError> {
    if host == "gitlab.com" {
        return Err(unsupported_provider(host));
    }
    Ok(Box::new(GitHub::new(host, token)?.with_account(login)))
}

/// Erro de host que não é de um provedor conhecido.
pub fn unsupported_provider(host: &str) -> AppError {
    AppError::new(
        ErrorCode::UnsupportedProvider,
        format!("O Arauto ainda não tem suporte ao provedor de {host:?}"),
    )
}

#[async_trait]
impl Forge for GitHub {
    fn provider(&self) -> Provider {
        Provider::GitHub
    }

    fn capabilities(&self) -> Capabilities {
        Provider::GitHub.capabilities()
    }

    async fn user(&self) -> Result<ForgeAccount, AppError> {
        GitHub::user(self).await
    }
    async fn repos(&self) -> Result<Vec<AccountRepo>, AppError> {
        GitHub::repos(self).await
    }
    async fn issues(
        &self,
        owner: &str,
        repo: &str,
        state: IssueState,
        assignee: Option<&str>,
    ) -> Result<Vec<Issue>, AppError> {
        GitHub::issues(self, owner, repo, state, assignee).await
    }
    async fn assign_issue(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        login: &str,
    ) -> Result<Issue, AppError> {
        GitHub::assign_issue(self, owner, repo, number, login).await
    }
    async fn create_issue(
        &self,
        owner: &str,
        repo: &str,
        issue: &NewIssue,
    ) -> Result<Issue, AppError> {
        GitHub::create_issue(self, owner, repo, issue).await
    }
    async fn issue_options(&self, owner: &str, repo: &str) -> Result<IssueOptions, AppError> {
        GitHub::issue_options(self, owner, repo).await
    }
    async fn my_work(&self) -> Result<MyWork, AppError> {
        GitHub::my_work(self).await
    }
    async fn pulls(
        &self,
        owner: &str,
        repo: &str,
        state: IssueState,
    ) -> Result<Vec<PullRequest>, AppError> {
        GitHub::pulls(self, owner, repo, state).await
    }
    async fn pull(&self, owner: &str, repo: &str, number: u32) -> Result<PrDetails, AppError> {
        GitHub::pull(self, owner, repo, number).await
    }
    async fn create_pull(
        &self,
        owner: &str,
        repo: &str,
        new: &NewPull,
    ) -> Result<CreatedPull, AppError> {
        GitHub::create_pull(self, owner, repo, new).await
    }
    async fn compare(
        &self,
        owner: &str,
        repo: &str,
        base: &str,
        head: &str,
    ) -> Result<Comparison, AppError> {
        GitHub::compare(self, owner, repo, base, head).await
    }
    async fn collaborators(&self, owner: &str, repo: &str) -> Result<Vec<Collaborator>, AppError> {
        GitHub::collaborators(self, owner, repo).await
    }
    async fn comment(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        body: &str,
    ) -> Result<(), AppError> {
        GitHub::comment(self, owner, repo, number, body).await
    }
    async fn review(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        event: ReviewEvent,
        body: &str,
    ) -> Result<(), AppError> {
        GitHub::review(self, owner, repo, number, event, body).await
    }
    async fn merge(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        method: MergeMethod,
        delete_branch: Option<&str>,
    ) -> Result<(), AppError> {
        GitHub::merge(self, owner, repo, number, method, delete_branch).await
    }
    async fn set_auto_merge(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        method: Option<MergeMethod>,
    ) -> Result<(), AppError> {
        GitHub::set_auto_merge(self, owner, repo, number, method).await
    }

    async fn pr_heads(&self, owner: &str, repo: &str) -> Result<Vec<PrHead>, AppError> {
        GitHub::pr_heads(self, owner, repo).await
    }
    async fn review_threads(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
    ) -> Result<Vec<ReviewThread>, AppError> {
        GitHub::review_threads(self, owner, repo, number).await
    }
    async fn review_submit(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        review: &NewReview,
    ) -> Result<(), AppError> {
        GitHub::review_submit(self, owner, repo, number, review).await
    }
    async fn review_reply(
        &self,
        owner: &str,
        repo: &str,
        number: u32,
        comment_id: u64,
        body: &str,
    ) -> Result<(), AppError> {
        GitHub::review_reply(self, owner, repo, number, comment_id, body).await
    }
    async fn review_resolve(&self, thread_id: &str, resolved: bool) -> Result<(), AppError> {
        GitHub::review_resolve(self, thread_id, resolved).await
    }
    async fn runs(&self, owner: &str, repo: &str) -> Result<Vec<PipelineRun>, AppError> {
        GitHub::runs(self, owner, repo).await
    }
    async fn run_jobs(
        &self,
        owner: &str,
        repo: &str,
        run: u64,
    ) -> Result<Vec<PipelineJob>, AppError> {
        GitHub::run_jobs(self, owner, repo, run).await
    }
    async fn job_log(&self, owner: &str, repo: &str, job: u64) -> Result<JobLog, AppError> {
        GitHub::job_log(self, owner, repo, job).await
    }
    async fn cancel_run(&self, owner: &str, repo: &str, run: u64) -> Result<(), AppError> {
        GitHub::cancel_run(self, owner, repo, run).await
    }
    async fn rerun_failed(&self, owner: &str, repo: &str, run: u64) -> Result<(), AppError> {
        GitHub::rerun_failed(self, owner, repo, run).await
    }
    async fn rerun_job(&self, owner: &str, repo: &str, job: u64) -> Result<(), AppError> {
        GitHub::rerun_job(self, owner, repo, job).await
    }
}

#[cfg(test)]
mod tests {
    use arauto_core::ErrorCode;

    use super::*;
    use crate::remote::RemoteRef;
    use crate::types::Provider;

    fn remote(host: &str) -> RemoteRef {
        RemoteRef::new(host, vec!["octo".into(), "app".into()])
    }

    fn code<T>(r: Result<T, arauto_core::AppError>) -> ErrorCode {
        match r {
            Ok(_) => panic!("esperava erro"),
            Err(e) => e.code,
        }
    }

    #[test]
    fn forge_for_picks_github_for_github_com() {
        let f = forge_for(&remote("github.com"), "tok").unwrap();
        assert_eq!(f.provider(), Provider::GitHub);
    }

    #[test]
    fn forge_for_rejects_gitlab_com_for_now() {
        assert_eq!(
            code(forge_for(&remote("gitlab.com"), "tok")),
            ErrorCode::UnsupportedProvider
        );
    }

    #[test]
    fn forge_for_rejects_unknown_hosts_without_panic() {
        for host in ["", "git.exemplo.com", "github.com.evil.io"] {
            assert_eq!(
                code(forge_for(&remote(host), "tok")),
                ErrorCode::UnsupportedProvider,
                "{host:?}"
            );
        }
    }

    #[test]
    fn forge_for_host_keeps_self_hosted_github_and_rejects_gitlab() {
        assert_eq!(
            forge_for_host("github.com", "tok").unwrap().provider(),
            Provider::GitHub
        );
        // Instância própria do GitHub (Enterprise Server): o login por host funcionava antes.
        assert_eq!(
            forge_for_host("git.empresa.com", "tok").unwrap().provider(),
            Provider::GitHub
        );
        assert_eq!(
            code(forge_for_host("gitlab.com", "tok")),
            ErrorCode::UnsupportedProvider
        );
    }

    #[test]
    fn provider_serializes_in_lowercase() {
        assert_eq!(
            serde_json::to_string(&Provider::GitHub).unwrap(),
            "\"github\""
        );
        assert_eq!(
            serde_json::to_string(&Provider::GitLab).unwrap(),
            "\"gitlab\""
        );
    }

    #[test]
    fn forge_for_keeps_token_validation() {
        assert_eq!(
            code(forge_for(&remote("github.com"), "  ")),
            ErrorCode::Auth
        );
        assert_eq!(code(forge_for_host("github.com", "a b")), ErrorCode::Auth);
    }

    /// Provedor que não implementa a revisão na linha recusa com erro claro
    /// (o corpo padrão da trait), sem pânico.
    #[tokio::test]
    async fn inline_review_defaults_to_unsupported() {
        struct Bare;
        #[async_trait]
        impl Forge for Bare {
            fn provider(&self) -> Provider {
                Provider::GitLab
            }
            fn capabilities(&self) -> Capabilities {
                Provider::GitLab.capabilities()
            }
            async fn user(&self) -> Result<ForgeAccount, AppError> {
                unreachable!()
            }
            async fn repos(&self) -> Result<Vec<AccountRepo>, AppError> {
                unreachable!()
            }
            async fn issues(
                &self,
                _: &str,
                _: &str,
                _: IssueState,
                _: Option<&str>,
            ) -> Result<Vec<Issue>, AppError> {
                unreachable!()
            }
            async fn assign_issue(
                &self,
                _: &str,
                _: &str,
                _: u32,
                _: &str,
            ) -> Result<Issue, AppError> {
                unreachable!()
            }
            async fn create_issue(
                &self,
                _: &str,
                _: &str,
                _: &NewIssue,
            ) -> Result<Issue, AppError> {
                unreachable!()
            }
            async fn issue_options(&self, _: &str, _: &str) -> Result<IssueOptions, AppError> {
                unreachable!()
            }
            async fn my_work(&self) -> Result<MyWork, AppError> {
                unreachable!()
            }
            async fn pulls(
                &self,
                _: &str,
                _: &str,
                _: IssueState,
            ) -> Result<Vec<PullRequest>, AppError> {
                unreachable!()
            }
            async fn pull(&self, _: &str, _: &str, _: u32) -> Result<PrDetails, AppError> {
                unreachable!()
            }
            async fn create_pull(
                &self,
                _: &str,
                _: &str,
                _: &NewPull,
            ) -> Result<CreatedPull, AppError> {
                unreachable!()
            }
            async fn compare(
                &self,
                _: &str,
                _: &str,
                _: &str,
                _: &str,
            ) -> Result<Comparison, AppError> {
                unreachable!()
            }
            async fn collaborators(&self, _: &str, _: &str) -> Result<Vec<Collaborator>, AppError> {
                unreachable!()
            }
            async fn comment(&self, _: &str, _: &str, _: u32, _: &str) -> Result<(), AppError> {
                unreachable!()
            }
            async fn review(
                &self,
                _: &str,
                _: &str,
                _: u32,
                _: ReviewEvent,
                _: &str,
            ) -> Result<(), AppError> {
                unreachable!()
            }
            async fn merge(
                &self,
                _: &str,
                _: &str,
                _: u32,
                _: MergeMethod,
                _: Option<&str>,
            ) -> Result<(), AppError> {
                unreachable!()
            }
            async fn runs(&self, _: &str, _: &str) -> Result<Vec<PipelineRun>, AppError> {
                unreachable!()
            }
            async fn run_jobs(
                &self,
                _: &str,
                _: &str,
                _: u64,
            ) -> Result<Vec<PipelineJob>, AppError> {
                unreachable!()
            }
            async fn job_log(&self, _: &str, _: &str, _: u64) -> Result<JobLog, AppError> {
                unreachable!()
            }
            async fn cancel_run(&self, _: &str, _: &str, _: u64) -> Result<(), AppError> {
                unreachable!()
            }
            async fn rerun_failed(&self, _: &str, _: &str, _: u64) -> Result<(), AppError> {
                unreachable!()
            }
            async fn rerun_job(&self, _: &str, _: &str, _: u64) -> Result<(), AppError> {
                unreachable!()
            }
        }
        let f = Bare;
        let review = NewReview {
            head_sha: "abc".into(),
            event: ReviewEvent::Comment,
            body: String::new(),
            comments: vec![],
        };
        assert_eq!(code(f.review_threads("o", "r", 1).await), ErrorCode::Forge);
        assert_eq!(
            code(f.review_submit("o", "r", 1, &review).await),
            ErrorCode::Forge
        );
        assert_eq!(
            code(f.review_reply("o", "r", 1, 2, "x").await),
            ErrorCode::Forge
        );
        assert_eq!(code(f.review_resolve("T", true).await), ErrorCode::Forge);
    }

    #[test]
    fn github_capabilities() {
        let caps = forge_for_host("github.com", "tok").unwrap().capabilities();
        assert!(caps.draft);
        assert!(caps.auto_merge);
        assert!(!caps.merge_after);
        assert!(caps.reviewers_teams);
        assert!(caps.device_flow);
    }
}
