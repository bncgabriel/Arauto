//! GitHub Actions: execuções, jobs, log, cancelar e repetir.

use arauto_core::{AppError, ErrorCode};
use reqwest::{Method, StatusCode, header};
use serde::Deserialize;

use crate::github::{GitHub, api_error, network};
use crate::types::{JobLog, PipelineJob, PipelineRun, PipelineStep};

/// Linhas do fim do log que chegam à interface.
const LOG_TAIL: usize = 2000;

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<ApiRun>,
}

#[derive(Deserialize)]
struct Login {
    login: String,
}

#[derive(Deserialize)]
struct PullRef {
    number: u32,
}

#[derive(Deserialize)]
struct ApiRun {
    id: u64,
    run_number: u32,
    name: Option<String>,
    display_title: Option<String>,
    head_branch: Option<String>,
    head_sha: String,
    event: String,
    status: Option<String>,
    conclusion: Option<String>,
    actor: Option<Login>,
    #[serde(default)]
    pull_requests: Vec<PullRef>,
    created_at: String,
    updated_at: String,
    run_started_at: Option<String>,
    html_url: String,
}

impl From<ApiRun> for PipelineRun {
    fn from(r: ApiRun) -> Self {
        Self {
            id: r.id,
            number: r.run_number,
            workflow: r.name.unwrap_or_else(|| "Workflow".to_owned()),
            title: r.display_title.unwrap_or_default(),
            branch: r.head_branch,
            sha: r.head_sha,
            event: r.event,
            status: r.status.unwrap_or_else(|| "queued".to_owned()),
            conclusion: r.conclusion,
            actor: r.actor.map(|a| a.login).unwrap_or_default(),
            pull: r.pull_requests.first().map(|p| p.number),
            created_at: r.created_at,
            updated_at: r.updated_at,
            started_at: r.run_started_at,
            url: r.html_url,
        }
    }
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<ApiJob>,
}

#[derive(Deserialize)]
struct ApiStep {
    number: u32,
    name: String,
    status: String,
    conclusion: Option<String>,
}

#[derive(Deserialize)]
struct ApiJob {
    id: u64,
    name: String,
    status: String,
    conclusion: Option<String>,
    started_at: Option<String>,
    completed_at: Option<String>,
    runner_name: Option<String>,
    html_url: Option<String>,
    #[serde(default)]
    steps: Vec<ApiStep>,
}

impl From<ApiJob> for PipelineJob {
    fn from(j: ApiJob) -> Self {
        Self {
            id: j.id,
            name: j.name,
            status: j.status,
            conclusion: j.conclusion,
            started_at: j.started_at,
            completed_at: j.completed_at,
            runner: j.runner_name.filter(|r| !r.is_empty()),
            url: j.html_url.unwrap_or_default(),
            steps: j
                .steps
                .into_iter()
                .map(|s| PipelineStep {
                    number: s.number,
                    name: s.name,
                    status: s.status,
                    conclusion: s.conclusion,
                })
                .collect(),
        }
    }
}

impl GitHub {
    /// Execuções mais recentes do repositório (até 30).
    pub async fn runs(&self, owner: &str, repo: &str) -> Result<Vec<PipelineRun>, AppError> {
        let path = format!("{}/actions/runs?per_page=30", Self::repo_path(owner, repo)?);
        let runs: Runs = self.request(Method::GET, &path).await?;
        Ok(runs.workflow_runs.into_iter().map(Into::into).collect())
    }

    /// Jobs da execução (todas as tentativas, a última por nome).
    pub async fn run_jobs(
        &self,
        owner: &str,
        repo: &str,
        run: u64,
    ) -> Result<Vec<PipelineJob>, AppError> {
        let path = format!(
            "{}/actions/runs/{run}/jobs?per_page=100",
            Self::repo_path(owner, repo)?
        );
        let jobs: Jobs = self.request(Method::GET, &path).await?;
        Ok(jobs.jobs.into_iter().map(Into::into).collect())
    }

    /// Fim do log do job, sem carimbos de hora nem cores de terminal.
    pub async fn job_log(&self, owner: &str, repo: &str, job: u64) -> Result<JobLog, AppError> {
        let path = format!("{}/actions/jobs/{job}/logs", Self::repo_path(owner, repo)?);
        // O GitHub responde com um redirecionamento para o arquivo; o reqwest
        // segue e não leva o token para outro host.
        let resp = self
            .http
            .get(format!("{}{path}", self.api))
            .bearer_auth(&self.token)
            .header(header::ACCEPT, "application/vnd.github+json")
            .send()
            .await
            .map_err(network)?;
        match resp.status() {
            s if s.is_success() => {
                let text = resp.text().await.map_err(network)?;
                Ok(tail(&text, LOG_TAIL))
            }
            // Ainda rodando: o log só é publicado no fim.
            StatusCode::NOT_FOUND | StatusCode::GONE => Ok(JobLog {
                available: false,
                first_line: 1,
                lines: Vec::new(),
            }),
            s => Err(api_error(s, false, "")),
        }
    }

    pub async fn cancel_run(&self, owner: &str, repo: &str, run: u64) -> Result<(), AppError> {
        let path = format!(
            "{}/actions/runs/{run}/cancel",
            Self::repo_path(owner, repo)?
        );
        self.post_empty(&path).await
    }

    /// Repete só os jobs que falharam (e os que dependem deles).
    pub async fn rerun_failed(&self, owner: &str, repo: &str, run: u64) -> Result<(), AppError> {
        let path = format!(
            "{}/actions/runs/{run}/rerun-failed-jobs",
            Self::repo_path(owner, repo)?
        );
        self.post_empty(&path).await
    }

    pub async fn rerun_job(&self, owner: &str, repo: &str, job: u64) -> Result<(), AppError> {
        let path = format!("{}/actions/jobs/{job}/rerun", Self::repo_path(owner, repo)?);
        self.post_empty(&path).await
    }

    /// POST sem corpo cuja resposta (202/201) não interessa.
    async fn post_empty(&self, path: &str) -> Result<(), AppError> {
        let resp = self
            .http
            .post(format!("{}{path}", self.api))
            .bearer_auth(&self.token)
            .header(header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(network)?;
        let status = resp.status();
        if status.is_success() {
            return Ok(());
        }
        #[derive(Deserialize)]
        struct Msg {
            message: String,
        }
        let message = resp
            .json::<Msg>()
            .await
            .map(|m| m.message)
            .unwrap_or_default();
        if status == StatusCode::CONFLICT {
            return Err(AppError::new(
                ErrorCode::Forge,
                format!("O GitHub recusou agora: {message}"),
            )
            .with_action("A execução pode já ter terminado; atualize a lista"));
        }
        Err(api_error(status, false, &message))
    }
}

/// Últimas `max` linhas, limpas para a tela.
fn tail(text: &str, max: usize) -> JobLog {
    let lines: Vec<String> = text
        .lines()
        .filter(|l| !strip_timestamp(l).starts_with("##[endgroup]"))
        .map(clean_line)
        .collect();
    let skip = lines.len().saturating_sub(max);
    JobLog {
        available: true,
        first_line: u32::try_from(skip + 1).unwrap_or(u32::MAX),
        lines: lines.into_iter().skip(skip).collect(),
    }
}

/// Tira o carimbo `2026-12-07T10:00:00.1234567Z ` do começo da linha.
fn strip_timestamp(line: &str) -> &str {
    let line = line.trim_start_matches('\u{feff}');
    match line.split_once(' ') {
        Some((ts, rest))
            if ts.len() >= 20
                && ts.ends_with('Z')
                && ts.as_bytes()[4] == b'-'
                && ts.as_bytes()[10] == b'T' =>
        {
            rest
        }
        _ => line,
    }
}

/// Sem carimbo, sem sequências de cor e com os marcadores `##[...]` legíveis.
fn clean_line(line: &str) -> String {
    let line = strip_timestamp(line);
    let line = line
        .strip_prefix("##[group]")
        .or_else(|| line.strip_prefix("##[command]"))
        .unwrap_or(line);
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // CSI: ESC [ parâmetros letra.
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if c.is_control() && c != '\t' {
            continue;
        }
        out.push(c);
    }
    if let Some(rest) = out.strip_prefix("##[error]") {
        return format!("Erro: {rest}");
    }
    if let Some(rest) = out.strip_prefix("##[warning]") {
        return format!("Aviso: {rest}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn runs_map_fields_and_pull() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/actions/runs"))
            .and(query_param("per_page", "30"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "total_count": 1,
                "workflow_runs": [{
                    "id": 12345678901u64, "run_number": 413, "name": "CI",
                    "display_title": "feat: x", "head_branch": "feat/x", "head_sha": "abc",
                    "event": "pull_request", "status": "in_progress", "conclusion": null,
                    "actor": {"login": "ana"}, "pull_requests": [{"number": 42}],
                    "created_at": "2026-12-07T10:00:00Z", "updated_at": "2026-12-07T10:01:00Z",
                    "run_started_at": "2026-12-07T10:00:05Z",
                    "html_url": "https://github.com/octo/app/actions/runs/12345678901"
                }]
            })))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let runs = gh.runs("octo", "app").await.unwrap();
        assert_eq!(runs[0].id, 12_345_678_901);
        assert_eq!(runs[0].number, 413);
        assert_eq!(runs[0].pull, Some(42));
        assert_eq!(runs[0].status, "in_progress");
        assert_eq!(runs[0].actor, "ana");
    }

    #[tokio::test]
    async fn jobs_keep_steps() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/actions/runs/7/jobs"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "total_count": 1,
                "jobs": [{
                    "id": 9, "name": "test (ubuntu)", "status": "completed",
                    "conclusion": "failure", "started_at": "2026-12-07T10:00:00Z",
                    "completed_at": "2026-12-07T10:02:00Z", "runner_name": "",
                    "html_url": "https://github.com/x",
                    "steps": [{"number": 1, "name": "Checkout", "status": "completed", "conclusion": "success"}]
                }]
            })))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let jobs = gh.run_jobs("octo", "app", 7).await.unwrap();
        assert_eq!(jobs[0].conclusion.as_deref(), Some("failure"));
        assert_eq!(jobs[0].runner, None);
        assert_eq!(jobs[0].steps[0].name, "Checkout");
    }

    #[tokio::test]
    async fn log_follows_redirect_and_cleans_lines() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/actions/jobs/9/logs"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", format!("{}/blob/log.txt", server.uri())),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/blob/log.txt"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                "\u{feff}2026-12-07T10:00:00.1234567Z ##[group]Run cargo test\n\
                 2026-12-07T10:00:01.0000000Z \u{1b}[32mok\u{1b}[0m\n\
                 2026-12-07T10:00:02.0000000Z ##[endgroup]\n\
                 2026-12-07T10:00:03.0000000Z ##[error]Process completed with exit code 1.\n",
            ))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        let log = gh.job_log("octo", "app", 9).await.unwrap();
        assert!(log.available);
        assert_eq!(
            log.lines,
            [
                "Run cargo test",
                "ok",
                "Erro: Process completed with exit code 1."
            ]
        );
    }

    #[tokio::test]
    async fn log_of_running_job_is_unavailable() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/repos/octo/app/actions/jobs/9/logs"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        assert!(!gh.job_log("octo", "app", 9).await.unwrap().available);
    }

    #[tokio::test]
    async fn cancel_and_rerun_accept_empty_bodies() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/repos/octo/app/actions/runs/7/cancel"))
            .respond_with(ResponseTemplate::new(202))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/repos/octo/app/actions/jobs/9/rerun"))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/repos/octo/app/actions/runs/8/rerun-failed-jobs"))
            .respond_with(
                ResponseTemplate::new(409)
                    .set_body_json(serde_json::json!({"message": "already running"})),
            )
            .mount(&server)
            .await;
        let gh = GitHub::with_api("github.com", &server.uri(), "tok").unwrap();
        gh.cancel_run("octo", "app", 7).await.unwrap();
        gh.rerun_job("octo", "app", 9).await.unwrap();
        assert!(gh.rerun_failed("octo", "app", 8).await.is_err());
    }

    #[test]
    fn tail_keeps_last_lines_with_numbering() {
        let text: String = (1..=5).map(|i| format!("linha {i}\n")).collect();
        let log = tail(&text, 2);
        assert_eq!(log.first_line, 4);
        assert_eq!(log.lines, ["linha 4", "linha 5"]);
    }
}
