//! Selo de PR e CI no grafo: os PRs abertos com o estado do CI do commit de topo.

use arauto_core::AppError;
use futures_util::future::join_all;
use reqwest::Method;
use serde::Deserialize;

use crate::github::GitHub;
use crate::types::{CiState, PrHead};

/// Quantos PRs (os mais recentes) têm o CI consultado.
const MAX_PR_HEADS: usize = 30;
/// Consultas de CI feitas ao mesmo tempo.
const PARALLEL: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Signal {
    Success,
    Failure,
    Pending,
}

/// Falha > pendente > sucesso; sem nenhum sinal, `None`.
pub(crate) fn combine_ci(signals: impl IntoIterator<Item = Signal>) -> CiState {
    let mut state = CiState::None;
    for signal in signals {
        match signal {
            Signal::Failure => return CiState::Failure,
            Signal::Pending => state = CiState::Pending,
            Signal::Success if state == CiState::None => state = CiState::Success,
            Signal::Success => {}
        }
    }
    state
}

/// Um check run: o que ainda não terminou é pendente.
pub(crate) fn check_signal(status: &str, conclusion: Option<&str>) -> Option<Signal> {
    if status != "completed" {
        return Some(Signal::Pending);
    }
    match conclusion? {
        "success" | "neutral" | "skipped" => Some(Signal::Success),
        // Cancelado, expirado, a pedir ação ou um valor que ainda não existe:
        // o ponto só tem três cores, e "não passou" é vermelho.
        _ => Some(Signal::Failure),
    }
}

/// O status combinado de um commit. Sem nenhum contexto (`total == 0`) a API
/// diz "pending", e isso não é sinal de nada.
pub(crate) fn status_signal(state: &str, total: u32) -> Option<Signal> {
    if total == 0 {
        return None;
    }
    match state {
        "success" => Some(Signal::Success),
        "pending" => Some(Signal::Pending),
        _ => Some(Signal::Failure),
    }
}

/// SHA-1 (40) ou SHA-256 (64) em hexadecimal: o único formato que entra no
/// caminho de uma requisição. Devolve em minúsculas.
fn valid_sha(sha: &str) -> Option<String> {
    let ok = matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit());
    ok.then(|| sha.to_ascii_lowercase())
}

#[derive(Deserialize)]
struct ListedPull {
    number: u32,
    #[serde(default)]
    draft: bool,
    html_url: String,
    head: ListedHead,
}

#[derive(Deserialize)]
struct ListedHead {
    sha: String,
}

#[derive(Deserialize)]
struct CombinedStatus {
    state: String,
    #[serde(default)]
    total_count: u32,
}

#[derive(Deserialize)]
struct CheckRuns {
    check_runs: Vec<RunState>,
}

#[derive(Deserialize)]
struct RunState {
    status: String,
    conclusion: Option<String>,
}

impl GitHub {
    /// PRs abertos (os 30 mais recentes) com o estado do CI do
    /// commit de topo. Só a lista de PRs propaga erro: se uma das consultas de
    /// CI falhar (token sem o escopo, rede), aquela fonte é ignorada.
    pub async fn pr_heads(&self, owner: &str, repo: &str) -> Result<Vec<PrHead>, AppError> {
        let base = Self::repo_path(owner, repo)?;
        let list = format!("{base}/pulls?state=open&per_page=100&sort=updated&direction=desc");
        let pulls: Vec<ListedPull> = self.request(Method::GET, &list).await?;
        let pulls: Vec<(ListedPull, String)> = pulls
            .into_iter()
            .filter_map(|p| {
                let sha = valid_sha(&p.head.sha)?;
                Some((p, sha))
            })
            .take(MAX_PR_HEADS)
            .collect();
        let mut out = Vec::with_capacity(pulls.len());
        for chunk in pulls.chunks(PARALLEL) {
            let states = join_all(chunk.iter().map(|(_, sha)| self.ci_of(&base, sha))).await;
            for ((p, sha), ci_state) in chunk.iter().zip(states) {
                out.push(PrHead {
                    number: p.number,
                    head_sha: sha.clone(),
                    url: p.html_url.clone(),
                    draft: p.draft,
                    ci_state,
                });
            }
        }
        Ok(out)
    }

    /// Estado do CI de um commit: status combinado e check runs, juntos.
    async fn ci_of(&self, base: &str, sha: &str) -> CiState {
        let status_path = format!("{base}/commits/{sha}/status");
        let checks_path = format!("{base}/commits/{sha}/check-runs?per_page=100");
        let (status, checks) = tokio::join!(
            self.request::<CombinedStatus>(Method::GET, &status_path),
            self.request::<CheckRuns>(Method::GET, &checks_path),
        );
        let from_status = status
            .ok()
            .and_then(|s| status_signal(&s.state, s.total_count));
        let from_checks = checks
            .ok()
            .into_iter()
            .flat_map(|c| c.check_runs)
            .filter_map(|r| check_signal(&r.status, r.conclusion.as_deref()));
        combine_ci(from_status.into_iter().chain(from_checks))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use arauto_core::ErrorCode;
    use serde_json::json;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::forge::Forge;
    use crate::http_cache::RetryPolicy;

    fn sha(c: char) -> String {
        c.to_string().repeat(40)
    }

    fn client(server: &MockServer) -> GitHub {
        // Sem espera nem cache: o teste não depende do relógio nem do disco.
        GitHub::with_api("github.com", &server.uri(), "tok")
            .unwrap()
            .with_http_cache(
                None,
                None,
                RetryPolicy {
                    attempts: 1,
                    base: Duration::from_millis(1),
                    max_wait: Duration::ZERO,
                },
            )
    }

    fn pr(number: u32, head: &str, draft: bool) -> serde_json::Value {
        json!({
            "number": number, "draft": draft,
            "html_url": format!("https://github.com/octo/app/pull/{number}"),
            "head": {"sha": head, "ref": "x"}, "base": {"sha": "b", "ref": "main"},
            "title": "t", "state": "open", "updated_at": "2026-12-01T10:00:00Z"
        })
    }

    async fn list(server: &MockServer, prs: Vec<serde_json::Value>) {
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/pulls"))
            .and(query_param("state", "open"))
            .respond_with(ResponseTemplate::new(200).set_body_json(prs))
            .expect(1)
            .mount(server)
            .await;
    }

    async fn status(server: &MockServer, sha: &str, state: &str, total: u32) {
        Mock::given(method("GET"))
            .and(path(format!("/repos/octo/app/commits/{sha}/status")))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"state": state, "total_count": total})),
            )
            .mount(server)
            .await;
    }

    async fn checks(server: &MockServer, sha: &str, runs: &[(&str, Option<&str>)]) {
        let runs: Vec<_> = runs
            .iter()
            .map(|(s, c)| json!({"name": "job", "status": s, "conclusion": c}))
            .collect();
        Mock::given(method("GET"))
            .and(path(format!("/repos/octo/app/commits/{sha}/check-runs")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"check_runs": runs})))
            .mount(server)
            .await;
    }

    async fn heads_of(server: &MockServer) -> Vec<PrHead> {
        client(server).pr_heads("octo", "app").await.unwrap()
    }

    #[tokio::test]
    async fn combines_checks_and_status_per_pr() {
        let server = MockServer::start().await;
        let (a, b) = (sha('a'), sha('b'));
        list(&server, vec![pr(1, &a, false), pr(2, &b, true)]).await;
        status(&server, &a, "success", 1).await;
        checks(&server, &a, &[("completed", Some("success"))]).await;
        status(&server, &b, "success", 1).await;
        checks(&server, &b, &[("completed", Some("failure"))]).await;
        let heads = heads_of(&server).await;
        assert_eq!(
            heads,
            vec![
                PrHead {
                    number: 1,
                    head_sha: a,
                    url: "https://github.com/octo/app/pull/1".into(),
                    draft: false,
                    ci_state: CiState::Success,
                },
                PrHead {
                    number: 2,
                    head_sha: b,
                    url: "https://github.com/octo/app/pull/2".into(),
                    draft: true,
                    ci_state: CiState::Failure,
                },
            ]
        );
    }

    #[tokio::test]
    async fn pending_when_a_check_is_running_and_none_failed() {
        let server = MockServer::start().await;
        let a = sha('a');
        list(&server, vec![pr(1, &a, false)]).await;
        status(&server, &a, "success", 1).await;
        checks(
            &server,
            &a,
            &[("completed", Some("success")), ("in_progress", None)],
        )
        .await;
        assert_eq!(heads_of(&server).await[0].ci_state, CiState::Pending);
    }

    #[tokio::test]
    async fn failure_beats_pending() {
        let server = MockServer::start().await;
        let a = sha('a');
        list(&server, vec![pr(1, &a, false)]).await;
        status(&server, &a, "pending", 1).await;
        checks(
            &server,
            &a,
            &[("queued", None), ("completed", Some("timed_out"))],
        )
        .await;
        assert_eq!(heads_of(&server).await[0].ci_state, CiState::Failure);
    }

    #[tokio::test]
    async fn status_error_state_is_failure() {
        let server = MockServer::start().await;
        let a = sha('a');
        list(&server, vec![pr(1, &a, false)]).await;
        status(&server, &a, "error", 2).await;
        checks(&server, &a, &[]).await;
        assert_eq!(heads_of(&server).await[0].ci_state, CiState::Failure);
    }

    #[tokio::test]
    async fn status_without_contexts_is_none() {
        let server = MockServer::start().await;
        let a = sha('a');
        list(&server, vec![pr(1, &a, false)]).await;
        status(&server, &a, "pending", 0).await;
        checks(&server, &a, &[]).await;
        assert_eq!(heads_of(&server).await[0].ci_state, CiState::None);
    }

    #[tokio::test]
    async fn tolerates_a_source_that_fails() {
        let server = MockServer::start().await;
        let (a, b) = (sha('a'), sha('b'));
        list(&server, vec![pr(1, &a, false), pr(2, &b, false)]).await;
        // PR 1: check runs negados (token sem o escopo), o status vale.
        status(&server, &a, "success", 1).await;
        Mock::given(path(format!("/repos/octo/app/commits/{a}/check-runs")))
            .respond_with(ResponseTemplate::new(403).set_body_json(json!({"message": "no"})))
            .mount(&server)
            .await;
        // PR 2: as duas fontes negadas.
        for p in ["status", "check-runs"] {
            Mock::given(path(format!("/repos/octo/app/commits/{b}/{p}")))
                .respond_with(ResponseTemplate::new(404))
                .mount(&server)
                .await;
        }
        let heads = heads_of(&server).await;
        assert_eq!(heads[0].ci_state, CiState::Success);
        assert_eq!(heads[1].ci_state, CiState::None);
    }

    #[tokio::test]
    async fn keeps_only_the_most_recent_30() {
        let server = MockServer::start().await;
        let prs: Vec<_> = (1..=35)
            .map(|n| pr(n, &format!("{n:040x}"), false))
            .collect();
        list(&server, prs).await;
        for n in 1..=35u32 {
            let s = format!("{n:040x}");
            checks(&server, &s, &[("completed", Some("success"))]).await;
            status(&server, &s, "success", 1).await;
        }
        let heads = heads_of(&server).await;
        assert_eq!(heads.len(), 30);
        assert_eq!(heads[0].number, 1);
        assert_eq!(heads[29].number, 30);
        // 1 lista + 30 status + 30 check runs: nada além disso.
        let received = server.received_requests().await.unwrap();
        assert_eq!(received.len(), 61);
    }

    #[tokio::test]
    async fn ignores_invalid_sha_without_requesting_it() {
        let server = MockServer::start().await;
        let ok = sha('c');
        list(&server, vec![pr(1, "../../x", false), pr(2, &ok, false)]).await;
        status(&server, &ok, "success", 1).await;
        checks(&server, &ok, &[]).await;
        let heads = heads_of(&server).await;
        assert_eq!(heads.len(), 1);
        assert_eq!(heads[0].number, 2);
        assert_eq!(server.received_requests().await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn accepts_sha256_and_lowercases() {
        let server = MockServer::start().await;
        let long = "AB".repeat(32);
        list(&server, vec![pr(1, &long, false)]).await;
        let lower = long.to_ascii_lowercase();
        status(&server, &lower, "success", 1).await;
        checks(&server, &lower, &[]).await;
        let heads = heads_of(&server).await;
        assert_eq!(heads[0].head_sha, lower);
        assert_eq!(heads[0].ci_state, CiState::Success);
    }

    #[tokio::test]
    async fn propagates_a_list_error() {
        let server = MockServer::start().await;
        Mock::given(path("/repos/octo/app/pulls"))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({"message": "Bad"})))
            .mount(&server)
            .await;
        let err = client(&server).pr_heads("octo", "app").await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Auth);
    }

    #[tokio::test]
    async fn two_prs_on_the_same_commit_are_both_returned() {
        let server = MockServer::start().await;
        let a = sha('a');
        list(&server, vec![pr(7, &a, false), pr(9, &a, false)]).await;
        status(&server, &a, "success", 1).await;
        checks(&server, &a, &[]).await;
        let heads = heads_of(&server).await;
        assert_eq!(heads.iter().map(|h| h.number).collect::<Vec<_>>(), [7, 9]);
        assert!(heads.iter().all(|h| h.head_sha == a));
    }

    #[tokio::test]
    async fn the_trait_reaches_the_github_implementation() {
        let server = MockServer::start().await;
        let a = sha('a');
        list(&server, vec![pr(1, &a, false)]).await;
        status(&server, &a, "success", 1).await;
        checks(&server, &a, &[]).await;
        let forge: Box<dyn Forge> = Box::new(client(&server));
        assert_eq!(forge.pr_heads("octo", "app").await.unwrap().len(), 1);
    }

    #[test]
    fn combine_ci_table() {
        use Signal::{Failure as F, Pending as P, Success as S};
        let cases: [(&[Signal], CiState); 6] = [
            (&[], CiState::None),
            (&[S, S], CiState::Success),
            (&[S, P], CiState::Pending),
            (&[P, F, S], CiState::Failure),
            (&[F], CiState::Failure),
            (&[P], CiState::Pending),
        ];
        for (signals, want) in cases {
            assert_eq!(combine_ci(signals.iter().copied()), want, "{signals:?}");
        }
    }

    #[test]
    fn check_signals() {
        use Signal::{Failure as F, Pending as P, Success as S};
        for (status, conclusion, want) in [
            ("queued", None, Some(P)),
            ("in_progress", None, Some(P)),
            ("completed", Some("success"), Some(S)),
            ("completed", Some("neutral"), Some(S)),
            ("completed", Some("skipped"), Some(S)),
            ("completed", Some("failure"), Some(F)),
            ("completed", Some("cancelled"), Some(F)),
            ("completed", Some("timed_out"), Some(F)),
            ("completed", Some("action_required"), Some(F)),
            ("completed", Some("startup_failure"), Some(F)),
            ("completed", Some("stale"), Some(F)),
            ("completed", None, None),
            ("completed", Some("algo_novo"), Some(F)),
        ] {
            assert_eq!(
                check_signal(status, conclusion),
                want,
                "{status} {conclusion:?}"
            );
        }
    }

    #[test]
    fn status_signals() {
        use Signal::{Failure as F, Pending as P, Success as S};
        assert_eq!(status_signal("success", 1), Some(S));
        assert_eq!(status_signal("failure", 1), Some(F));
        assert_eq!(status_signal("error", 1), Some(F));
        assert_eq!(status_signal("pending", 1), Some(P));
        assert_eq!(status_signal("pending", 0), None);
        assert_eq!(status_signal("success", 0), None);
    }
}
