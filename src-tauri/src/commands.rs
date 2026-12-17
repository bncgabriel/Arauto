//! Comandos IPC. Leituras rodam fora da thread principal; escritas passam pela
//! fila de operações (uma por vez por repositório) e, ao terminar, o grafo é
//! recalculado e a interface recebe `repo://changed`.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arauto_core::{AppError, ErrorCode, JobContext, JobId, JobKind};
use arauto_forge::{
    AccountRepo, Capabilities, Check, Comparison, CreatedPull, DeviceCode, DeviceFlow, Forge,
    ForgeAccount, ForgeRepo, GITHUB_CLIENT_ID, GITHUB_SCOPES, Issue, IssueOptions, IssueState,
    JobLog, Label, MergeMethod, Milestone, MyWork, NewIssue, NewPull, NewReview, PipelineJob,
    PipelineRun, Poll, PrComment, PrCommit, PrHead, PrReview, Provider, PullRequest, RemoteRef,
    ReviewEvent, ReviewThread, forge_for_account, forge_for_host, forge_for_host_account,
    login_http_client, parse_remote, unsupported_provider,
};
use arauto_forge::{
    Detector, Instance, InstanceKind, capabilities_for, guess_kind, parse_instance_input,
};
use arauto_git::GitCli;
use arauto_git::config;
use arauto_git::diff::{self, CommitStat, FileDiff, HunkAction};
use arauto_git::history::{self, Blame, FileCommit};
use arauto_git::lfs;
use arauto_git::ops::{self, ResetMode, StashAction};
use arauto_git::purge::{self, PurgeBackup, PurgeCleanup, PurgeOutcome, PurgePreview};
use arauto_git::refs::{self, CommitDetails, PendingOp, RefInfo, StashInfo};
use arauto_git::status::{self, WorkingStatus};
use arauto_git::submodule::{self, Submodule};
use arauto_git::undo::{self, UndoHistory, UndoState};
use arauto_git::worktree::{self, Worktree};
use arauto_git::worktree_file;
use arauto_repo::{GraphFilter, RepoSession};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use ts_rs::TS;

use crate::REPO_CHANGED;
use crate::state::{AppInfo, AppState, OpenRepo, RepoSummary, build_app_info};
use crate::watcher::{self, RepoChanged};

type Result<T> = std::result::Result<T, AppError>;

fn internal(e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::Internal, e.to_string())
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        app_info,
        startup_repo,
        repo_open,
        repo_close,
        repo_refresh,
        repo_init,
        repo_clone,
        trust_repo,
        untrust_repo,
        is_trusted,
        trusted_repos,
        undo_state,
        undo,
        redo,
        job_cancel,
        graph_window,
        graph_search,
        graph_index_of,
        set_graph_filter,
        repo_status,
        file_diff,
        commit_diff,
        commit_stats,
        commit_details,
        file_history,
        file_blame,
        commit_file_diff,
        file_blob,
        apply_hunk,
        apply_lines,
        stage_paths,
        unstage_paths,
        discard_paths,
        ignore_pattern,
        commit,
        last_commit_message,
        commit_settings,
        git_setup,
        repo_config,
        repo_config_set,
        ssh_public_keys,
        crate::network::network_configure,
        crate::network::cert_add,
        crate::network::cert_remove,
        crate::network::network_test,
        conflict_file,
        merge_preview,
        read_worktree_file,
        write_worktree_file,
        rebase_plan,
        rebase_interactive,
        resolve_conflict,
        checkout,
        checkout_remote,
        checkout_detached,
        worktrees,
        worktree_add,
        worktree_remove,
        worktree_prune,
        create_branch,
        rename_branch,
        delete_branch,
        delete_remote_branch,
        merge,
        merge_into,
        rebase,
        cherry_pick,
        revert,
        reset,
        resolve_pending,
        stash_push,
        stash_action,
        create_tag,
        delete_tag,
        push_tag,
        fetch,
        pull,
        submodules,
        submodule_update,
        lfs_file,
        lfs_pull,
        lfs_track,
        push,
        repo_forge,
        forge_account,
        forge_login,
        detect_instance,
        forge_logout,
        forge_repos,
        forge_device_start,
        forge_device_wait,
        forge_device_cancel,
        forge_issues,
        forge_issue_options,
        forge_issue_assign,
        forge_issue_create,
        forge_pulls,
        forge_pr_heads,
        forge_pull,
        forge_pull_options,
        forge_pull_compare,
        forge_pull_create,
        forge_pull_comment,
        forge_pull_review,
        forge_pull_threads,
        forge_pull_review_submit,
        forge_pull_reply,
        forge_pull_resolve,
        forge_pull_merge,
        forge_pull_auto_merge,
        forge_runs,
        forge_run_jobs,
        forge_job_log,
        forge_run_cancel,
        forge_run_rerun_failed,
        forge_job_rerun,
        fetch_pull,
        forge_my_work,
        paths_missing,
        forge_capabilities,
        askpass_reply,
        history_purge_preview,
        history_purge,
        history_purge_backups,
        history_purge_undo,
        history_purge_cleanup,
        history_purge_push,
        history_purge_untrack,
    ]
}

#[tauri::command]
fn askpass_reply(
    id: u32,
    answer: Option<String>,
    broker: State<'_, std::sync::Arc<crate::askpass::Broker>>,
) -> bool {
    broker.reply(id, answer)
}

#[tauri::command]
fn app_info(state: State<'_, AppState>) -> AppInfo {
    build_app_info(&state.git)
}

/// Repositório para abrir ao iniciar: primeiro argumento da linha de comando
/// ou a variável `ARAUTO_OPEN`.
#[tauri::command]
fn startup_repo() -> Option<String> {
    std::env::args()
        .skip(1)
        .find(|a| !a.starts_with('-'))
        .or_else(|| std::env::var("ARAUTO_OPEN").ok())
        .filter(|p| !p.trim().is_empty())
}

// --- Abrir, fechar, atualizar ---

/// Caminho digitado pelo usuário: sem espaços nas pontas e com `~` no começo
/// trocado pela pasta pessoal (o shell faz isso, o sistema de arquivos não).
fn user_path(input: &str) -> PathBuf {
    let input = input.trim();
    let home = || std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    if input == "~"
        && let Some(h) = home()
    {
        return PathBuf::from(h);
    }
    if let Some(rest) = input
        .strip_prefix("~/")
        .or_else(|| input.strip_prefix("~\\"))
        && let Some(h) = home()
    {
        return PathBuf::from(h).join(rest);
    }
    PathBuf::from(input)
}

async fn load_session(path: PathBuf, ctx: Option<JobContext>) -> Result<Arc<RepoSession>> {
    load_session_filtered(path, GraphFilter::default(), ctx).await
}

async fn load_session_filtered(
    path: PathBuf,
    filter: GraphFilter,
    ctx: Option<JobContext>,
) -> Result<Arc<RepoSession>> {
    tauri::async_runtime::spawn_blocking(move || {
        RepoSession::open_filtered(&path, &filter, |n| {
            if let Some(ctx) = &ctx {
                ctx.progress(format!("{n} commits lidos"), None);
            }
        })
    })
    .await
    .map_err(internal)?
}

async fn register(
    app: &AppHandle,
    state: &AppState,
    session: Arc<RepoSession>,
) -> Result<RepoSummary> {
    let id = state.next_id();
    let git_dir = refs::git_dir(&state.git()?, session.path()).await?;
    let watcher = watcher::watch(
        app.clone(),
        state.git()?,
        id,
        session.path().to_owned(),
        git_dir,
    )
    .map_err(|e| tracing::warn!(error = %e, "sem observação de arquivos"))
    .ok();
    let summary = state.summary(id, &session);
    state.repos.lock().unwrap().insert(
        id,
        OpenRepo {
            session,
            _watcher: watcher,
        },
    );
    Ok(summary)
}

#[tauri::command]
async fn repo_open(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<RepoSummary> {
    let target = user_path(&path);
    let (_, handle) = state
        .jobs
        .submit(path, JobKind::Read, "Abrir repositório", move |ctx| {
            load_session(target, Some(ctx))
        });
    let session = handle.await.map_err(internal)??;
    register(&app, &state, session).await
}

#[tauri::command]
fn repo_close(state: State<'_, AppState>, repo: u32) {
    state.repos.lock().unwrap().remove(&repo);
}

/// Recalcula o grafo (refs mudaram) mantendo o mesmo id.
#[tauri::command]
async fn repo_refresh(state: State<'_, AppState>, repo: u32) -> Result<RepoSummary> {
    let current = state.session(repo)?;
    let session =
        load_session_filtered(current.path().to_owned(), current.filter().clone(), None).await?;
    let summary = state.summary(repo, &session);
    if let Some(open) = state.repos.lock().unwrap().get_mut(&repo) {
        open.session = session;
    }
    Ok(summary)
}

#[tauri::command]
async fn repo_init(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    branch: Option<String>,
) -> Result<RepoSummary> {
    let target = user_path(&path);
    // `git init` numa pasta que já é repositório só o reinicializa: não vira confiável.
    let created = !target.join(".git").exists();
    ops::init(&state.git()?, &target, branch.as_deref()).await?;
    if created {
        state.trust(&target)?;
    }
    let session = load_session(target, None).await?;
    register(&app, &state, session).await
}

#[tauri::command]
async fn repo_clone(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    dest: String,
    submodules: Option<bool>,
    shallow: Option<bool>,
    branch: Option<String>,
) -> Result<RepoSummary> {
    let git = state.git()?;
    let target = user_path(&dest);
    let t = target.clone();
    let opts = ops::CloneOptions {
        submodules: submodules.unwrap_or(false),
        shallow: shallow.unwrap_or(false),
        branch: branch.filter(|b| !b.trim().is_empty()),
    };
    let (_, handle) = state.jobs.submit(
        dest,
        JobKind::Write,
        "Clonar repositório",
        move |ctx| async move { ops::clone(&git, &url, &t, opts, &ctx).await },
    );
    handle.await.map_err(internal)??;
    // Clonado pelo app: confiável.
    state.trust(&target)?;
    let session = load_session(target, None).await?;
    register(&app, &state, session).await
}

/// Passa a confiar no repositório (hooks e filtros dele voltam a rodar).
#[tauri::command]
fn trust_repo(state: State<'_, AppState>, path: String) -> Result<()> {
    state.trust(&user_path(&path))
}

#[tauri::command]
fn untrust_repo(state: State<'_, AppState>, path: String) -> Result<()> {
    state.untrust(&user_path(&path))
}

#[tauri::command]
fn is_trusted(state: State<'_, AppState>, path: String) -> bool {
    state.is_trusted(&user_path(&path))
}

/// Repositórios confiáveis, para a lista das configurações.
#[tauri::command]
fn trusted_repos(state: State<'_, AppState>) -> Result<Vec<String>> {
    Ok(state
        .trusted_list()?
        .iter()
        .map(|p| p.display().to_string())
        .collect())
}

/// Pede o cancelamento de uma operação da fila (ex.: um clone demorado).
#[tauri::command]
fn job_cancel(state: State<'_, AppState>, id: u64) -> bool {
    state.jobs.cancel(JobId(id))
}

// --- Grafo ---

/// Linhas `start..start + count` do grafo no formato binário de `arauto_repo::wire`.
#[tauri::command]
async fn graph_window(
    state: State<'_, AppState>,
    repo: u32,
    start: u32,
    count: u32,
) -> Result<tauri::ipc::Response> {
    let session = state.session(repo)?;
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let (start, count) = (start as usize, count.min(2000) as usize);
        let rows = session.window(start, count)?;
        Ok::<_, AppError>(arauto_repo::wire::encode_window(
            start,
            session.len(),
            session.max_width(),
            &rows,
        ))
    })
    .await
    .map_err(internal)??;
    Ok(tauri::ipc::Response::new(bytes))
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SearchHit {
    pub index: u32,
    pub id: String,
    pub summary: String,
    pub author_name: String,
    pub author_time: i64,
}

#[tauri::command]
async fn graph_search(
    state: State<'_, AppState>,
    repo: u32,
    query: String,
) -> Result<Vec<SearchHit>> {
    let session = state.session(repo)?;
    tauri::async_runtime::spawn_blocking(move || {
        Ok(session
            .search(&query, 100)?
            .into_iter()
            .map(|h| SearchHit {
                index: h.index as u32,
                id: h.id,
                summary: h.summary,
                author_name: h.author_name,
                author_time: h.author_time,
            })
            .collect())
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
async fn graph_index_of(state: State<'_, AppState>, repo: u32, id: String) -> Result<Option<u32>> {
    let session = state.session(repo)?;
    tauri::async_runtime::spawn_blocking(move || session.index_of(&id).map(|i| i as u32))
        .await
        .map_err(internal)
}

/// Esconde ou isola branches no grafo e recalcula as linhas. O HEAD nunca é
/// ocultado: pedir isso é recusado. Avisa a interface com `repo://changed`.
#[tauri::command]
async fn set_graph_filter(
    app: AppHandle,
    state: State<'_, AppState>,
    repo: u32,
    filter: GraphFilter,
) -> Result<RepoSummary> {
    let current = state.session(repo)?;
    current.check_filter(&filter)?;
    let session = load_session_filtered(current.path().to_owned(), filter, None).await?;
    let summary = state.summary(repo, &session);
    if let Some(open) = state.repos.lock().unwrap().get_mut(&repo) {
        open.session = session;
    }
    let _ = app.emit(
        REPO_CHANGED,
        RepoChanged {
            repo,
            refs: true,
            files: false,
        },
    );
    Ok(summary)
}

// --- Leituras ---

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct RepoStatus {
    pub working: WorkingStatus,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<PendingOp>,
    pub refs: Vec<RefInfo>,
    pub stashes: Vec<StashInfo>,
    pub remotes: Vec<String>,
}

#[tauri::command]
async fn repo_status(state: State<'_, AppState>, repo: u32) -> Result<RepoStatus> {
    let (git, path) = (state.git()?, state.session(repo)?.path().to_owned());
    let (working, refs_list, stashes, remotes, git_dir) = tokio::try_join!(
        status::status(&git, &path),
        refs::list_refs(&git, &path),
        refs::list_stashes(&git, &path),
        ops::remotes(&git, &path),
        refs::git_dir(&git, &path),
    )?;
    Ok(RepoStatus {
        working,
        pending: refs::pending_op(&git_dir),
        refs: refs_list,
        stashes,
        remotes,
    })
}

#[tauri::command]
async fn file_diff(
    state: State<'_, AppState>,
    repo: u32,
    path: String,
    staged: bool,
    untracked: bool,
) -> Result<FileDiff> {
    let root = state.session(repo)?.path().to_owned();
    diff::file_diff(&state.git()?, &root, &path, staged, untracked).await
}

#[tauri::command]
async fn commit_diff(
    state: State<'_, AppState>,
    repo: u32,
    commit: String,
) -> Result<Vec<FileDiff>> {
    let root = state.session(repo)?.path().to_owned();
    diff::commit_diff(&state.git()?, &root, &commit).await
}

/// Arquivos e linhas alterados por commit, para a coluna de alterações do grafo.
#[tauri::command]
async fn commit_stats(
    state: State<'_, AppState>,
    repo: u32,
    ids: Vec<String>,
) -> Result<Vec<CommitStat>> {
    if ids.len() > 1000 {
        return Err(internal("pedido grande demais"));
    }
    let root = state.session(repo)?.path().to_owned();
    diff::commit_stats(&state.git()?, &root, &ids).await
}

#[tauri::command]
async fn commit_details(
    state: State<'_, AppState>,
    repo: u32,
    commit: String,
) -> Result<CommitDetails> {
    let root = state.session(repo)?.path().to_owned();
    refs::commit_details(&state.git()?, &root, &commit).await
}

#[tauri::command]
async fn file_history(
    state: State<'_, AppState>,
    repo: u32,
    path: String,
    limit: u32,
) -> Result<Vec<FileCommit>> {
    let root = state.session(repo)?.path().to_owned();
    history::file_history(&state.git()?, &root, &path, limit).await
}

/// Autoria linha a linha de `path` em `commit`, ou na árvore de trabalho.
#[tauri::command]
async fn file_blame(
    state: State<'_, AppState>,
    repo: u32,
    path: String,
    commit: Option<String>,
) -> Result<Blame> {
    let root = state.session(repo)?.path().to_owned();
    history::blame(&state.git()?, &root, &path, commit.as_deref()).await
}

/// Bytes de `path` em `rev` ("" = árvore de trabalho, ":0" = índice); 0 bytes se não existe.
#[tauri::command]
async fn file_blob(
    state: State<'_, AppState>,
    repo: u32,
    rev: String,
    path: String,
) -> Result<tauri::ipc::Response> {
    let root = state.session(repo)?.path().to_owned();
    let bytes = diff::file_blob(&state.git()?, &root, &rev, &path).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// O que `commit` mudou em `path` (renomeação incluída).
#[tauri::command]
async fn commit_file_diff(
    state: State<'_, AppState>,
    repo: u32,
    commit: String,
    path: String,
) -> Result<Option<FileDiff>> {
    let root = state.session(repo)?.path().to_owned();
    Ok(diff::commit_diff(&state.git()?, &root, &commit)
        .await?
        .into_iter()
        .find(|f| f.path == path || f.old_path.as_deref() == Some(path.as_str())))
}

#[tauri::command]
async fn last_commit_message(state: State<'_, AppState>, repo: u32) -> Result<String> {
    let root = state.session(repo)?.path().to_owned();
    ops::last_message(&state.git()?, &root).await
}

#[tauri::command]
async fn git_setup(state: State<'_, AppState>) -> Result<config::GitSetup> {
    Ok(config::setup(&state.git()?).await)
}

#[tauri::command]
async fn repo_config(state: State<'_, AppState>, repo: u32) -> Result<Vec<config::ConfigEntry>> {
    let root = state.session(repo)?.path().to_owned();
    Ok(config::repo_config(&state.git()?, &root).await)
}

#[tauri::command]
async fn repo_config_set(
    state: State<'_, AppState>,
    repo: u32,
    key: String,
    value: Option<String>,
) -> Result<()> {
    let root = state.session(repo)?.path().to_owned();
    config::set_repo_config(&state.git()?, &root, &key, value.as_deref()).await
}

#[tauri::command]
fn ssh_public_keys() -> Vec<String> {
    config::ssh_public_keys(&user_path("~"))
}

#[tauri::command]
async fn commit_settings(state: State<'_, AppState>, repo: u32) -> Result<ops::CommitSettings> {
    let root = state.session(repo)?.path().to_owned();
    ops::commit_settings(&state.git()?, &root).await
}

/// Arquivo em conflito como está na árvore, com os marcadores.
#[tauri::command]
async fn conflict_file(state: State<'_, AppState>, repo: u32, path: String) -> Result<String> {
    let root = state.session(repo)?.path().to_owned();
    ops::read_conflicted(&state.git()?, &root, &path).await
}

/// Prevê, sem mexer em nada, se o merge de `theirs` em `ours` dá conflito.
#[tauri::command]
async fn merge_preview(
    state: State<'_, AppState>,
    repo: u32,
    ours: String,
    theirs: String,
) -> Result<ops::MergePreview> {
    let root = state.session(repo)?.path().to_owned();
    ops::merge_preview(&state.git()?, &root, &ours, &theirs).await
}

/// Texto de um arquivo da árvore de trabalho, para o editor.
#[tauri::command]
async fn read_worktree_file(state: State<'_, AppState>, repo: u32, path: String) -> Result<String> {
    let root = state.session(repo)?.path().to_owned();
    tauri::async_runtime::spawn_blocking(move || worktree_file::read_worktree_file(&root, &path))
        .await
        .map_err(internal)?
}

/// Grava o texto de um arquivo da árvore de trabalho. Entra na fila de
/// escritas (não grava no meio de um checkout), mas não recalcula o grafo: o
/// observador de arquivos avisa a interface.
#[tauri::command]
async fn write_worktree_file(
    state: State<'_, AppState>,
    repo: u32,
    path: String,
    contents: String,
) -> Result<()> {
    let root = state.session(repo)?.path().to_owned();
    let key = root.display().to_string();
    let (_, handle) = state.jobs.submit(
        key,
        JobKind::Write,
        "Salvar arquivo",
        move |_ctx| async move {
            tauri::async_runtime::spawn_blocking(move || {
                worktree_file::write_worktree_file(&root, &path, &contents)
            })
            .await
            .map_err(internal)?
        },
    );
    handle.await.map_err(internal)?
}

/// Commits que entram num rebase sobre `onto`.
#[tauri::command]
async fn rebase_plan(
    state: State<'_, AppState>,
    repo: u32,
    onto: String,
) -> Result<Vec<ops::PlanCommit>> {
    let root = state.session(repo)?.path().to_owned();
    ops::rebase_plan(&state.git()?, &root, &onto).await
}

/// Submódulos do repositório, com estado e se estão sujos.
#[tauri::command]
async fn submodules(state: State<'_, AppState>, repo: u32) -> Result<Vec<Submodule>> {
    let root = state.session(repo)?.path().to_owned();
    submodule::list(&state.git()?, &root).await
}

/// `path` casa com `filter=lfs` nos `.gitattributes` da árvore de trabalho.
#[tauri::command]
async fn lfs_file(state: State<'_, AppState>, repo: u32, path: String) -> Result<bool> {
    let root = state.session(repo)?.path().to_owned();
    tokio::task::spawn_blocking(move || lfs::is_tracked(&root, &path))
        .await
        .map_err(internal)
}

// --- Escritas ---

/// Roda `f` pela fila (escrita, uma por vez no repositório). Ao terminar, com
/// sucesso ou não (um merge com conflito também muda o repositório), recalcula
/// o grafo e avisa a interface.
async fn write<F, Fut>(
    app: &AppHandle,
    state: &AppState,
    repo: u32,
    label: &str,
    f: F,
) -> Result<()>
where
    F: FnOnce(GitCli, PathBuf, JobContext) -> Fut + Send + 'static,
    Fut: Future<Output = Result<()>> + Send + 'static,
{
    let path = state.session(repo)?.path().to_owned();
    let git = state.git_for(&path)?;
    let key = path.display().to_string();
    let (_, handle) = state.jobs.submit(key, JobKind::Write, label, {
        let path = path.clone();
        move |ctx| async move {
            // Antes e depois dentro do job, na mesma fila das outras escritas.
            let before = undo::snapshot(&git, &path).await.ok();
            let pending = match refs::git_dir(&git, &path).await {
                Ok(dir) => refs::pending_op(&dir).is_some(),
                Err(_) => false,
            };
            let result = f(git.clone(), path.clone(), ctx).await;
            let after = undo::snapshot(&git, &path).await.ok();
            Ok::<_, AppError>((result, before, after, pending))
        }
    });
    let (result, before, after, pending) = handle.await.map_err(internal)??;
    if let (Some(before), Some(after)) = (before, after) {
        state.undo.lock().unwrap().entry(path).or_default().record(
            label,
            undo::mode_for(label),
            before,
            after,
            pending,
        );
    }
    refresh_and_notify(app, state, repo).await;
    result
}

/// Como `write`, mas sem entrar no histórico de desfazer, que é zerado no
/// fim: desfazer uma operação anterior poderia apagar uma branch que uma
/// worktree ainda usa.
async fn write_plain<F, Fut>(
    app: &AppHandle,
    state: &AppState,
    repo: u32,
    label: &str,
    f: F,
) -> Result<()>
where
    F: FnOnce(GitCli, PathBuf) -> Fut + Send + 'static,
    Fut: Future<Output = Result<()>> + Send + 'static,
{
    let path = state.session(repo)?.path().to_owned();
    let git = state.git_for(&path)?;
    let key = path.display().to_string();
    let (_, handle) = state.jobs.submit(key, JobKind::Write, label, {
        let path = path.clone();
        move |_ctx| f(git, path)
    });
    let result = handle.await.map_err(internal)?;
    state.undo.lock().unwrap().entry(path).or_default().clear();
    refresh_and_notify(app, state, repo).await;
    result
}

async fn refresh_and_notify(app: &AppHandle, state: &AppState, repo: u32) {
    match repo_refresh_inner(state, repo).await {
        Ok(()) => {
            let _ = app.emit(
                REPO_CHANGED,
                RepoChanged {
                    repo,
                    refs: true,
                    files: true,
                },
            );
        }
        Err(e) => tracing::warn!(error = %e, "falha ao atualizar o grafo"),
    }
}

/// O que dá para desfazer e refazer no repositório.
#[tauri::command]
fn undo_state(state: State<'_, AppState>, repo: u32) -> Result<UndoState> {
    undo_state_of(&state, repo)
}

fn undo_state_of(state: &AppState, repo: u32) -> Result<UndoState> {
    let path = state.session(repo)?.path().to_owned();
    Ok(state
        .undo
        .lock()
        .unwrap()
        .get(&path)
        .map(UndoHistory::state)
        .unwrap_or_default())
}

#[tauri::command]
async fn undo(app: AppHandle, state: State<'_, AppState>, repo: u32) -> Result<UndoState> {
    undo_step(&app, &state, repo, false).await
}

#[tauri::command]
async fn redo(app: AppHandle, state: State<'_, AppState>, repo: u32) -> Result<UndoState> {
    undo_step(&app, &state, repo, true).await
}

/// Aplica o topo da pilha (desfazer ou refazer) pela fila de jobs, sem gravar
/// a própria volta como operação nova.
async fn undo_step(app: &AppHandle, state: &AppState, repo: u32, redo: bool) -> Result<UndoState> {
    let path = state.session(repo)?.path().to_owned();
    let git = state.git_for(&path)?;
    let entry = state
        .undo
        .lock()
        .unwrap()
        .get(&path)
        .and_then(|h| h.peek(redo).cloned())
        .ok_or_else(|| {
            AppError::new(
                ErrorCode::Internal,
                if redo {
                    "Nada para refazer"
                } else {
                    "Nada para desfazer"
                },
            )
        })?;
    let (from, to) = if redo {
        (entry.before.clone(), entry.after.clone())
    } else {
        (entry.after.clone(), entry.before.clone())
    };
    let label = format!(
        "{} {}",
        if redo { "Refazer" } else { "Desfazer" },
        entry.label.to_lowercase()
    );
    let (_, handle) = state
        .jobs
        .submit(path.display().to_string(), JobKind::Write, label, {
            let path = path.clone();
            move |_ctx| async move {
                let result = undo::restore(&git, &path, &from, &to, entry.mode).await;
                // Falhou porque o repositório mudou por fora: o histórico não vale mais.
                let diverged = result.is_err()
                    && undo::snapshot(&git, &path).await.ok().as_ref() != Some(&from);
                Ok::<_, AppError>((result, diverged))
            }
        });
    let (result, diverged) = handle.await.map_err(internal)??;
    {
        let mut all = state.undo.lock().unwrap();
        let history = all.entry(path).or_default();
        if result.is_ok() {
            history.shift(redo);
        } else if diverged {
            history.clear();
        }
    }
    refresh_and_notify(app, state, repo).await;
    result?;
    undo_state_of(state, repo)
}

async fn repo_refresh_inner(state: &AppState, repo: u32) -> Result<()> {
    let current = state.session(repo)?;
    let session =
        load_session_filtered(current.path().to_owned(), current.filter().clone(), None).await?;
    if let Some(open) = state.repos.lock().unwrap().get_mut(&repo) {
        open.session = session;
    }
    Ok(())
}

/// Gera um comando de escrita simples: `nome(repo, args…) => ops::f(&git, &path, args…)`.
macro_rules! write_cmd {
    ($name:ident, $label:expr, ($($arg:ident: $ty:ty),*), |$git:ident, $path:ident| $body:expr) => {
        // Os argumentos vêm do IPC, um por campo do pedido.
        #[allow(clippy::too_many_arguments)]
        #[tauri::command]
        async fn $name(app: AppHandle, state: State<'_, AppState>, repo: u32, $($arg: $ty),*) -> Result<()> {
            write(&app, &state, repo, $label, move |$git, $path, _ctx| async move { $body.await }).await
        }
    };
}

/// Mesmo que `write_cmd`, para operações de rede (recebem o contexto do job).
macro_rules! net_cmd {
    ($name:ident, $label:expr, ($($arg:ident: $ty:ty),*), |$git:ident, $path:ident, $ctx:ident| $body:expr) => {
        #[tauri::command]
        async fn $name(app: AppHandle, state: State<'_, AppState>, repo: u32, $($arg: $ty),*) -> Result<()> {
            write(&app, &state, repo, $label, move |$git, $path, $ctx| async move { $body.await }).await
        }
    };
}

write_cmd!(apply_hunk, "Aplicar trecho", (path: String, index: u32, header: String, action: HunkAction),
    |git, root| diff::apply_hunk(&git, &root, &path, index as usize, &header, action));
write_cmd!(stage_paths, "Stage", (paths: Vec<String>), |git, root| ops::stage(&git, &root, &paths));
write_cmd!(unstage_paths, "Unstage", (paths: Vec<String>), |git, root| ops::unstage(&git, &root, &paths));
write_cmd!(discard_paths, "Descartar mudanças", (tracked: Vec<String>, untracked: Vec<String>),
    |git, root| ops::discard(&git, &root, &tracked, &untracked));
write_cmd!(ignore_pattern, "Ignorar", (pattern: String), |_git, root| ops::ignore(&root, &pattern));
write_cmd!(commit, "Commit",
    (message: String, amend: bool, sign: Option<bool>, verify: Option<bool>, identity: Option<ops::CommitIdentity>),
    |git, root| ops::commit(&git, &root, &message, amend, sign, verify.unwrap_or(true), identity.as_ref()));
write_cmd!(rebase_interactive, "Rebase interativo", (onto: String, steps: Vec<ops::RebaseStep>),
    |git, root| ops::rebase_interactive(&git, &root, &onto, &steps));
write_cmd!(resolve_conflict, "Resolver conflito", (path: String, content: String),
    |git, root| ops::write_resolution(&git, &root, &path, &content));
write_cmd!(apply_lines, "Aplicar linhas", (path: String, index: u32, header: String, lines: Vec<u32>, action: HunkAction),
|git, root| async move {
    let lines: Vec<usize> = lines.into_iter().map(|l| l as usize).collect();
    diff::apply_lines(&git, &root, &path, index as usize, &header, &lines, action).await
});
write_cmd!(checkout, "Trocar de branch", (branch: String), |git, root| ops::checkout(&git, &root, &branch));
write_cmd!(checkout_remote, "Trocar de branch", (branch: String), |git, root| ops::checkout_remote(&git, &root, &branch));
#[tauri::command]
async fn worktrees(state: State<'_, AppState>, repo: u32) -> Result<Vec<Worktree>> {
    let root = state.session(repo)?.path().to_owned();
    worktree::list_worktrees(&state.git()?, &root).await
}

#[tauri::command]
async fn worktree_add(
    app: AppHandle,
    state: State<'_, AppState>,
    repo: u32,
    path: String,
    branch: String,
    new_branch: bool,
) -> Result<()> {
    let target = user_path(&path);
    write_plain(&app, &state, repo, "Criar worktree", move |git, root| async move {
        worktree::add(&git, &root, &target, &branch, new_branch).await
    })
    .await
}

#[tauri::command]
async fn worktree_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    repo: u32,
    path: String,
    force: bool,
) -> Result<()> {
    let target = user_path(&path);
    write_plain(
        &app,
        &state,
        repo,
        "Remover worktree",
        move |git, root| async move { worktree::remove(&git, &root, &target, force).await },
    )
    .await
}

#[tauri::command]
async fn worktree_prune(app: AppHandle, state: State<'_, AppState>, repo: u32) -> Result<()> {
    write_plain(
        &app,
        &state,
        repo,
        "Limpar worktrees órfãs",
        |git, root| async move { worktree::prune(&git, &root).await },
    )
    .await
}

write_cmd!(checkout_detached, "Trocar de branch", (rev: String), |git, root| ops::checkout_detached(&git, &root, &rev));
write_cmd!(create_branch, "Criar branch", (name: String, start: String, switch: bool),
    |git, root| ops::create_branch(&git, &root, &name, &start, switch));
write_cmd!(rename_branch, "Renomear branch", (old: String, new: String),
    |git, root| ops::rename_branch(&git, &root, &old, &new));
write_cmd!(delete_branch, "Apagar branch", (name: String, force: bool),
    |git, root| ops::delete_branch(&git, &root, &name, force));
write_cmd!(merge, "Merge", (rev: String), |git, root| ops::merge(&git, &root, &rev));
write_cmd!(rebase, "Rebase", (onto: String), |git, root| ops::rebase(&git, &root, &onto));
write_cmd!(cherry_pick, "Cherry-pick", (rev: String), |git, root| ops::cherry_pick(&git, &root, &rev));
write_cmd!(revert, "Revert", (rev: String), |git, root| ops::revert(&git, &root, &rev));
write_cmd!(reset, "Reset", (rev: String, mode: ResetMode), |git, root| ops::reset(&git, &root, &rev, mode));
write_cmd!(resolve_pending, "Continuar ou abortar", (op: PendingOp, abort: bool),
    |git, root| ops::resolve_pending(&git, &root, op, abort));
write_cmd!(stash_push, "Stash", (message: String, include_untracked: bool),
    |git, root| ops::stash_push(&git, &root, &message, include_untracked));
write_cmd!(stash_action, "Stash", (index: u32, action: StashAction),
    |git, root| ops::stash_action(&git, &root, index, action));
write_cmd!(create_tag, "Criar tag", (name: String, rev: String, message: String),
    |git, root| ops::create_tag(&git, &root, &name, &rev, &message));
write_cmd!(delete_tag, "Apagar tag", (name: String), |git, root| ops::delete_tag(&git, &root, &name));

net_cmd!(fetch, "Fetch", (prune: Option<bool>), |git, root, ctx| ops::fetch(
    &git,
    &root,
    prune.unwrap_or(true),
    &ctx
));
net_cmd!(fetch_pull, "Baixar pull request", (remote: String, number: u32), |git, root, ctx| async move {
    ops::fetch_pull(&git, &root, &remote, number, &ctx).await.map(drop)
});
net_cmd!(submodule_update, "Atualizar submódulos", (paths: Vec<String>, init: bool),
    |git, root, ctx| submodule::update(&git, &root, &paths, init, &ctx));
net_cmd!(lfs_pull, "Baixar arquivos LFS", (), |git, root, ctx| {
    lfs::pull(&git, &root, &ctx)
});
write_cmd!(lfs_track, "Rastrear com LFS", (pattern: String), |git, root| lfs::track(&git, &root, &pattern));
net_cmd!(pull, "Pull", (), |git, root, ctx| ops::pull(
    &git, &root, &ctx
));
net_cmd!(push_tag, "Enviar tag", (remote: String, name: String),
    |git, root, ctx| ops::push_tag(&git, &root, &remote, &name, &ctx));
net_cmd!(delete_remote_branch, "Apagar branch remota", (name: String),
    |git, root, ctx| ops::delete_remote_branch(&git, &root, &name, &ctx));

/// Envia a branch atual; sem upstream, publica no primeiro remoto (`origin` se existir).
async fn push_current(
    git: &GitCli,
    root: &std::path::Path,
    force_with_lease: bool,
    ctx: &JobContext,
) -> Result<()> {
    let st = status::status(git, root).await?;
    let branch = st.branch.ok_or_else(|| {
        AppError::new(
            ErrorCode::GitFailed,
            "HEAD destacado: não há branch para enviar",
        )
        .with_action("Crie uma branch a partir deste commit")
    })?;
    let remote = if st.upstream.is_some() {
        None
    } else {
        let remotes = ops::remotes(git, root).await?;
        let chosen = remotes
            .iter()
            .find(|r| *r == "origin")
            .or(remotes.first())
            .cloned()
            .ok_or_else(|| {
                AppError::new(
                    ErrorCode::GitFailed,
                    "O repositório não tem remoto configurado",
                )
            })?;
        Some(chosen)
    };
    ops::push(git, root, &branch, remote.as_deref(), force_with_lease, ctx).await
}

#[tauri::command]
async fn push(
    app: AppHandle,
    state: State<'_, AppState>,
    repo: u32,
    force_with_lease: bool,
) -> Result<()> {
    write(&app, &state, repo, "Push", move |git, root, ctx| async move {
        push_current(&git, &root, force_with_lease, &ctx).await
    })
    .await
}

/// Arrastar uma branch sobre outra: merge de `source` em `target` e, se
/// pedido, envio de `target`. Com conflito, para no merge e não envia.
#[tauri::command]
async fn merge_into(
    app: AppHandle,
    state: State<'_, AppState>,
    repo: u32,
    target: String,
    source: String,
    no_ff: bool,
    push: bool,
) -> Result<()> {
    let label = format!("Merge de {source} em {target}");
    write(
        &app,
        &state,
        repo,
        &label,
        move |git, root, ctx| async move {
            ctx.progress(format!("Merge de {source} em {target}"), None);
            ops::merge_into(&git, &root, &target, &source, no_ff).await?;
            if push {
                ctx.progress(format!("Enviando {target}"), None);
                push_current(&git, &root, false, &ctx).await?;
            }
            Ok(())
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Provedor falso: prova que os comandos dependem só da trait `Forge`.
    struct FakeForge {
        people: std::result::Result<Vec<arauto_forge::Collaborator>, AppError>,
    }

    #[arauto_forge::async_trait]
    impl Forge for FakeForge {
        fn provider(&self) -> Provider {
            Provider::GitHub
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                draft: false,
                auto_merge: false,
                merge_after: true,
                reviewers_teams: false,
                device_flow: false,
            }
        }
        async fn user(&self) -> Result<ForgeAccount> {
            unimplemented!()
        }
        async fn repos(&self) -> Result<Vec<AccountRepo>> {
            unimplemented!()
        }
        async fn issues(
            &self,
            _: &str,
            _: &str,
            _: IssueState,
            _: Option<&str>,
        ) -> Result<Vec<Issue>> {
            unimplemented!()
        }
        async fn assign_issue(&self, _: &str, _: &str, _: u32, _: &str) -> Result<Issue> {
            unimplemented!()
        }
        async fn create_issue(&self, _: &str, _: &str, _: &NewIssue) -> Result<Issue> {
            unimplemented!()
        }
        async fn issue_options(&self, owner: &str, repo: &str) -> Result<IssueOptions> {
            assert_eq!((owner, repo), ("octo", "app"));
            Ok(IssueOptions {
                labels: vec![Label {
                    name: "bug".into(),
                    color: "d73a4a".into(),
                }],
                milestones: vec![Milestone {
                    number: 1,
                    title: "v1".into(),
                }],
            })
        }
        async fn my_work(&self) -> Result<MyWork> {
            unimplemented!()
        }
        async fn pulls(&self, _: &str, _: &str, _: IssueState) -> Result<Vec<PullRequest>> {
            unimplemented!()
        }
        async fn pull(&self, _: &str, _: &str, _: u32) -> Result<arauto_forge::PrDetails> {
            unimplemented!()
        }
        async fn create_pull(&self, _: &str, _: &str, _: &NewPull) -> Result<CreatedPull> {
            unimplemented!()
        }
        async fn compare(&self, _: &str, _: &str, _: &str, _: &str) -> Result<Comparison> {
            unimplemented!()
        }
        async fn collaborators(&self, _: &str, _: &str) -> Result<Vec<arauto_forge::Collaborator>> {
            self.people.clone()
        }
        async fn comment(&self, _: &str, _: &str, _: u32, _: &str) -> Result<()> {
            unimplemented!()
        }
        async fn review(&self, _: &str, _: &str, _: u32, _: ReviewEvent, _: &str) -> Result<()> {
            unimplemented!()
        }
        async fn merge(
            &self,
            _: &str,
            _: &str,
            _: u32,
            _: MergeMethod,
            _: Option<&str>,
        ) -> Result<()> {
            unimplemented!()
        }
        async fn runs(&self, _: &str, _: &str) -> Result<Vec<PipelineRun>> {
            unimplemented!()
        }
        async fn run_jobs(&self, _: &str, _: &str, _: u64) -> Result<Vec<PipelineJob>> {
            unimplemented!()
        }
        async fn job_log(&self, _: &str, _: &str, _: u64) -> Result<JobLog> {
            unimplemented!()
        }
        async fn cancel_run(&self, _: &str, _: &str, _: u64) -> Result<()> {
            unimplemented!()
        }
        async fn rerun_failed(&self, _: &str, _: &str, _: u64) -> Result<()> {
            unimplemented!()
        }
        async fn rerun_job(&self, _: &str, _: &str, _: u64) -> Result<()> {
            unimplemented!()
        }
    }

    fn fake_repo() -> ForgeRepo {
        ForgeRepo {
            host: "github.com".into(),
            owner: "octo".into(),
            name: "app".into(),
            remote: "origin".into(),
            web_url: "https://github.com/octo/app".into(),
        }
    }

    #[tokio::test]
    async fn pull_options_use_only_the_forge_trait() {
        let forge: Box<dyn Forge> = Box::new(FakeForge {
            people: Ok(vec![arauto_forge::Collaborator {
                login: "ana".into(),
            }]),
        });
        let o = pull_options_from(forge.as_ref(), &fake_repo(), Some("modelo".into()))
            .await
            .unwrap();
        assert_eq!(o.labels[0].name, "bug");
        assert_eq!(o.milestones[0].title, "v1");
        assert_eq!(o.people, ["ana"]);
        assert_eq!(o.template.as_deref(), Some("modelo"));
        assert_eq!(o.remote, "origin");
    }

    #[tokio::test]
    async fn pr_heads_default_is_empty_for_providers_without_it() {
        let forge = FakeForge { people: Ok(vec![]) };
        assert!(forge.pr_heads("octo", "app").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn pull_options_go_on_without_collaborators() {
        let forge = FakeForge {
            people: Err(AppError::new(ErrorCode::Forge, "sem permissão")),
        };
        let o = pull_options_from(&forge, &fake_repo(), None).await.unwrap();
        assert!(o.people.is_empty());
        assert_eq!(o.labels.len(), 1);
    }

    #[tokio::test]
    async fn auto_merge_default_is_an_error_for_providers_without_it() {
        let forge: Box<dyn Forge> = Box::new(FakeForge { people: Ok(vec![]) });
        let err = forge
            .set_auto_merge("octo", "app", 1, Some(MergeMethod::Squash))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Forge);
        assert!(err.message.contains("merge automático"));
    }

    #[test]
    fn forge_capabilities_follow_the_provider() {
        let caps = provider_capabilities("github.com", None).unwrap();
        assert!(caps.draft && !caps.merge_after && caps.device_flow);
        assert_eq!(
            provider_capabilities("gitlab.com", None).unwrap_err().code,
            ErrorCode::UnsupportedProvider
        );
        // GHE.com e GHES: o login pelo navegador não vale.
        assert!(
            !provider_capabilities("acme.ghe.com", None)
                .unwrap()
                .device_flow
        );
        let ghes = Instance {
            kind: InstanceKind::Ghes,
            provider: Some(Provider::GitHub),
            host: "ghes.empresa.com".into(),
            api_base: None,
            version: Some("3.19".into()),
            capabilities: capabilities_for(InstanceKind::Ghes, None),
            message: None,
        };
        let caps = provider_capabilities("ghes.empresa.com", Some(ghes)).unwrap();
        assert!(caps.draft && !caps.device_flow);
        // Host que ninguém reconheceu: nada é prometido.
        assert_eq!(
            provider_capabilities("intranet.empresa.com", None)
                .unwrap_err()
                .code,
            ErrorCode::UnsupportedProvider
        );
    }

    #[test]
    fn pick_forge_chooses_the_github_remote() {
        let remotes = |v: &[(&str, &str)]| {
            v.iter()
                .map(|(n, u)| (n.to_string(), u.to_string()))
                .collect::<Vec<_>>()
        };
        let none = |_: &str| None;
        // `origin` primeiro, mesmo vindo depois na lista.
        let f = pick_forge(
            remotes(&[
                ("upstream", "git@github.com:outro/app.git"),
                ("origin", "https://github.com/eu/app.git"),
            ]),
            none,
        )
        .unwrap();
        assert_eq!(
            (f.remote.as_str(), f.owner.as_str(), f.name.as_str()),
            ("origin", "eu", "app")
        );
        assert_eq!(f.web_url, "https://github.com/eu/app");
        // GHE.com sem cache.
        let f = pick_forge(
            remotes(&[("origin", "acme@acme.ghe.com:org/repo.git")]),
            none,
        )
        .unwrap();
        assert_eq!(
            (f.host.as_str(), f.web_url.as_str()),
            ("acme.ghe.com", "https://acme.ghe.com/org/repo")
        );
        // GHES: só com o cache.
        let ghes = remotes(&[("origin", "git@ghes.empresa.com:time/app.git")]);
        assert!(pick_forge(ghes.clone(), none).is_none());
        let f = pick_forge(ghes, |h| {
            (h == "ghes.empresa.com").then_some(Provider::GitHub)
        })
        .unwrap();
        assert_eq!(f.host, "ghes.empresa.com");
        // GitLab ainda não tem adaptador.
        assert!(pick_forge(remotes(&[("origin", "git@gitlab.com:g/s/p.git")]), none).is_none());
        let gitlab_cached = |_: &str| Some(Provider::GitLab);
        assert!(
            pick_forge(
                remotes(&[("origin", "https://git.x.dev/a/b")]),
                gitlab_cached
            )
            .is_none()
        );
    }

    #[test]
    fn expands_home() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(user_path("  ~/projetos/app "), home.join("projetos/app"));
        assert_eq!(user_path("~"), home);
        assert_eq!(user_path("/tmp/~x"), PathBuf::from("/tmp/~x"));
        assert_eq!(user_path("~outro/x"), PathBuf::from("~outro/x"));
    }

    #[test]
    fn paths_missing_lists_only_what_is_not_a_folder() {
        let base = std::env::temp_dir().join(format!("arauto-favs-{}", std::process::id()));
        let existe = base.join("existe");
        std::fs::create_dir_all(&existe).unwrap();
        let sumiu = base.join("sumiu");
        let paths = vec![
            existe.to_string_lossy().into_owned(),
            sumiu.to_string_lossy().into_owned(),
        ];
        let missing = tauri::async_runtime::block_on(paths_missing(paths)).unwrap();
        assert_eq!(missing, vec![sumiu.to_string_lossy().into_owned()]);
        assert!(
            tauri::async_runtime::block_on(paths_missing(vec![]))
                .unwrap()
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn pr_template_ignores_links_out_of_the_repo() {
        let base = std::env::temp_dir().join(format!("arauto-tpl-{}", std::process::id()));
        let repo = base.join("repo");
        let fora = base.join("fora");
        std::fs::create_dir_all(repo.join(".github")).unwrap();
        std::fs::create_dir_all(&fora).unwrap();
        std::fs::write(fora.join("segredo"), "chave privada").unwrap();

        // Arquivo apontando para fora: ignorado.
        std::os::unix::fs::symlink(
            fora.join("segredo"),
            repo.join(".github/pull_request_template.md"),
        )
        .unwrap();
        assert_eq!(pr_template(&repo), None);

        // Pasta `docs` apontando para fora: ignorada.
        std::fs::write(fora.join("pull_request_template.md"), "de fora").unwrap();
        std::os::unix::fs::symlink(&fora, repo.join("docs")).unwrap();
        assert_eq!(pr_template(&repo), None);

        // Arquivo comum dentro do repo: lido.
        std::fs::write(repo.join("PULL_REQUEST_TEMPLATE.md"), "## O que muda\n").unwrap();
        assert_eq!(pr_template(&repo).as_deref(), Some("## O que muda\n"));

        std::fs::remove_dir_all(&base).unwrap();
    }
}

// --- Conta no GitHub ---

/// Repositório no GitHub ligado a um remoto (`origin` primeiro), se houver.
#[tauri::command]
async fn repo_forge(state: State<'_, AppState>, repo: u32) -> Result<Option<ForgeRepo>> {
    detect_forge(&state, repo).await
}

async fn detect_forge(state: &AppState, repo: u32) -> Result<Option<ForgeRepo>> {
    let root = state.session(repo)?.path().to_owned();
    let remotes = ops::remote_urls(&state.git()?, &root).await?;
    // Hosts que o palpite offline não resolve: só o cache de hosts pode dizer (sem rede).
    let unresolved: Vec<String> = remotes
        .iter()
        .filter_map(|(_, url)| parse_remote(url))
        .filter(|r| r.provider().is_none())
        .map(|r| r.host)
        .collect();
    let cached = if unresolved.is_empty() {
        Default::default()
    } else {
        cached_providers(unresolved).await
    };
    Ok(pick_forge(remotes, |host| cached.get(host).copied()))
}

/// O primeiro remoto (`origin` antes) que é do GitHub: github.com, GHE.com ou
/// um host que o cache de hosts reconheceu como GHES.
fn pick_forge(
    mut remotes: Vec<(String, String)>,
    cached: impl Fn(&str) -> Option<Provider>,
) -> Option<ForgeRepo> {
    remotes.sort_by_key(|(name, _)| name != "origin");
    remotes.into_iter().find_map(|(name, url)| {
        let r = parse_remote(&url)?;
        let provider = r.provider().or_else(|| cached(&r.host));
        // GitLab entra com os adaptadores dele (S19 a S21).
        (provider == Some(Provider::GitHub)).then(|| ForgeRepo {
            web_url: format!("https://{}/{}", r.host, r.full_path()),
            host: r.host,
            owner: r.owner,
            name: r.name,
            remote: name,
        })
    })
}

// --- Detecção de instância (GHES, GHE.com, GitLab) ---

/// Quanto tempo vale o que a sondagem descobriu sobre um host.
const HOST_CACHE_TTL_SECS: i64 = 24 * 60 * 60;

/// Arquivo do cache de hosts; definido na abertura do app.
static HOST_CACHE_FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn set_host_cache_file(path: PathBuf) {
    let _ = HOST_CACHE_FILE.set(path);
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Abre o cache de hosts e roda `f` fora da thread do IPC. Cache que não abre
/// vira "sem cache": nunca atrapalha o que o usuário pediu.
async fn with_host_cache<T: Send + 'static>(
    f: impl FnOnce(&arauto_store::HostCache) -> T + Send + 'static,
) -> Option<T> {
    let path = HOST_CACHE_FILE.get()?.clone();
    tauri::async_runtime::spawn_blocking(move || {
        arauto_store::HostCache::open(&path).ok().map(|c| f(&c))
    })
    .await
    .ok()
    .flatten()
}

fn cached_instance_of(cache: &arauto_store::HostCache, host: &str) -> Option<Instance> {
    let payload = cache
        .get(host, now_secs(), HOST_CACHE_TTL_SECS)
        .ok()
        .flatten()?;
    serde_json::from_str(&payload).ok()
}

async fn cached_instance(host: &str) -> Option<Instance> {
    let host = host.to_owned();
    with_host_cache(move |c| cached_instance_of(c, &host))
        .await
        .flatten()
}

async fn cached_providers(hosts: Vec<String>) -> std::collections::HashMap<String, Provider> {
    with_host_cache(move |c| {
        hosts
            .into_iter()
            .filter_map(|h| {
                let provider = cached_instance_of(c, &h)?.provider?;
                Some((h, provider))
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// Reconhece o provedor e a versão de uma instância a partir de um endereço:
/// host, URL ou remoto git. Sempre responde; o que não se reconhece volta
/// como `unknown`, com a razão.
#[tauri::command]
async fn detect_instance(url: String) -> Result<Instance> {
    let host = parse_instance_input(&url).map(|h| h.host);
    if let Some(host) = &host
        && let Some(hit) = cached_instance(host).await
    {
        return Ok(hit);
    }
    let found = Detector::new()?.detect(&url).await;
    if found.kind != InstanceKind::Unknown
        && let Ok(payload) = serde_json::to_string(&found)
    {
        let host = found.host.clone();
        with_host_cache(move |c| c.put(&host, &payload, now_secs())).await;
    }
    Ok(found)
}

/// O cofre do sistema pode bloquear (pedir para desbloquear): fora da thread do IPC.
async fn vault<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(internal)?
}

/// Conta conectada ao host, sem consultar a rede.
#[tauri::command]
async fn forge_account(host: String) -> Result<Option<ForgeAccount>> {
    let stored = vault(move || crate::secrets::load(&host).map(|a| a.map(|a| (host, a)))).await?;
    Ok(stored.map(|(host, a)| ForgeAccount {
        host,
        login: a.login,
        name: None,
    }))
}

/// Valida o token no GitHub e, se ele vale, guarda no cofre do sistema.
#[tauri::command]
async fn forge_login(host: String, token: String) -> Result<ForgeAccount> {
    let account = forge_for_host(&host, &token)?.user().await?;
    let stored = crate::secrets::StoredAccount {
        login: account.login.clone(),
        token: token.trim().to_owned(),
    };
    vault(move || crate::secrets::save(&host, &stored)).await?;
    Ok(account)
}

/// Login pelo navegador em andamento (um por vez). O número da geração
/// cancela a espera antiga quando outro login começa ou é cancelado.
static DEVICE_LOGIN: std::sync::Mutex<Option<(u64, DeviceFlow)>> = std::sync::Mutex::new(None);
static DEVICE_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Começa o login pelo navegador no GitHub.com: devolve o código a mostrar.
#[tauri::command]
async fn forge_device_start() -> Result<DeviceCode> {
    let http = login_http_client()?;
    let flow =
        DeviceFlow::start(&http, "https://github.com", GITHUB_CLIENT_ID, GITHUB_SCOPES).await?;
    let code = flow.code.clone();
    let generation = DEVICE_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    *DEVICE_LOGIN.lock().map_err(internal)? = Some((generation, flow));
    Ok(code)
}

/// Espera a confirmação no navegador; com o token, guarda a conta no cofre.
#[tauri::command]
async fn forge_device_wait() -> Result<ForgeAccount> {
    let (generation, mut flow) = DEVICE_LOGIN
        .lock()
        .map_err(internal)?
        .clone()
        .ok_or_else(|| AppError::new(ErrorCode::Auth, "Nenhum login em andamento"))?;
    let http = login_http_client()?;
    let deadline =
        std::time::Instant::now() + std::time::Duration::from_secs(flow.code.expires_in.into());
    let cancelled = || DEVICE_GENERATION.load(std::sync::atomic::Ordering::SeqCst) != generation;
    loop {
        tokio::time::sleep(flow.interval()).await;
        if cancelled() {
            return Err(AppError::new(ErrorCode::Cancelled, "Login cancelado"));
        }
        if std::time::Instant::now() > deadline {
            return Err(AppError::new(ErrorCode::Auth, "O código expirou")
                .with_action("Comece o login de novo"));
        }
        if let Poll::Token(token) = flow.poll(&http).await? {
            *DEVICE_LOGIN.lock().map_err(internal)? = None;
            let account = forge_for_host("github.com", &token)?.user().await?;
            let stored = crate::secrets::StoredAccount {
                login: account.login.clone(),
                token,
            };
            vault(move || crate::secrets::save("github.com", &stored)).await?;
            return Ok(account);
        }
    }
}

#[tauri::command]
fn forge_device_cancel() {
    DEVICE_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Ok(mut login) = DEVICE_LOGIN.lock() {
        *login = None;
    }
}

/// "Meu trabalho" da conta conectada ao host, em todos os repositórios.
#[tauri::command]
async fn forge_my_work(host: String) -> Result<MyWork> {
    let h = host.clone();
    let stored = vault(move || crate::secrets::load(&h))
        .await?
        .ok_or_else(|| {
            AppError::new(ErrorCode::Auth, "Nenhuma conta conectada a este host")
                .with_action("Conecte a conta do GitHub")
        })?;
    forge_for_host_account(&host, &stored.token, &stored.login)?
        .my_work()
        .await
}

/// Repositórios da conta conectada ao host, para clonar.
#[tauri::command]
async fn forge_repos(host: String) -> Result<Vec<AccountRepo>> {
    let h = host.clone();
    let stored = vault(move || crate::secrets::load(&h))
        .await?
        .ok_or_else(|| {
            AppError::new(ErrorCode::Auth, "Nenhuma conta conectada a este host")
                .with_action("Conecte a conta do GitHub")
        })?;
    forge_for_host_account(&host, &stored.token, &stored.login)?
        .repos()
        .await
}

/// Cliente do provedor do repositório aberto, com a conta do host dele.
async fn repo_client(state: &AppState, repo: u32) -> Result<(Box<dyn Forge>, ForgeRepo, String)> {
    let forge = detect_forge(state, repo).await?.ok_or_else(|| {
        AppError::new(
            ErrorCode::Forge,
            "Este repositório não tem remoto no GitHub",
        )
    })?;
    let host = forge.host.clone();
    let stored = vault(move || crate::secrets::load(&host))
        .await?
        .ok_or_else(|| {
            AppError::new(ErrorCode::Auth, "Nenhuma conta conectada a este host")
                .with_action("Conecte a conta do GitHub")
        })?;
    // `detect_forge` só devolve repositórios de GitHub (github.com, GHE.com ou GHES do cache).
    let remote =
        RemoteRef::new(&forge.host, forge_path(&forge)).with_provider(Some(Provider::GitHub));
    Ok((
        forge_for_account(&remote, &stored.token, &stored.login)?,
        forge,
        stored.login,
    ))
}

fn forge_path(f: &ForgeRepo) -> Vec<String> {
    f.owner
        .split('/')
        .chain([f.name.as_str()])
        .map(str::to_owned)
        .collect()
}

/// Capacidades do provedor de um host, sem consultar a rede: o que a sondagem
/// guardou (versão incluída) ou, sem ela, o que o nome do host já diz.
fn provider_capabilities(host: &str, cached: Option<Instance>) -> Result<Capabilities> {
    let (kind, version) = match cached {
        Some(i) => (
            i.kind,
            i.version.as_deref().and_then(arauto_forge::Version::parse),
        ),
        None => (guess_kind(host).unwrap_or(InstanceKind::Unknown), None),
    };
    match kind {
        // GitLab entra com os adaptadores dele (S19 a S21).
        InstanceKind::GitlabCom | InstanceKind::GitlabSelfManaged | InstanceKind::Unknown => {
            Err(unsupported_provider(host))
        }
        _ => Ok(capabilities_for(kind, version)),
    }
}

/// O que o provedor do repositório aberto sabe fazer, para a interface
/// esconder o que não existe. Não precisa de conta conectada.
#[tauri::command]
async fn forge_capabilities(state: State<'_, AppState>, repo: u32) -> Result<Capabilities> {
    let forge = detect_forge(&state, repo).await?.ok_or_else(|| {
        AppError::new(
            ErrorCode::Forge,
            "Este repositório não tem remoto no GitHub",
        )
    })?;
    let cached = cached_instance(&forge.host).await;
    provider_capabilities(&forge.host, cached)
}

/// Issues do repositório aberto; `mine` filtra as atribuídas à conta.
#[tauri::command]
async fn forge_issues(
    state: State<'_, AppState>,
    repo: u32,
    issue_state: IssueState,
    mine: bool,
) -> Result<Vec<Issue>> {
    let (gh, f, login) = repo_client(&state, repo).await?;
    gh.issues(
        &f.owner,
        &f.name,
        issue_state,
        mine.then_some(login.as_str()),
    )
    .await
}

#[tauri::command]
async fn forge_issue_options(state: State<'_, AppState>, repo: u32) -> Result<IssueOptions> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.issue_options(&f.owner, &f.name).await
}

/// Atribui a issue à conta conectada.
#[tauri::command]
async fn forge_issue_assign(state: State<'_, AppState>, repo: u32, number: u32) -> Result<Issue> {
    let (gh, f, login) = repo_client(&state, repo).await?;
    gh.assign_issue(&f.owner, &f.name, number, &login).await
}

#[tauri::command]
async fn forge_issue_create(
    state: State<'_, AppState>,
    repo: u32,
    issue: NewIssue,
) -> Result<Issue> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.create_issue(&f.owner, &f.name, &issue).await
}

#[tauri::command]
async fn forge_pulls(
    state: State<'_, AppState>,
    repo: u32,
    pr_state: IssueState,
) -> Result<Vec<PullRequest>> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.pulls(&f.owner, &f.name, pr_state).await
}

/// PRs abertos com o CI do commit de topo, para o selo no grafo.
#[tauri::command]
async fn forge_pr_heads(state: State<'_, AppState>, repo: u32) -> Result<Vec<PrHead>> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.pr_heads(&f.owner, &f.name).await
}

/// Detalhe do pull request, com os arquivos no formato de diff do app.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PullView {
    pub pr: PullRequest,
    pub body: String,
    pub head_sha: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mergeable: Option<bool>,
    pub mergeable_state: String,
    pub additions: u32,
    pub deletions: u32,
    pub labels: Vec<Label>,
    pub assignees: Vec<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milestone: Option<Milestone>,
    pub requested_reviewers: Vec<String>,
    pub reviews: Vec<PrReview>,
    pub comments: Vec<PrComment>,
    pub commits: Vec<PrCommit>,
    pub checks: Vec<Check>,
    pub files: Vec<FileDiff>,
}

/// O patch de um arquivo do GitHub (só os hunks) vira um `FileDiff`.
fn pr_file_diff(f: arauto_forge::PrFile) -> Option<FileDiff> {
    let old = f.previous_filename.as_deref().unwrap_or(&f.filename);
    let text = format!(
        "diff --git a/{old} b/{new}\n--- a/{old}\n+++ b/{new}\n{patch}\n",
        new = f.filename,
        patch = f.patch.as_deref().unwrap_or_default()
    );
    let mut diff = diff::parse(&text).pop()?;
    diff.path = f.filename.clone();
    diff.old_path = f.previous_filename.filter(|p| *p != f.filename);
    // Sem patch: binário ou grande demais para a API mandar.
    if f.patch.is_none() {
        diff.binary = f.status != "removed";
    }
    Some(diff)
}

#[tauri::command]
async fn forge_pull(state: State<'_, AppState>, repo: u32, number: u32) -> Result<PullView> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    let d = gh.pull(&f.owner, &f.name, number).await?;
    Ok(PullView {
        pr: d.pr,
        body: d.body,
        head_sha: d.head_sha,
        mergeable: d.mergeable,
        mergeable_state: d.mergeable_state,
        additions: d.additions,
        deletions: d.deletions,
        labels: d.labels,
        assignees: d.assignees,
        milestone: d.milestone,
        requested_reviewers: d.requested_reviewers,
        reviews: d.reviews,
        comments: d.comments,
        commits: d.commits,
        checks: d.checks,
        files: d.files.into_iter().filter_map(pr_file_diff).collect(),
    })
}

/// O que o formulário de PR oferece: labels, milestones, pessoas e o modelo
/// de descrição do repositório, se houver.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PullOptions {
    pub labels: Vec<Label>,
    pub milestones: Vec<Milestone>,
    pub people: Vec<String>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// Remoto e branch padrão do repositório no provedor.
    pub remote: String,
}

const PR_TEMPLATES: &[&str] = &[
    ".github/pull_request_template.md",
    ".github/PULL_REQUEST_TEMPLATE.md",
    "pull_request_template.md",
    "PULL_REQUEST_TEMPLATE.md",
    "docs/pull_request_template.md",
];

/// Modelo de descrição de PR do repositório. Só aceita arquivo comum, não
/// link simbólico, que fique de fato dentro do repositório: o texto vai para
/// o GitHub, e um repo clonado não pode apontar para `~/.ssh/id_rsa`.
fn pr_template(root: &Path) -> Option<String> {
    const LIMIT: u64 = 64 * 1024;
    let root = root.canonicalize().ok()?;
    PR_TEMPLATES.iter().find_map(|p| {
        let full = root.join(p);
        let meta = std::fs::symlink_metadata(&full).ok()?;
        if !meta.is_file() || meta.len() > LIMIT {
            return None;
        }
        let real = full.canonicalize().ok()?;
        if !real.starts_with(&root) || real.starts_with(root.join(".git")) {
            return None;
        }
        let text = std::fs::read_to_string(&real).ok()?;
        (!text.trim().is_empty()).then_some(text)
    })
}

#[tauri::command]
async fn forge_pull_options(state: State<'_, AppState>, repo: u32) -> Result<PullOptions> {
    let root = state.session(repo)?.path().to_owned();
    let (forge, f, _) = repo_client(&state, repo).await?;
    pull_options_from(forge.as_ref(), &f, pr_template(&root)).await
}

/// Monta o formulário de PR só com o que a trait `Forge` oferece.
async fn pull_options_from(
    forge: &dyn Forge,
    f: &ForgeRepo,
    template: Option<String>,
) -> Result<PullOptions> {
    let (options, people) = tokio::join!(
        forge.issue_options(&f.owner, &f.name),
        forge.collaborators(&f.owner, &f.name)
    );
    let options = options?;
    Ok(PullOptions {
        labels: options.labels,
        milestones: options.milestones,
        // Sem permissão para listar colaboradores (repo de terceiros), segue sem.
        people: people
            .map(|p| p.into_iter().map(|c| c.login).collect())
            .unwrap_or_default(),
        template,
        remote: f.remote.clone(),
    })
}

#[tauri::command]
async fn forge_pull_compare(
    state: State<'_, AppState>,
    repo: u32,
    base: String,
    head: String,
) -> Result<Comparison> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.compare(&f.owner, &f.name, &base, &head).await
}

#[tauri::command]
async fn forge_pull_create(
    state: State<'_, AppState>,
    repo: u32,
    pull: NewPull,
) -> Result<CreatedPull> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.create_pull(&f.owner, &f.name, &pull).await
}

#[tauri::command]
async fn forge_pull_comment(
    state: State<'_, AppState>,
    repo: u32,
    number: u32,
    body: String,
) -> Result<()> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.comment(&f.owner, &f.name, number, &body).await
}

#[tauri::command]
async fn forge_pull_review(
    state: State<'_, AppState>,
    repo: u32,
    number: u32,
    event: ReviewEvent,
    body: String,
) -> Result<()> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.review(&f.owner, &f.name, number, event, &body).await
}

/// Conversas de revisão do PR, ancoradas nas linhas do diff.
#[tauri::command]
async fn forge_pull_threads(
    state: State<'_, AppState>,
    repo: u32,
    number: u32,
) -> Result<Vec<ReviewThread>> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.review_threads(&f.owner, &f.name, number).await
}

/// Envia a revisão com os comentários na linha num pedido só.
#[tauri::command]
async fn forge_pull_review_submit(
    state: State<'_, AppState>,
    repo: u32,
    number: u32,
    review: NewReview,
) -> Result<()> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.review_submit(&f.owner, &f.name, number, &review).await
}

/// Responde a uma conversa de revisão (`comment_id` é o comentário raiz).
#[tauri::command]
async fn forge_pull_reply(
    state: State<'_, AppState>,
    repo: u32,
    number: u32,
    comment_id: u64,
    body: String,
) -> Result<()> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.review_reply(&f.owner, &f.name, number, comment_id, &body)
        .await
}

/// Resolve (`resolved = true`) ou reabre uma conversa de revisão.
#[tauri::command]
async fn forge_pull_resolve(
    state: State<'_, AppState>,
    repo: u32,
    thread_id: String,
    resolved: bool,
) -> Result<()> {
    let (gh, _, _) = repo_client(&state, repo).await?;
    gh.review_resolve(&thread_id, resolved).await
}

#[tauri::command]
async fn forge_pull_merge(
    state: State<'_, AppState>,
    repo: u32,
    number: u32,
    method: MergeMethod,
    delete_branch: Option<String>,
) -> Result<()> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.merge(&f.owner, &f.name, number, method, delete_branch.as_deref())
        .await
}

/// Liga (`method`) ou desliga (`null`) o merge automático do pull request.
#[tauri::command]
async fn forge_pull_auto_merge(
    state: State<'_, AppState>,
    repo: u32,
    number: u32,
    method: Option<MergeMethod>,
) -> Result<()> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.set_auto_merge(&f.owner, &f.name, number, method).await
}

/// Execuções do GitHub Actions do repositório aberto.
#[tauri::command]
async fn forge_runs(state: State<'_, AppState>, repo: u32) -> Result<Vec<PipelineRun>> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.runs(&f.owner, &f.name).await
}

#[tauri::command]
async fn forge_run_jobs(
    state: State<'_, AppState>,
    repo: u32,
    run: u64,
) -> Result<Vec<PipelineJob>> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.run_jobs(&f.owner, &f.name, run).await
}

#[tauri::command]
async fn forge_job_log(state: State<'_, AppState>, repo: u32, job: u64) -> Result<JobLog> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.job_log(&f.owner, &f.name, job).await
}

#[tauri::command]
async fn forge_run_cancel(state: State<'_, AppState>, repo: u32, run: u64) -> Result<()> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.cancel_run(&f.owner, &f.name, run).await
}

#[tauri::command]
async fn forge_run_rerun_failed(state: State<'_, AppState>, repo: u32, run: u64) -> Result<()> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.rerun_failed(&f.owner, &f.name, run).await
}

#[tauri::command]
async fn forge_job_rerun(state: State<'_, AppState>, repo: u32, job: u64) -> Result<()> {
    let (gh, f, _) = repo_client(&state, repo).await?;
    gh.rerun_job(&f.owner, &f.name, job).await
}

#[tauri::command]
async fn forge_logout(host: String) -> Result<()> {
    let forget = host.clone();
    // O login vem do cofre antes de apagar: o cache HTTP é por conta.
    let h = host.clone();
    let login = vault(move || crate::secrets::load(&h))
        .await
        .ok()
        .flatten()
        .map(|a| a.login);
    vault(move || crate::secrets::delete(&host)).await?;
    if let Some(login) = login {
        arauto_forge::clear_account(&arauto_forge::account_id(&forget, &login)).await;
    }
    // O que a sondagem descobriu sobre o host não precisa sobreviver à conta.
    with_host_cache(move |c| c.forget(&forget)).await;
    Ok(())
}

// --- Favoritos ---

/// Dos caminhos dados, os que não são mais pasta (favorito apagado ou movido).
/// Roda fora da thread principal: `is_dir` numa montagem de rede fora do ar
/// pode demorar.
#[tauri::command]
async fn paths_missing(paths: Vec<String>) -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .into_iter()
            .filter(|p| !user_path(p).is_dir())
            .collect()
    })
    .await
    .map_err(internal)
}

// --- Remover arquivo do histórico ---

/// Prévia da reescrita: só leitura, não muda nada.
#[tauri::command]
async fn history_purge_preview(
    state: State<'_, AppState>,
    repo: u32,
    path: String,
) -> Result<PurgePreview> {
    let root = state.session(repo)?.path().to_owned();
    purge::preview(&state.git()?, &root, &path).await
}

#[tauri::command]
async fn history_purge_backups(state: State<'_, AppState>, repo: u32) -> Result<Vec<PurgeBackup>> {
    let root = state.session(repo)?.path().to_owned();
    purge::backups(&state.git()?, &root).await
}

/// Roda `f` como escrita da fila (as pré-condições são conferidas dentro do
/// job, depois de qualquer push que estivesse na frente). As refs mudam por
/// fora do `snapshot` do desfazer, então o histórico de desfazer do
/// repositório é descartado, com sucesso ou não.
async fn rewrite_job<T, F, Fut>(
    app: &AppHandle,
    state: &AppState,
    repo: u32,
    label: &str,
    f: F,
) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(GitCli, PathBuf, JobContext) -> Fut + Send + 'static,
    Fut: Future<Output = Result<T>> + Send + 'static,
{
    let path = state.session(repo)?.path().to_owned();
    let git = state.git()?;
    let (_, handle) = state
        .jobs
        .submit(path.display().to_string(), JobKind::Write, label, {
            let path = path.clone();
            move |ctx| async move { Ok::<_, AppError>(f(git, path, ctx).await) }
        });
    let result = handle.await.map_err(internal)?;
    state.undo.lock().unwrap().remove(&path);
    refresh_and_notify(app, state, repo).await;
    result?
}

/// Reescreve o histórico sem o arquivo. Não envia nada ao servidor.
#[tauri::command]
async fn history_purge(
    app: AppHandle,
    state: State<'_, AppState>,
    repo: u32,
    path: String,
    confirm: String,
) -> Result<PurgeOutcome> {
    rewrite_job(
        &app,
        &state,
        repo,
        "Remover do histórico",
        move |git, root, ctx| async move {
            purge::purge(&git, &root, &path, &confirm, Some(&ctx)).await
        },
    )
    .await
}

/// Devolve as refs de antes da reescrita.
#[tauri::command]
async fn history_purge_undo(
    app: AppHandle,
    state: State<'_, AppState>,
    repo: u32,
    backup: String,
) -> Result<()> {
    rewrite_job(
        &app,
        &state,
        repo,
        "Desfazer remoção do histórico",
        move |git, root, _ctx| async move { purge::undo(&git, &root, &backup).await },
    )
    .await
}

/// Apaga o backup e os objetos antigos (sem volta).
#[tauri::command]
async fn history_purge_cleanup(
    app: AppHandle,
    state: State<'_, AppState>,
    repo: u32,
    backup: String,
) -> Result<PurgeCleanup> {
    rewrite_job(
        &app,
        &state,
        repo,
        "Limpar objetos antigos",
        move |git, root, ctx| async move { purge::cleanup(&git, &root, &backup, Some(&ctx)).await },
    )
    .await
}

/// Envia uma branch reescrita com `--force-with-lease`, só por ação explícita.
#[tauri::command]
async fn history_purge_push(
    app: AppHandle,
    state: State<'_, AppState>,
    repo: u32,
    branch: String,
    remote: String,
) -> Result<()> {
    rewrite_job(
        &app,
        &state,
        repo,
        "Enviar branch reescrita",
        move |git, root, ctx| async move {
            purge::push_branch(&git, &root, &remote, &branch, &ctx).await
        },
    )
    .await
}

write_cmd!(history_purge_untrack, "Parar de rastrear", (path: String),
    |git, root| purge::untrack(&git, &root, &path));
