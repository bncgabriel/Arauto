//! Operações de escrita, todas pelo `git` do sistema (hooks, assinatura e
//! credenciais iguais ao terminal). Operações de rede ficam em `remote_*` e
//! rodam como job, com progresso.

use std::path::Path;

use arauto_core::{AppError, ErrorCode, JobContext};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::refs::PendingOp;
use crate::{GitCli, RunOpts};

/// Nomes e revisões vindos da interface nunca podem virar opções do git.
fn arg(value: &str) -> Result<&str, AppError> {
    if value.is_empty() || value.starts_with('-') || value.contains('\0') {
        return Err(AppError::new(
            ErrorCode::Internal,
            format!("nome inválido: {value:?}"),
        ));
    }
    Ok(value)
}

fn paths_args<'a>(head: &[&'a str], paths: &'a [String]) -> Result<Vec<&'a str>, AppError> {
    if paths.is_empty() {
        return Err(AppError::new(
            ErrorCode::Internal,
            "nenhum arquivo selecionado",
        ));
    }
    // Cada caminho casa só consigo mesmo: um arquivo chamado `*` ou `:/` não vira
    // curinga nem pathspec mágico (descartar `*` não pode apagar tudo).
    let mut v = vec!["--literal-pathspecs"];
    v.extend_from_slice(head);
    v.push("--");
    v.extend(paths.iter().map(String::as_str));
    Ok(v)
}

pub async fn stage(git: &GitCli, repo: &Path, paths: &[String]) -> Result<(), AppError> {
    git.write(repo, &paths_args(&["add", "-A"], paths)?)
        .await
        .map(drop)
}

pub async fn unstage(git: &GitCli, repo: &Path, paths: &[String]) -> Result<(), AppError> {
    let has_head = git
        .read(repo, &["rev-parse", "--verify", "-q", "HEAD"])
        .await
        .is_ok();
    let head: &[&str] = if has_head {
        &["restore", "--staged"]
    } else {
        &["rm", "--cached", "-r", "-q"]
    };
    git.write(repo, &paths_args(head, paths)?).await.map(drop)
}

/// Descarta mudanças. Arquivos rastreados voltam ao index; não rastreados são apagados.
pub async fn discard(
    git: &GitCli,
    repo: &Path,
    tracked: &[String],
    untracked: &[String],
) -> Result<(), AppError> {
    if !tracked.is_empty() {
        git.write(repo, &paths_args(&["restore", "--worktree"], tracked)?)
            .await?;
    }
    if !untracked.is_empty() {
        git.write(repo, &paths_args(&["clean", "-f", "-q"], untracked)?)
            .await?;
    }
    Ok(())
}

/// `sign`: `Some(true)` assina (`-S`), `Some(false)` não assina mesmo com
/// `commit.gpgsign`, `None` segue a configuração.
pub async fn commit(
    git: &GitCli,
    repo: &Path,
    message: &str,
    amend: bool,
    sign: Option<bool>,
) -> Result<(), AppError> {
    if message.trim().is_empty() {
        return Err(AppError::new(
            ErrorCode::GitFailed,
            "A mensagem do commit está vazia",
        ));
    }
    let mut args = vec!["commit", "-F", "-"];
    if amend {
        args.push("--amend");
    }
    match sign {
        Some(true) => args.push("-S"),
        Some(false) => args.push("--no-gpg-sign"),
        None => {}
    }
    git.run(
        repo,
        &args,
        RunOpts {
            stdin: Some(message.as_bytes()),
            ..Default::default()
        },
    )
    .await
    .map(drop)
}

/// Como o commit vai sair: assinado ou não (e com que tipo de chave) e se
/// há hook de pre-commit para rodar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct CommitSettings {
    /// `commit.gpgsign` ligado.
    pub sign: bool,
    /// `openpgp`, `ssh` ou `x509` (`gpg.format`).
    pub sign_format: String,
    /// Há chave configurada (`user.signingkey`); sem ela o `-S` do GPG usa o e-mail.
    pub has_signing_key: bool,
    pub pre_commit_hook: bool,
}

pub async fn commit_settings(git: &GitCli, repo: &Path) -> Result<CommitSettings, AppError> {
    // `config --get` sai com erro quando a chave não existe.
    let get = |key: &'static str| async move {
        git.read(repo, &["config", "--get", key])
            .await
            .map(|o| o.stdout_str().trim().to_owned())
            .ok()
            .filter(|v| !v.is_empty())
    };
    let sign = get("commit.gpgsign")
        .await
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "yes" | "on" | "1"));
    let sign_format = get("gpg.format").await.unwrap_or_else(|| "openpgp".into());
    let has_signing_key = get("user.signingkey").await.is_some();
    let hook = git
        .read(repo, &["rev-parse", "--git-path", "hooks/pre-commit"])
        .await?
        .stdout_str();
    let hook = repo.join(hook.trim());
    Ok(CommitSettings {
        sign,
        sign_format,
        has_signing_key,
        pre_commit_hook: hook.is_file(),
    })
}

/// Mensagem do último commit, para preencher o amend.
pub async fn last_message(git: &GitCli, repo: &Path) -> Result<String, AppError> {
    Ok(git
        .read(repo, &["log", "-1", "--format=%B"])
        .await?
        .stdout_str()
        .trim_end()
        .to_owned())
}

pub async fn checkout(git: &GitCli, repo: &Path, branch: &str) -> Result<(), AppError> {
    git.write(repo, &["switch", arg(branch)?]).await.map(drop)
}

/// Cria uma branch local que segue a remota (`origin/x` → `x`) e muda para ela.
pub async fn checkout_remote(
    git: &GitCli,
    repo: &Path,
    remote_branch: &str,
) -> Result<(), AppError> {
    git.write(repo, &["switch", "--track", arg(remote_branch)?])
        .await
        .map(drop)
}

pub async fn checkout_detached(git: &GitCli, repo: &Path, rev: &str) -> Result<(), AppError> {
    git.write(repo, &["switch", "--detach", arg(rev)?])
        .await
        .map(drop)
}

pub async fn create_branch(
    git: &GitCli,
    repo: &Path,
    name: &str,
    start: &str,
    switch: bool,
) -> Result<(), AppError> {
    let args = if switch {
        vec!["switch", "-c", arg(name)?, arg(start)?]
    } else {
        vec!["branch", arg(name)?, arg(start)?]
    };
    git.write(repo, &args).await.map(drop)
}

pub async fn rename_branch(
    git: &GitCli,
    repo: &Path,
    old: &str,
    new: &str,
) -> Result<(), AppError> {
    git.write(repo, &["branch", "-m", arg(old)?, arg(new)?])
        .await
        .map(drop)
}

pub async fn delete_branch(
    git: &GitCli,
    repo: &Path,
    name: &str,
    force: bool,
) -> Result<(), AppError> {
    git.write(
        repo,
        &["branch", if force { "-D" } else { "-d" }, arg(name)?],
    )
    .await
    .map(drop)
}

pub async fn merge(git: &GitCli, repo: &Path, rev: &str) -> Result<(), AppError> {
    git.write(repo, &["merge", "--no-edit", arg(rev)?])
        .await
        .map(drop)
}

/// Merge de `source` em `target`, como ao arrastar uma branch sobre outra.
/// Troca para `target` antes, se preciso, mas só com a árvore de trabalho
/// limpa: levar alterações não commitadas para outra branch e misturá-las a
/// um merge é fácil de perder. `no_ff` sempre cria o commit de merge, então o
/// histórico mostra a branch saindo e voltando.
pub async fn merge_into(
    git: &GitCli,
    repo: &Path,
    target: &str,
    source: &str,
    no_ff: bool,
) -> Result<(), AppError> {
    let (target, source) = (arg(target)?, arg(source)?);
    if target == source {
        return Err(AppError::new(
            ErrorCode::GitFailed,
            "Não dá para fazer merge de uma branch nela mesma",
        ));
    }
    let st = crate::status::status(git, repo).await?;
    if st.branch.as_deref() != Some(target) {
        if st.files.iter().any(|f| {
            f.staged.is_some()
                || f.unstaged
                    .is_some_and(|k| k != crate::status::ChangeKind::Untracked)
        }) {
            return Err(AppError::new(
                ErrorCode::GitFailed,
                format!("Há alterações não commitadas; o merge precisa trocar para {target}"),
            )
            .with_action("Faça commit ou guarde as alterações (stash) e tente de novo"));
        }
        git.write(repo, &["switch", target]).await?;
    }
    let mut args = vec!["merge", "--no-edit"];
    if no_ff {
        args.push("--no-ff");
    }
    args.push(source);
    git.write(repo, &args).await.map(drop)
}

pub async fn rebase(git: &GitCli, repo: &Path, onto: &str) -> Result<(), AppError> {
    git.write(repo, &["rebase", arg(onto)?]).await.map(drop)
}

pub async fn cherry_pick(git: &GitCli, repo: &Path, rev: &str) -> Result<(), AppError> {
    git.write(repo, &["cherry-pick", arg(rev)?]).await.map(drop)
}

pub async fn revert(git: &GitCli, repo: &Path, rev: &str) -> Result<(), AppError> {
    git.write(repo, &["revert", "--no-edit", arg(rev)?])
        .await
        .map(drop)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

pub async fn reset(git: &GitCli, repo: &Path, rev: &str, mode: ResetMode) -> Result<(), AppError> {
    let flag = match mode {
        ResetMode::Soft => "--soft",
        ResetMode::Mixed => "--mixed",
        ResetMode::Hard => "--hard",
    };
    git.write(repo, &["reset", "-q", flag, arg(rev)?])
        .await
        .map(drop)
}

/// Continua ou aborta a operação em andamento.
pub async fn resolve_pending(
    git: &GitCli,
    repo: &Path,
    op: PendingOp,
    abort: bool,
) -> Result<(), AppError> {
    let cmd = match op {
        PendingOp::Merge => "merge",
        PendingOp::Rebase => "rebase",
        PendingOp::CherryPick => "cherry-pick",
        PendingOp::Revert => "revert",
        PendingOp::Bisect => {
            return git.write(repo, &["bisect", "reset"]).await.map(drop);
        }
    };
    let action = if abort { "--abort" } else { "--continue" };
    git.write(repo, &[cmd, action]).await.map(drop)
}

/// Caminho de um arquivo da árvore de trabalho, sem sair do repositório
/// (nada de absolutos, `..` ou links simbólicos para fora).
fn worktree_path(repo: &Path, rel: &str) -> Result<std::path::PathBuf, AppError> {
    let invalid = || AppError::new(ErrorCode::Internal, format!("caminho inválido: {rel:?}"));
    let p = Path::new(rel);
    if rel.is_empty()
        || p.is_absolute()
        || p.components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(invalid());
    }
    let root = repo.canonicalize().map_err(AppError::from)?;
    let full = root.join(p);
    let real = full.canonicalize().map_err(AppError::from)?;
    if !real.starts_with(&root) {
        return Err(invalid());
    }
    Ok(full)
}

/// Limite para abrir um arquivo no editor de conflitos.
const CONFLICT_FILE_LIMIT: u64 = 4 * 1024 * 1024;

/// Conteúdo atual (com os marcadores de conflito) de um arquivo da árvore.
pub fn read_conflicted(repo: &Path, rel: &str) -> Result<String, AppError> {
    let path = worktree_path(repo, rel)?;
    let len = std::fs::metadata(&path).map_err(AppError::from)?.len();
    if len > CONFLICT_FILE_LIMIT {
        return Err(AppError::new(
            ErrorCode::GitFailed,
            "Arquivo grande demais para o editor de conflitos",
        )
        .with_action("Resolva no seu editor e marque como resolvido"));
    }
    let bytes = std::fs::read(&path).map_err(AppError::from)?;
    String::from_utf8(bytes).map_err(|_| {
        AppError::new(
            ErrorCode::GitFailed,
            "Arquivo binário ou com codificação não UTF-8",
        )
        .with_action("Resolva no seu editor e marque como resolvido")
    })
}

/// Grava a versão resolvida e marca o arquivo como resolvido (`git add`).
pub async fn write_resolution(
    git: &GitCli,
    repo: &Path,
    rel: &str,
    content: &str,
) -> Result<(), AppError> {
    let path = worktree_path(repo, rel)?;
    std::fs::write(&path, content).map_err(AppError::from)?;
    git.write(repo, &["add", "--", rel]).await.map(drop)
}

pub async fn stash_push(
    git: &GitCli,
    repo: &Path,
    message: &str,
    include_untracked: bool,
) -> Result<(), AppError> {
    let mut args = vec!["stash", "push"];
    if include_untracked {
        args.push("--include-untracked");
    }
    if !message.trim().is_empty() {
        args.extend(["-m", message]);
    }
    git.write(repo, &args).await.map(drop)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum StashAction {
    Apply,
    Pop,
    Drop,
}

pub async fn stash_action(
    git: &GitCli,
    repo: &Path,
    index: u32,
    action: StashAction,
) -> Result<(), AppError> {
    let name = format!("stash@{{{index}}}");
    let verb = match action {
        StashAction::Apply => "apply",
        StashAction::Pop => "pop",
        StashAction::Drop => "drop",
    };
    git.write(repo, &["stash", verb, &name]).await.map(drop)
}

pub async fn create_tag(
    git: &GitCli,
    repo: &Path,
    name: &str,
    rev: &str,
    message: &str,
) -> Result<(), AppError> {
    if message.trim().is_empty() {
        git.write(repo, &["tag", arg(name)?, arg(rev)?])
            .await
            .map(drop)
    } else {
        git.write(repo, &["tag", "-a", arg(name)?, "-m", message, arg(rev)?])
            .await
            .map(drop)
    }
}

pub async fn delete_tag(git: &GitCli, repo: &Path, name: &str) -> Result<(), AppError> {
    git.write(repo, &["tag", "-d", arg(name)?]).await.map(drop)
}

/// Acrescenta um padrão ao `.gitignore` da raiz.
pub async fn ignore(repo: &Path, pattern: &str) -> Result<(), AppError> {
    let path = repo.join(".gitignore");
    let mut content = std::fs::read_to_string(&path).unwrap_or_default();
    if content.lines().any(|l| l == pattern) {
        return Ok(());
    }
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str(pattern);
    content.push('\n');
    std::fs::write(path, content).map_err(AppError::from)
}

// --- Rede: rodam como job, com progresso. ---

pub async fn fetch(git: &GitCli, repo: &Path, ctx: &JobContext) -> Result<(), AppError> {
    git.run_job(repo, &["fetch", "--all", "--prune", "--progress"], ctx)
        .await
        .map(drop)
}

/// Baixa o pull request `number` do remoto para a branch local `pr-<n>`
/// (funciona também para PRs de forks). Devolve o nome da branch.
pub async fn fetch_pull(
    git: &GitCli,
    repo: &Path,
    remote: &str,
    number: u32,
    ctx: &JobContext,
) -> Result<String, AppError> {
    let branch = format!("pr-{number}");
    let refspec = format!("+refs/pull/{number}/head:refs/heads/{branch}");
    git.run_job(repo, &["fetch", "--progress", arg(remote)?, &refspec], ctx)
        .await?;
    Ok(branch)
}

pub async fn pull(git: &GitCli, repo: &Path, ctx: &JobContext) -> Result<(), AppError> {
    git.run_job(repo, &["pull", "--progress"], ctx)
        .await
        .map(drop)
}

/// Envia a branch atual. Sem upstream, publica em `remote` e passa a segui-lo.
pub async fn push(
    git: &GitCli,
    repo: &Path,
    branch: &str,
    set_upstream_remote: Option<&str>,
    force_with_lease: bool,
    ctx: &JobContext,
) -> Result<(), AppError> {
    let mut args = vec!["push", "--progress"];
    if force_with_lease {
        args.push("--force-with-lease");
    }
    if let Some(remote) = set_upstream_remote {
        args.extend(["-u", arg(remote)?, arg(branch)?]);
    }
    git.run_job(repo, &args, ctx).await.map(drop)
}

pub async fn push_tag(
    git: &GitCli,
    repo: &Path,
    remote: &str,
    tag: &str,
    ctx: &JobContext,
) -> Result<(), AppError> {
    let refspec = format!("refs/tags/{}", arg(tag)?);
    git.run_job(repo, &["push", "--progress", arg(remote)?, &refspec], ctx)
        .await
        .map(drop)
}

pub async fn delete_remote_branch(
    git: &GitCli,
    repo: &Path,
    remote_branch: &str,
    ctx: &JobContext,
) -> Result<(), AppError> {
    let (remote, branch) = arg(remote_branch)?
        .split_once('/')
        .ok_or_else(|| AppError::new(ErrorCode::Internal, "branch remota sem nome do remoto"))?;
    git.run_job(
        repo,
        &["push", "--progress", remote, "--delete", arg(branch)?],
        ctx,
    )
    .await
    .map(drop)
}

/// Opções do clone.
#[derive(Debug, Clone, Copy, Default)]
pub struct CloneOptions {
    /// Clona também os submódulos (`--recurse-submodules`).
    pub submodules: bool,
    /// Só o último commit (`--depth 1`).
    pub shallow: bool,
}

pub async fn clone(
    git: &GitCli,
    url: &str,
    dest: &Path,
    opts: CloneOptions,
    ctx: &JobContext,
) -> Result<(), AppError> {
    let parent = dest
        .parent()
        .ok_or_else(|| AppError::new(ErrorCode::Io, "destino inválido"))?;
    std::fs::create_dir_all(parent)?;
    let dest = dest.to_string_lossy();
    let mut args = vec!["clone", "--progress"];
    if opts.submodules {
        args.push("--recurse-submodules");
    }
    if opts.shallow {
        args.extend(["--depth", "1"]);
    }
    args.extend(["--", arg(url)?, &dest]);
    git.run_job(parent, &args, ctx).await.map(drop)
}

pub async fn init(git: &GitCli, path: &Path) -> Result<(), AppError> {
    std::fs::create_dir_all(path)?;
    git.write(path, &["init", "-q"]).await.map(drop)
}

pub async fn remotes(git: &GitCli, repo: &Path) -> Result<Vec<String>, AppError> {
    Ok(git
        .read(repo, &["remote"])
        .await?
        .stdout_str()
        .lines()
        .map(str::to_owned)
        .collect())
}

/// Remotos com suas URLs de fetch, na ordem da configuração.
pub async fn remote_urls(git: &GitCli, repo: &Path) -> Result<Vec<(String, String)>, AppError> {
    let out = git
        .run(
            repo,
            &["config", "--get-regexp", r"^remote\..*\.url$"],
            RunOpts {
                // 1 = nenhum remoto.
                ok_codes: &[1],
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(out
        .stdout_str()
        .lines()
        .filter_map(|l| {
            let (key, url) = l.split_once(' ')?;
            let name = key.strip_prefix("remote.")?.strip_suffix(".url")?;
            Some((name.to_owned(), url.to_owned()))
        })
        .collect())
}

#[cfg(test)]
mod tests;
