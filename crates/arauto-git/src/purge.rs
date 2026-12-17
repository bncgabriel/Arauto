//! Remover um arquivo de todo o histórico (ex.: `.env` commitado sem querer).
//!
//! `git fast-export --no-data` → [`purge_filter`](crate::purge_filter) →
//! `git fast-import --force`, sem depender de `git filter-repo`. Só
//! `refs/heads` e `refs/tags` são reescritos; `refs/remotes` fica como está
//! (é o valor esperado do `--force-with-lease` e a prova do que já foi
//! enviado). Antes de mexer, as refs originais vão para
//! `refs/arauto/backup/<id>/…`; apagar os objetos antigos é um passo à parte
//! ([`cleanup`]) e o push nunca é automático ([`push_branch`]).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::BufReader;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use arauto_core::{AppError, ErrorCode, JobContext};
use serde::Serialize;
use ts_rs::TS;

use crate::purge_filter::{FilterReport, PathSet, filter_stream};
use crate::refs::{git_dir, pending_op};
use crate::status::{self, ChangeKind};
use crate::version::GitVersion;
use crate::{GitCli, RunOpts};

/// Por que a reescrita não pode seguir. Cada um tem mensagem própria.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PurgeBlocker {
    InvalidPath,
    PathNotInHistory,
    DirtyTree,
    OperationInProgress,
    DetachedHead,
    ShallowClone,
    ConfirmationMismatch,
    /// Desfazer: uma branch ou tag andou depois da reescrita.
    BackupDiverged,
    /// O backup pedido não existe.
    BackupNotFound,
}

impl PurgeBlocker {
    pub fn message(self) -> &'static str {
        match self {
            Self::InvalidPath => {
                "Caminho inválido: use o caminho do arquivo relativo à raiz do repositório"
            }
            Self::PathNotInHistory => "Esse arquivo não aparece no histórico das branches e tags",
            Self::DirtyTree => {
                "Há alterações não commitadas em arquivos rastreados; faça commit ou guarde-as (stash) antes"
            }
            Self::OperationInProgress => {
                "Há um merge, rebase, cherry-pick ou outra operação em andamento; termine ou aborte antes"
            }
            Self::DetachedHead => "O HEAD está solto (sem branch); volte para uma branch antes",
            Self::ShallowClone => {
                "Este clone é raso (parcial); reescrever o histórico dele não é seguro"
            }
            Self::ConfirmationMismatch => "O texto digitado não é igual ao caminho do arquivo",
            Self::BackupDiverged => {
                "Uma branch ou tag mudou depois da reescrita; desfazer agora perderia esse trabalho"
            }
            Self::BackupNotFound => "Esse backup não existe mais",
        }
    }

    pub fn error(self) -> AppError {
        AppError::new(ErrorCode::Blocked, self.message())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PurgeRefKind {
    Branch,
    Tag,
}

/// Branch ou tag que muda de SHA.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PurgeRef {
    /// Nome curto (`main`, `v1.0`).
    pub name: String,
    pub kind: PurgeRefKind,
    /// Branch com commits que já estão em alguma ref remota. Tags: o git não
    /// guarda onde elas foram enviadas, então ficam `false`.
    pub pushed: bool,
    /// Ref remota da branch (`origin/main`), quando existe.
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PurgePreview {
    pub path: String,
    /// Todos os nomes que serão removidos: o pedido e os que ele teve em renomeações.
    pub paths: Vec<String>,
    /// Por que o arquivo parece conter segredo (a primeira tela manda revogá-lo).
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_hint: Option<String>,
    /// O arquivo está no índice (rastreado agora).
    pub tracked: bool,
    pub total_commits: u32,
    /// Commits que mudam de SHA.
    pub affected_commits: u32,
    /// Commits assinados que perdem a assinatura.
    pub signed_commits: u32,
    /// Commits que mudam e já estão em alguma ref remota.
    pub pushed_commits: u32,
    pub already_pushed: bool,
    pub refs: Vec<PurgeRef>,
    /// Stashes existentes: não são reescritos.
    pub stashes: u32,
    pub blockers: Vec<PurgeBlocker>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PurgeOutcome {
    /// Id do backup (`AAAAMMDD-HHMMSS`).
    pub backup: String,
    pub paths: Vec<String>,
    pub affected_commits: u32,
    pub refs: Vec<PurgeRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PurgeBackup {
    pub id: String,
    pub path: String,
    /// Quantas refs o backup guarda.
    pub refs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PurgeCleanup {
    /// Refs que ainda alcançam o arquivo (normalmente `refs/remotes/*` até o push).
    pub remaining: Vec<String>,
}

// --- Caminho e segredo ---

/// Valida o caminho relativo à raiz.
pub fn validate_path(path: &str) -> Result<(), PurgeBlocker> {
    let bad = path.is_empty()
        || path.trim() != path
        || path.starts_with(['/', '-'])
        || path.ends_with('/')
        || path.contains('\0')
        || path.split('/').any(|c| matches!(c, "" | "." | ".."))
        || path
            .split('/')
            .next()
            .is_some_and(|c| c.eq_ignore_ascii_case(".git"));
    if bad {
        Err(PurgeBlocker::InvalidPath)
    } else {
        Ok(())
    }
}

/// Por que o arquivo parece ter credenciais, olhando o nome e o conteúdo.
pub fn secret_reason(path: &str, content: &[u8]) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    let by_name = (name == ".env"
        || (name.starts_with(".env.")
            && !["example", "sample", "template", "dist"].contains(&ext)))
        || ["pem", "key", "p12", "pfx", "jks", "keystore", "ppk"].contains(&ext)
        || (["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"]
            .iter()
            .any(|p| name.starts_with(p))
            && ext != "pub")
        || [
            ".npmrc",
            ".netrc",
            ".pypirc",
            ".git-credentials",
            "credentials",
        ]
        .contains(&name.as_str())
        || name.starts_with("credentials.")
        || name.contains("secret");
    if by_name {
        return Some("o nome do arquivo lembra um arquivo de segredos".to_owned());
    }
    let text = String::from_utf8_lossy(&content[..content.len().min(64 * 1024)]).into_owned();
    let akia = text.match_indices("AKIA").any(|(i, _)| {
        text.get(i + 4..i + 20).is_some_and(|t| {
            t.chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        })
    });
    let tokens = ["ghp_", "gho_", "github_pat_", "glpat-", "xoxb-", "xoxp-"];
    let password = text.to_lowercase().lines().any(|l| {
        l.find("password")
            .is_some_and(|i| l[i + 8..].trim_start().starts_with(['=', ':']))
    });
    if text.contains("PRIVATE KEY-----")
        || akia
        || tokens.iter().any(|t| text.contains(t))
        || password
    {
        return Some("o conteúdo parece ter uma chave, token ou senha".to_owned());
    }
    None
}

/// Id do backup para o instante dado (segundos desde 1970, UTC).
pub fn backup_id(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Dias desde 1970 para data civil (algoritmo de Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// SHAs dos commits com assinatura na saída de `git log --format=raw`.
fn parse_raw_signed(raw: &str) -> HashSet<String> {
    let mut signed = HashSet::new();
    let mut current: Option<&str> = None;
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("commit ") {
            current = rest.split_whitespace().next();
        } else if line.starts_with("gpgsig")
            && let Some(oid) = current
        {
            signed.insert(oid.to_owned());
        }
    }
    signed
}

// --- Git ---

fn git_error(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::GitFailed, msg)
}

/// Processo do git para o encadeamento em fluxo (o `GitCli` só coleta saída).
fn std_command(git: &GitCli, repo: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(git.program_path());
    cmd.current_dir(repo)
        .args(args)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

async fn out(git: &GitCli, repo: &Path, args: &[&str]) -> Result<String, AppError> {
    Ok(git.read(repo, args).await?.stdout_str().trim().to_owned())
}

/// Heads e tags com o SHA de cada um.
async fn refs_map(git: &GitCli, repo: &Path) -> Result<BTreeMap<String, String>, AppError> {
    ref_list(git, repo, &["refs/heads", "refs/tags"]).await
}

async fn ref_list(
    git: &GitCli,
    repo: &Path,
    patterns: &[&str],
) -> Result<BTreeMap<String, String>, AppError> {
    let mut args = vec!["for-each-ref", "--format=%(refname) %(objectname)"];
    args.extend_from_slice(patterns);
    Ok(out(git, repo, &args)
        .await?
        .lines()
        .filter_map(|l| l.split_once(' '))
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
        .collect())
}

/// Transação de refs por `update-ref --stdin`.
async fn ref_transaction(git: &GitCli, repo: &Path, script: &str) -> Result<(), AppError> {
    if script.is_empty() {
        return Ok(());
    }
    let script = format!("start\n{script}prepare\ncommit\n");
    git.run(
        repo,
        &["update-ref", "--stdin"],
        RunOpts {
            stdin: Some(script.as_bytes()),
            ..Default::default()
        },
    )
    .await
    .map(drop)
}

/// Motivos que impedem mexer no histórico agora (sem olhar o caminho).
async fn basic_blockers(git: &GitCli, repo: &Path) -> Result<Vec<PurgeBlocker>, AppError> {
    let mut found = Vec::new();
    let st = status::status(git, repo).await?;
    let dirty = st.files.iter().any(|f| {
        f.conflicted || f.staged.is_some() || f.unstaged.is_some_and(|k| k != ChangeKind::Untracked)
    });
    if dirty {
        found.push(PurgeBlocker::DirtyTree);
    }
    if pending_op(&git_dir(git, repo).await?).is_some() {
        found.push(PurgeBlocker::OperationInProgress);
    }
    if st.branch.is_none() && st.head.is_some() {
        found.push(PurgeBlocker::DetachedHead);
    }
    if out(git, repo, &["rev-parse", "--is-shallow-repository"]).await? == "true" {
        found.push(PurgeBlocker::ShallowClone);
    }
    Ok(found)
}

/// Pares `(origem, destino)` de renomeações exatas em todo o histórico.
/// Sem pathspec: um pathspec limitaria a detecção a ele mesmo e perderia `x → .env`.
async fn rename_pairs(git: &GitCli, repo: &Path) -> Result<Vec<(String, String)>, AppError> {
    let raw = git
        .read(
            repo,
            &[
                "log",
                "--branches",
                "--tags",
                "-M90%",
                "--diff-filter=R",
                "--name-status",
                "-z",
                "--format=",
            ],
        )
        .await?
        .stdout;
    let text = String::from_utf8_lossy(&raw);
    let mut tokens = text.split('\0').filter(|t| !t.is_empty());
    let mut pairs = Vec::new();
    while let Some(t) = tokens.next() {
        if t.starts_with('R')
            && t[1..].chars().all(|c| c.is_ascii_digit())
            && let (Some(src), Some(dst)) = (tokens.next(), tokens.next())
        {
            pairs.push((src.to_owned(), dst.to_owned()));
        }
    }
    Ok(pairs)
}

/// O caminho pedido primeiro, depois os outros nomes que ele teve.
fn rename_closure(path: &str, pairs: &[(String, String)]) -> Vec<String> {
    let mut set: BTreeSet<String> = BTreeSet::from([path.to_owned()]);
    loop {
        let before = set.len();
        for (src, dst) in pairs {
            if set.contains(src) || set.contains(dst) {
                set.insert(src.clone());
                set.insert(dst.clone());
            }
        }
        if set.len() == before {
            break;
        }
    }
    set.remove(path);
    std::iter::once(path.to_owned()).chain(set).collect()
}

async fn signed_commits(git: &GitCli, repo: &Path) -> Result<HashSet<String>, AppError> {
    let raw = git
        .read(repo, &["log", "--branches", "--tags", "--format=raw"])
        .await?
        .stdout_str();
    Ok(parse_raw_signed(&raw))
}

async fn in_history(git: &GitCli, repo: &Path, paths: &[String]) -> Result<bool, AppError> {
    let mut args = vec![
        "--literal-pathspecs",
        "rev-list",
        "-n1",
        "--branches",
        "--tags",
        "--full-history",
        "--",
    ];
    args.extend(paths.iter().map(String::as_str));
    Ok(!out(git, repo, &args).await?.is_empty())
}

fn export_command(git: &GitCli, repo: &Path) -> Command {
    let mut args = vec![
        "fast-export",
        "--no-data",
        "--show-original-ids",
        "--use-done-feature",
        "--signed-tags=strip",
        "--reencode=no",
    ];
    if git.version()
        >= (GitVersion {
            major: 2,
            minor: 41,
            patch: 0,
        })
    {
        args.push("--signed-commits=strip");
    }
    args.extend(["--branches", "--tags"]);
    std_command(git, repo, &args)
}

fn drain(mut r: impl std::io::Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = r.read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).trim().to_owned()
    })
}

fn kill(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// `fast-export | filtro | fast-import` (ou só o filtro, sem `import`). As
/// refs só mudam quando o `fast-import` recebe o `done`: qualquer erro ou
/// cancelamento antes disso mata os dois processos e o repositório fica como estava.
fn run_pipeline(
    export: Command,
    import: Option<Command>,
    paths: &PathSet,
    signed: &HashSet<String>,
    stop: &dyn Fn() -> bool,
) -> Result<FilterReport, AppError> {
    let mut export = export;
    export.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut export = export.spawn()?;
    let export_err = drain(export.stderr.take().expect("stderr piped"));
    let reader = BufReader::with_capacity(1 << 16, export.stdout.take().expect("stdout piped"));

    let mut import = match import {
        Some(mut cmd) => {
            cmd.stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped());
            match cmd.spawn() {
                Ok(c) => Some(c),
                Err(e) => {
                    kill(&mut export);
                    return Err(e.into());
                }
            }
        }
        None => None,
    };
    let import_err = import
        .as_mut()
        .map(|c| drain(c.stderr.take().expect("stderr piped")));
    let result = match import.as_mut() {
        Some(c) => {
            let mut stdin =
                std::io::BufWriter::with_capacity(1 << 16, c.stdin.take().expect("stdin piped"));
            filter_stream(reader, &mut stdin, paths, signed, stop)
            // `stdin` fecha aqui, no fim do bloco.
        }
        None => filter_stream(reader, std::io::sink(), paths, signed, stop),
    };
    match result {
        Err(e) => {
            kill(&mut export);
            if let Some(c) = import.as_mut() {
                kill(c);
            }
            let export_msg = export_err.join().unwrap_or_default();
            if let Some(h) = import_err {
                let _ = h.join();
            }
            if e.code == ErrorCode::Cancelled || export_msg.is_empty() {
                Err(e)
            } else {
                Err(git_error(format!("git fast-export falhou: {export_msg}")))
            }
        }
        Ok(report) => {
            let status = export.wait()?;
            let export_msg = export_err.join().unwrap_or_default();
            if !status.success() {
                if let Some(c) = import.as_mut() {
                    kill(c);
                }
                return Err(git_error(format!("git fast-export falhou: {export_msg}")));
            }
            if let Some(mut c) = import {
                let status = c.wait()?;
                let msg = import_err
                    .map(|h| h.join().unwrap_or_default())
                    .unwrap_or_default();
                if !status.success() {
                    return Err(git_error(format!("git fast-import falhou: {msg}")));
                }
            }
            Ok(report)
        }
    }
}

async fn run_blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?
}

fn kind_of(refname: &str) -> PurgeRefKind {
    if refname.starts_with("refs/tags/") {
        PurgeRefKind::Tag
    } else {
        PurgeRefKind::Branch
    }
}

fn short_name(refname: &str) -> String {
    refname
        .strip_prefix("refs/heads/")
        .or_else(|| refname.strip_prefix("refs/tags/"))
        .unwrap_or(refname)
        .to_owned()
}

/// Refs remotas (`origin/main` → SHA).
async fn remote_refs(git: &GitCli, repo: &Path) -> Result<BTreeMap<String, String>, AppError> {
    Ok(ref_list(git, repo, &["refs/remotes"])
        .await?
        .into_iter()
        .filter(|(n, _)| !n.ends_with("/HEAD"))
        .filter_map(|(n, s)| Some((n.strip_prefix("refs/remotes/")?.to_owned(), s)))
        .collect())
}

/// `origin/main` das refs remotas para a branch `main`; prefere a que satisfaz `prefer`.
fn remote_for(
    remotes: &BTreeMap<String, String>,
    branch: &str,
    prefer: impl Fn(&str) -> bool,
) -> Option<String> {
    let mut found: Vec<_> = remotes
        .iter()
        .filter(|(n, _)| n.split_once('/').is_some_and(|(_, b)| b == branch))
        .collect();
    found.sort_by_key(|(_, sha)| !prefer(sha));
    found.first().map(|(n, _)| (*n).clone())
}

async fn secret_hint(git: &GitCli, repo: &Path, path: &str) -> Option<String> {
    let sha = out(
        git,
        repo,
        &[
            "--literal-pathspecs",
            "log",
            "-1",
            "--format=%H",
            "--branches",
            "--tags",
            "--diff-filter=AMR",
            "--",
            path,
        ],
    )
    .await
    .ok()
    .filter(|s| !s.is_empty());
    let content = match sha {
        Some(sha) => git
            .read(repo, &["cat-file", "blob", &format!("{sha}:{path}")])
            .await
            .map(|o| o.stdout)
            .unwrap_or_default(),
        None => Vec::new(),
    };
    secret_reason(path, &content)
}

struct Analysis {
    paths: Vec<String>,
    report: FilterReport,
    signed: HashSet<String>,
}

async fn analyze(git: &GitCli, repo: &Path, path: &str) -> Result<Analysis, AppError> {
    let paths = rename_closure(path, &rename_pairs(git, repo).await?);
    let signed = signed_commits(git, repo).await?;
    let set = PathSet::new(&paths);
    let export = export_command(git, repo);
    let signed2 = signed.clone();
    let report =
        run_blocking(move || run_pipeline(export, None, &set, &signed2, &|| false)).await?;
    Ok(Analysis {
        paths,
        report,
        signed,
    })
}

fn has_refs(map: &BTreeMap<String, String>) -> bool {
    !map.is_empty()
}

pub async fn preview(git: &GitCli, repo: &Path, path: &str) -> Result<PurgePreview, AppError> {
    let mut prev = PurgePreview {
        path: path.to_owned(),
        paths: vec![path.to_owned()],
        secret_hint: None,
        tracked: false,
        total_commits: 0,
        affected_commits: 0,
        signed_commits: 0,
        pushed_commits: 0,
        already_pushed: false,
        refs: Vec::new(),
        stashes: 0,
        blockers: Vec::new(),
    };
    if validate_path(path).is_err() {
        prev.blockers.push(PurgeBlocker::InvalidPath);
        return Ok(prev);
    }
    prev.blockers = basic_blockers(git, repo).await?;
    prev.tracked = !out(
        git,
        repo,
        &["--literal-pathspecs", "ls-files", "--cached", "--", path],
    )
    .await?
    .is_empty();
    prev.stashes = out(git, repo, &["stash", "list", "--format=%H"])
        .await?
        .lines()
        .count() as u32;
    if !has_refs(&refs_map(git, repo).await?) {
        prev.blockers.push(PurgeBlocker::PathNotInHistory);
        return Ok(prev);
    }

    let a = analyze(git, repo, path).await?;
    prev.paths = a.paths;
    prev.total_commits = a.report.commits;
    if a.report.removed == 0 {
        prev.blockers.push(PurgeBlocker::PathNotInHistory);
        return Ok(prev);
    }
    prev.secret_hint = secret_hint(git, repo, path).await;
    prev.affected_commits = a.report.changed_oids.len() as u32;
    prev.signed_commits = a.signed.len() as u32;

    let remotes = remote_refs(git, repo).await?;
    let changed = &a.report.changed_oids;
    for name in &a.report.changed_refs {
        let kind = kind_of(name);
        let short = short_name(name);
        let (pushed, remote) = if kind == PurgeRefKind::Branch {
            let pushed = remotes.iter().any(|(n, sha)| {
                n.split_once('/').is_some_and(|(_, b)| b == short) && changed.contains(sha)
            });
            (
                pushed,
                remote_for(&remotes, &short, |sha| changed.contains(sha)),
            )
        } else {
            (false, None)
        };
        prev.refs.push(PurgeRef {
            name: short,
            kind,
            pushed,
            remote,
        });
    }
    if !remotes.is_empty() {
        let on_remote: HashSet<String> = out(git, repo, &["rev-list", "--remotes"])
            .await?
            .lines()
            .map(str::to_owned)
            .collect();
        prev.pushed_commits = changed.iter().filter(|c| on_remote.contains(*c)).count() as u32;
    }
    prev.already_pushed = prev.pushed_commits > 0;
    Ok(prev)
}

// --- Backup ---

const BACKUP: &str = "refs/arauto/backup";

fn check_id(id: &str) -> Result<(), AppError> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(PurgeBlocker::BackupNotFound.error());
    }
    Ok(())
}

/// Tudo o que há sob `refs/arauto/backup/`: `(id, resto) → (ref, SHA)`.
async fn backup_refs(
    git: &GitCli,
    repo: &Path,
) -> Result<Vec<(String, String, String, String)>, AppError> {
    Ok(ref_list(git, repo, &[BACKUP])
        .await?
        .into_iter()
        .filter_map(|(name, sha)| {
            let rest = name.strip_prefix(BACKUP)?.strip_prefix('/')?;
            let (id, tail) = rest.split_once('/')?;
            Some((id.to_owned(), tail.to_owned(), name.clone(), sha))
        })
        .collect())
}

pub async fn backups(git: &GitCli, repo: &Path) -> Result<Vec<PurgeBackup>, AppError> {
    let all = backup_refs(git, repo).await?;
    let mut by_id: BTreeMap<String, (String, u32)> = BTreeMap::new();
    for (id, tail, _, sha) in &all {
        let entry = by_id.entry(id.clone()).or_default();
        if tail == "meta" {
            let blob = git.read(repo, &["cat-file", "blob", sha]).await?.stdout;
            entry.0 = String::from_utf8_lossy(&blob)
                .split('\0')
                .next()
                .unwrap_or("")
                .to_owned();
        } else if tail.starts_with("heads/") || tail.starts_with("tags/") {
            entry.1 += 1;
        }
    }
    let mut list: Vec<_> = by_id
        .into_iter()
        .map(|(id, (path, refs))| PurgeBackup { id, path, refs })
        .collect();
    list.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(list)
}

async fn backup_paths(git: &GitCli, repo: &Path, id: &str) -> Result<Vec<String>, AppError> {
    check_id(id)?;
    let meta = format!("{BACKUP}/{id}/meta");
    let sha = out(git, repo, &["rev-parse", "--verify", "-q", &meta])
        .await
        .map_err(|_| PurgeBlocker::BackupNotFound.error())?;
    let blob = git.read(repo, &["cat-file", "blob", &sha]).await?.stdout;
    Ok(String::from_utf8_lossy(&blob)
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect())
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

async fn create_backup(
    git: &GitCli,
    repo: &Path,
    paths: &[String],
    before: &BTreeMap<String, String>,
) -> Result<String, AppError> {
    let taken: HashSet<String> = backup_refs(git, repo)
        .await?
        .into_iter()
        .map(|b| b.0)
        .collect();
    let base = backup_id(now_secs());
    let id = std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|c| !taken.contains(c))
        .expect("iterador infinito");
    let meta = paths.join("\0");
    let blob = git
        .run(
            repo,
            &["hash-object", "-w", "--stdin"],
            RunOpts {
                stdin: Some(meta.as_bytes()),
                ..Default::default()
            },
        )
        .await?
        .stdout_str();
    let mut script = format!("create {BACKUP}/{id}/meta {}\n", blob.trim());
    for (name, sha) in before {
        let rest = name.strip_prefix("refs/").unwrap_or(name);
        script.push_str(&format!("create {BACKUP}/{id}/{rest} {sha}\n"));
    }
    ref_transaction(git, repo, &script).await?;
    Ok(id)
}

async fn delete_backup(git: &GitCli, repo: &Path, id: &str) -> Result<(), AppError> {
    let mut script = String::new();
    for (bid, _, name, sha) in backup_refs(git, repo).await? {
        if bid == id {
            script.push_str(&format!("delete {name} {sha}\n"));
        }
    }
    ref_transaction(git, repo, &script).await
}

/// Refs que mudaram entre `before` e `after`, como a interface mostra.
fn changed_refs(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
    remotes: &BTreeMap<String, String>,
) -> Vec<PurgeRef> {
    after
        .iter()
        .filter(|(n, sha)| before.get(*n).is_some_and(|b| b != *sha))
        .map(|(name, sha)| {
            let kind = kind_of(name);
            let short = short_name(name);
            let remote = (kind == PurgeRefKind::Branch)
                .then(|| remote_for(remotes, &short, |_| true))
                .flatten()
                .filter(|r| remotes.get(r).is_some_and(|s| s != sha));
            PurgeRef {
                name: short,
                kind,
                pushed: remote.is_some(),
                remote,
            }
        })
        .collect()
}

// --- Reescrita ---

pub async fn purge(
    git: &GitCli,
    repo: &Path,
    path: &str,
    confirm: &str,
    ctx: Option<&JobContext>,
) -> Result<PurgeOutcome, AppError> {
    validate_path(path).map_err(PurgeBlocker::error)?;
    if confirm != path {
        return Err(PurgeBlocker::ConfirmationMismatch.error());
    }
    if let Some(b) = basic_blockers(git, repo).await?.first() {
        return Err(b.error());
    }
    let before = refs_map(git, repo).await?;
    let paths = rename_closure(path, &rename_pairs(git, repo).await?);
    if !has_refs(&before) || !in_history(git, repo, &paths).await? {
        return Err(PurgeBlocker::PathNotInHistory.error());
    }
    let signed = signed_commits(git, repo).await?;
    if ctx.is_some_and(JobContext::is_cancelled) {
        return Err(AppError::cancelled());
    }
    if let Some(ctx) = ctx {
        ctx.progress("Guardando as refs originais", None);
    }
    let id = create_backup(git, repo, &paths, &before).await?;

    if let Some(ctx) = ctx {
        ctx.progress("Reescrevendo o histórico", None);
    }
    let set = PathSet::new(&paths);
    let export = export_command(git, repo);
    let import = std_command(git, repo, &["fast-import", "--force", "--quiet", "--done"]);
    let cancel = ctx.cloned();
    let piped = run_blocking(move || {
        run_pipeline(export, Some(import), &set, &signed, &|| {
            cancel.as_ref().is_some_and(JobContext::is_cancelled)
        })
    })
    .await;
    let report = match piped {
        Ok(r) => r,
        Err(e) => {
            let _ = delete_backup(git, repo, &id).await;
            return Err(e);
        }
    };

    let after = refs_map(git, repo).await?;
    if in_history(git, repo, &paths).await? {
        // Não deveria acontecer: volta ao que era e avisa.
        restore_refs(git, repo, &before, &after).await?;
        let _ = git.write(repo, &["reset", "-q"]).await;
        delete_backup(git, repo, &id).await?;
        return Err(git_error(
            "A reescrita terminou, mas o arquivo ainda aparece no histórico; nada foi alterado",
        ));
    }
    // Trava do desfazer: o valor de cada ref logo depois da reescrita.
    let mut script = String::new();
    for (name, sha) in &after {
        if before.contains_key(name) {
            let rest = name.strip_prefix("refs/").unwrap_or(name);
            script.push_str(&format!("create {BACKUP}/{id}/after/{rest} {sha}\n"));
        }
    }
    ref_transaction(git, repo, &script).await?;
    // O índice acompanha o novo HEAD; o arquivo fica na pasta, sem rastreio.
    git.write(repo, &["reset", "-q"]).await?;

    let remotes = remote_refs(git, repo).await?;
    Ok(PurgeOutcome {
        backup: id,
        paths,
        affected_commits: report.changed_oids.len() as u32,
        refs: changed_refs(&before, &after, &remotes),
    })
}

/// Leva as refs de `from` de volta aos valores de `to` (só as que diferem).
async fn restore_refs(
    git: &GitCli,
    repo: &Path,
    to: &BTreeMap<String, String>,
    from: &BTreeMap<String, String>,
) -> Result<(), AppError> {
    let mut script = String::new();
    for (name, sha) in to {
        match from.get(name) {
            Some(cur) if cur != sha => script.push_str(&format!("update {name} {sha} {cur}\n")),
            None => script.push_str(&format!("create {name} {sha}\n")),
            _ => {}
        }
    }
    ref_transaction(git, repo, &script).await
}

pub async fn undo(git: &GitCli, repo: &Path, backup: &str) -> Result<(), AppError> {
    check_id(backup)?;
    let all = backup_refs(git, repo).await?;
    let mine: Vec<_> = all.iter().filter(|b| b.0 == backup).collect();
    if mine.is_empty() {
        return Err(PurgeBlocker::BackupNotFound.error());
    }
    let basic = basic_blockers(git, repo).await?;
    if let Some(b) = basic.iter().find(|b| {
        matches!(
            b,
            PurgeBlocker::DirtyTree | PurgeBlocker::OperationInProgress
        )
    }) {
        return Err(b.error());
    }
    let original = |t: &str| t.starts_with("heads/") || t.starts_with("tags/");
    let originals: BTreeMap<String, String> = mine
        .iter()
        .filter(|b| original(&b.1))
        .map(|b| (format!("refs/{}", b.1), b.3.clone()))
        .collect();
    let rewritten: BTreeMap<String, String> = mine
        .iter()
        .filter_map(|b| Some((format!("refs/{}", b.1.strip_prefix("after/")?), b.3.clone())))
        .collect();
    let current = refs_map(git, repo).await?;
    if originals.keys().any(|n| current.get(n) != rewritten.get(n)) {
        return Err(PurgeBlocker::BackupDiverged.error());
    }
    let mut script = String::new();
    for (name, sha) in &originals {
        if current.get(name) != Some(sha) {
            let cur = &current[name];
            script.push_str(&format!("update {name} {sha} {cur}\n"));
        }
    }
    for b in &mine {
        script.push_str(&format!("delete {} {}\n", b.2, b.3));
    }
    ref_transaction(git, repo, &script).await?;
    git.write(repo, &["reset", "-q"]).await.map(drop)
}

/// Refs (de qualquer tipo) cujo histórico ainda alcança algum dos caminhos.
async fn refs_reaching(
    git: &GitCli,
    repo: &Path,
    paths: &[String],
) -> Result<Vec<String>, AppError> {
    let names = out(git, repo, &["for-each-ref", "--format=%(refname)"]).await?;
    let mut found = Vec::new();
    for name in names.lines() {
        let mut args = vec![
            "--literal-pathspecs",
            "rev-list",
            "-n1",
            "--full-history",
            name,
            "--",
        ];
        args.extend(paths.iter().map(String::as_str));
        if !out(git, repo, &args).await?.is_empty() {
            found.push(name.to_owned());
        }
    }
    Ok(found)
}

pub async fn cleanup(
    git: &GitCli,
    repo: &Path,
    backup: &str,
    ctx: Option<&JobContext>,
) -> Result<PurgeCleanup, AppError> {
    let paths = backup_paths(git, repo, backup).await?;
    delete_backup(git, repo, backup).await?;
    let remaining = refs_reaching(git, repo, &paths).await?;

    // O reflog de cada ref é apagado, menos o de `refs/stash` (a pilha de
    // stashes mora nele).
    if let Some(ctx) = ctx {
        ctx.progress("Apagando os objetos antigos", None);
    }
    let names = out(git, repo, &["for-each-ref", "--format=%(refname)"]).await?;
    let names: Vec<&str> = names.lines().filter(|n| *n != "refs/stash").collect();
    git.write(repo, &["reflog", "expire", "--expire=now", "HEAD"])
        .await?;
    for chunk in names.chunks(200) {
        let mut args = vec!["reflog", "expire", "--expire=now"];
        args.extend_from_slice(chunk);
        git.write(repo, &args).await?;
    }
    match ctx {
        Some(ctx) => {
            git.run_job(repo, &["gc", "--prune=now", "--quiet"], ctx)
                .await?
        }
        None => git.write(repo, &["gc", "--prune=now", "--quiet"]).await?,
    };
    Ok(PurgeCleanup { remaining })
}

/// Envia uma branch reescrita com `--force-with-lease` conferindo o valor
/// que a ref remota tem agora.
pub async fn push_branch(
    git: &GitCli,
    repo: &Path,
    remote: &str,
    branch: &str,
    ctx: &JobContext,
) -> Result<(), AppError> {
    let (remote, branch) = (crate::ops::arg(remote)?, crate::ops::arg(branch)?);
    if !crate::ops::remotes(git, repo)
        .await?
        .iter()
        .any(|r| r == remote)
    {
        return Err(git_error(format!(
            "O remoto {remote} não existe neste repositório"
        )));
    }
    let tracking = format!("refs/remotes/{remote}/{branch}");
    let expected = out(git, repo, &["rev-parse", "--verify", "-q", &tracking])
        .await
        .map_err(|_| {
            git_error(format!(
                "A branch {branch} não tem referência em {remote}; não há como conferir o servidor antes de forçar"
            ))
        })?;
    let local = format!("refs/heads/{branch}");
    let lease = format!("--force-with-lease={local}:{expected}");
    let spec = format!("{local}:{local}");
    git.run_job(repo, &["push", "--progress", &lease, remote, &spec], ctx)
        .await
        .map(drop)
}

/// Atalho do caso simples: para de rastrear o arquivo e o põe no `.gitignore`.
pub async fn untrack(git: &GitCli, repo: &Path, path: &str) -> Result<(), AppError> {
    validate_path(path).map_err(PurgeBlocker::error)?;
    if out(
        git,
        repo,
        &["--literal-pathspecs", "ls-files", "--cached", "--", path],
    )
    .await?
    .is_empty()
    {
        return Err(git_error("Esse arquivo não está sendo rastreado"));
    }
    git.write(
        repo,
        &["--literal-pathspecs", "rm", "--cached", "-q", "--", path],
    )
    .await?;
    let mut pattern = String::from("/");
    for c in path.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    if pattern.ends_with(' ') {
        pattern.insert(pattern.len() - 1, '\\');
    }
    crate::ops::ignore(repo, &pattern).await
}

#[cfg(test)]
#[path = "purge_tests.rs"]
mod tests;
