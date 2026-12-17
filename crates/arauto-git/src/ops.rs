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
pub(crate) fn arg(value: &str) -> Result<&str, AppError> {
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

/// Autor e chave de assinatura de um perfil, só para este commit: nada é
/// gravado na config do repositório.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, TS)]
#[ts(export)]
pub struct CommitIdentity {
    pub name: String,
    pub email: String,
    /// `openpgp`, `ssh` ou `x509`; ausente segue a config.
    #[ts(optional)]
    pub sign_format: Option<String>,
    #[ts(optional)]
    pub signing_key: Option<String>,
}

impl CommitIdentity {
    fn checked(&self) -> Result<(), AppError> {
        let bad = |v: &str| v.contains(['\n', '\r', '\0']) || v.trim() != v;
        let fields = [
            Some(&self.name),
            Some(&self.email),
            self.signing_key.as_ref(),
        ];
        if self.name.is_empty()
            || self.email.is_empty()
            || fields.into_iter().flatten().any(|v| bad(v))
            || self
                .sign_format
                .as_deref()
                .is_some_and(|f| !matches!(f, "openpgp" | "ssh" | "x509"))
        {
            return Err(AppError::new(
                ErrorCode::Internal,
                "Autor ou chave do perfil inválidos",
            ));
        }
        Ok(())
    }
}

/// `sign`: `Some(true)` assina (`-S`), `Some(false)` não assina mesmo com
/// `commit.gpgsign`, `None` segue a configuração. `verify`: rodar os hooks.
pub async fn commit(
    git: &GitCli,
    repo: &Path,
    message: &str,
    amend: bool,
    sign: Option<bool>,
    verify: bool,
    identity: Option<&CommitIdentity>,
) -> Result<(), AppError> {
    if message.trim().is_empty() {
        return Err(AppError::new(
            ErrorCode::GitFailed,
            "A mensagem do commit está vazia",
        ));
    }
    let mut config: Vec<String> = Vec::new();
    let mut env: Vec<(&str, &str)> = Vec::new();
    if let Some(id) = identity {
        id.checked()?;
        for k in ["GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME"] {
            env.push((k, &id.name));
        }
        for k in ["GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"] {
            env.push((k, &id.email));
        }
        if let Some(f) = &id.sign_format {
            config.push(format!("gpg.format={f}"));
        }
        if let Some(k) = id.signing_key.as_deref().filter(|k| !k.is_empty()) {
            config.push(format!("user.signingkey={k}"));
        }
    }
    let mut args: Vec<&str> = Vec::new();
    for c in &config {
        args.extend(["-c", c]);
    }
    args.extend(["commit", "-F", "-"]);
    if amend {
        args.push("--amend");
    }
    if !verify {
        args.push("--no-verify");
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
            env: &env,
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
    let branch = arg(branch)?;
    // Branch aberta em outra worktree: mensagem com o caminho, não a do git.
    crate::worktree::ensure_branch_free(git, repo, branch).await?;
    git.write(repo, &["switch", branch]).await.map(drop)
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

/// Resultado de [`merge_preview`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct MergePreview {
    /// O merge entra sem conflito. Sempre `false` quando `unknown`.
    pub clean: bool,
    /// Arquivos que vão conflitar, sem repetição, na ordem do git. Vazio
    /// quando `clean` ou `unknown`.
    pub conflicts: Vec<String>,
    /// Git anterior ao 2.38: não dá para prever. A interface não avisa nada.
    pub unknown: bool,
}

/// Primeira versão do git com `merge-tree --write-tree`.
const MERGE_TREE_WRITE_TREE: crate::GitVersion = crate::GitVersion {
    major: 2,
    minor: 38,
    patch: 0,
};

/// Prevê o merge de `theirs` em `ours` sem tocar na árvore de trabalho nem no
/// índice (`git merge-tree --write-tree`). Só podem nascer objetos soltos.
/// Antes do git 2.38 não dá para prever: devolve `unknown`.
pub async fn merge_preview(
    git: &GitCli,
    repo: &Path,
    ours: &str,
    theirs: &str,
) -> Result<MergePreview, AppError> {
    let (ours, theirs) = (arg(ours)?, arg(theirs)?);
    if git.version() < MERGE_TREE_WRITE_TREE {
        return Ok(MergePreview {
            unknown: true,
            ..MergePreview::default()
        });
    }
    // `merge-tree` também sai com 1 para ref inexistente: resolve antes, e
    // usa os mesmos commits na previsão.
    let mut ids = Vec::with_capacity(2);
    for rev in [ours, theirs] {
        let spec = format!("{rev}^{{commit}}");
        let out = git
            .read(repo, &["rev-parse", "--verify", "--quiet", &spec])
            .await
            .map_err(|_| {
                AppError::new(
                    ErrorCode::GitFailed,
                    format!("Revisão não encontrada: {rev}"),
                )
            })?;
        ids.push(out.stdout_str().trim().to_owned());
    }
    let out = git
        .run(
            repo,
            &[
                "merge-tree",
                "--write-tree",
                "--name-only",
                "--no-messages",
                "-z",
                &ids[0],
                &ids[1],
            ],
            RunOpts {
                ok_codes: &[1],
                read_only: true,
                ..RunOpts::default()
            },
        )
        .await?;
    // `<árvore>\0` e, em conflito, cada arquivo terminado em `\0`.
    let text = String::from_utf8_lossy(&out.stdout);
    let mut conflicts: Vec<String> = Vec::new();
    for name in text.split('\0').skip(1).filter(|n| !n.is_empty()) {
        if !conflicts.iter().any(|c| c == name) {
            conflicts.push(name.to_owned());
        }
    }
    Ok(MergePreview {
        clean: conflicts.is_empty(),
        conflicts,
        unknown: false,
    })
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

/// O que fazer com um commit no rebase interativo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RebaseAction {
    /// Aplica como está.
    Pick,
    /// Aplica com outra mensagem.
    Reword,
    /// Junta ao commit de cima, somando as mensagens.
    Squash,
    /// Junta ao commit de cima, ficando só a mensagem dele.
    Fixup,
    /// Para depois de aplicar, para editar arquivos.
    Edit,
    /// Descarta o commit.
    Drop,
}

/// Commit que entra no rebase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PlanCommit {
    pub sha: String,
    pub summary: String,
    pub author: String,
}

/// Passo pedido pela tela, na ordem final.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, TS)]
#[ts(export)]
pub struct RebaseStep {
    pub sha: String,
    pub action: RebaseAction,
    /// Mensagem nova, para `reword`.
    #[ts(optional)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Commits de `HEAD` que não estão em `onto`, do mais antigo ao mais novo
/// (merges ficam de fora, como no rebase comum).
pub async fn rebase_plan(
    git: &GitCli,
    repo: &Path,
    onto: &str,
) -> Result<Vec<PlanCommit>, AppError> {
    let range = format!("{}..HEAD", arg(onto)?);
    let out = git
        .read(
            repo,
            &[
                "log",
                "--reverse",
                "--no-merges",
                "--format=%H%x1f%s%x1f%an",
                &range,
            ],
        )
        .await?
        .stdout_str();
    Ok(out
        .lines()
        .filter_map(|l| {
            let mut parts = l.split('\x1f');
            Some(PlanCommit {
                sha: parts.next()?.to_owned(),
                summary: parts.next().unwrap_or_default().to_owned(),
                author: parts.next().unwrap_or_default().to_owned(),
            })
        })
        .collect())
}

/// Rebase interativo sem editor: a lista de passos vem pronta da tela.
/// Para em `edit` e em conflitos, como o git; aí a pessoa continua ou aborta.
pub async fn rebase_interactive(
    git: &GitCli,
    repo: &Path,
    onto: &str,
    steps: &[RebaseStep],
) -> Result<(), AppError> {
    let invalid = |msg: &str| AppError::new(ErrorCode::GitFailed, msg.to_owned());
    // Os passos têm que ser exatamente os commits do plano, cada um uma vez.
    let plan = rebase_plan(git, repo, onto).await?;
    let mut expected: Vec<&str> = plan.iter().map(|c| c.sha.as_str()).collect();
    let mut got: Vec<&str> = steps.iter().map(|s| s.sha.as_str()).collect();
    expected.sort_unstable();
    got.sort_unstable();
    if plan.is_empty() || expected != got {
        return Err(invalid("A lista de commits mudou desde que a tela abriu")
            .with_action("Abra o rebase interativo de novo"));
    }
    let first = steps.iter().find(|s| s.action != RebaseAction::Drop);
    if first.is_some_and(|s| matches!(s.action, RebaseAction::Squash | RebaseAction::Fixup)) {
        return Err(invalid(
            "O primeiro commit não tem um commit acima para se juntar",
        ));
    }

    let git_dir = crate::refs::git_dir(git, repo).await?;
    let dir = git_dir.join("arauto-rebase");
    let quoted = |p: &Path| -> Result<String, AppError> {
        // O caminho entra numa linha `exec` do todo, rodada pelo shell: aspas
        // fechariam o texto e quebras de linha criariam comandos novos.
        let s = p
            .to_str()
            .ok_or_else(|| {
                invalid("O caminho do repositório não é UTF-8; use o rebase pelo terminal")
            })?
            .replace('\\', "/");
        if s.contains('\'') || s.chars().any(char::is_control) {
            return Err(invalid(
                "O caminho do repositório tem aspas ou quebras de linha; use o rebase pelo terminal",
            ));
        }
        Ok(format!("'{s}'"))
    };
    // Recusa antes de criar qualquer arquivo.
    quoted(&dir)?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(AppError::from)?;

    let mut todo = String::new();
    for (i, step) in steps.iter().enumerate() {
        let sha = arg(&step.sha)?;
        if !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid("Commit inválido no plano"));
        }
        match step.action {
            RebaseAction::Pick => todo.push_str(&format!("pick {sha}\n")),
            RebaseAction::Squash => todo.push_str(&format!("squash {sha}\n")),
            RebaseAction::Fixup => todo.push_str(&format!("fixup {sha}\n")),
            RebaseAction::Edit => todo.push_str(&format!("edit {sha}\n")),
            RebaseAction::Drop => todo.push_str(&format!("drop {sha}\n")),
            RebaseAction::Reword => {
                let msg = step
                    .message
                    .as_deref()
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .ok_or_else(|| invalid("Mensagem nova vazia"))?;
                let file = dir.join(format!("msg-{i}"));
                std::fs::write(&file, format!("{msg}\n")).map_err(AppError::from)?;
                todo.push_str(&format!("pick {sha}\n"));
                todo.push_str(&format!(
                    "exec git commit --amend --allow-empty -F {}\n",
                    quoted(&file)?
                ));
            }
        }
    }
    let todo_file = dir.join("todo");
    std::fs::write(&todo_file, todo).map_err(AppError::from)?;
    let sequence_editor = format!("cp {}", quoted(&todo_file)?);

    let result = git
        .run(
            repo,
            &["rebase", "-i", "--no-autosquash", arg(onto)?],
            RunOpts {
                env: &[
                    ("GIT_SEQUENCE_EDITOR", sequence_editor.as_str()),
                    ("GIT_EDITOR", "true"),
                ],
                ..Default::default()
            },
        )
        .await;
    // Em pausa (edit, conflito) o git ainda pode precisar das mensagens.
    if crate::refs::pending_op(&git_dir).is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result.map(drop)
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

/// Arquivos em conflito agora, segundo o git.
async fn conflicted_paths(git: &GitCli, repo: &Path) -> Result<Vec<String>, AppError> {
    let out = git
        .read(
            repo,
            &[
                "diff",
                "--name-only",
                "--diff-filter=U",
                "-z",
                "--no-ext-diff",
            ],
        )
        .await?;
    Ok(out
        .stdout
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect())
}

/// Caminho real de um arquivo em conflito. Só aceita o que o git lista como
/// conflito agora, nunca dentro de `.git`, sem links simbólicos e sem sair do
/// repositório: a tela não pode ler nem gravar outro arquivo (um hook, por
/// exemplo) por este caminho.
async fn conflicted_file(
    git: &GitCli,
    repo: &Path,
    rel: &str,
) -> Result<std::path::PathBuf, AppError> {
    let invalid = || AppError::new(ErrorCode::Internal, format!("caminho inválido: {rel:?}"));
    let p = Path::new(rel);
    if rel.is_empty()
        || p.is_absolute()
        || p.components().any(|c| match c {
            std::path::Component::Normal(n) => n.eq_ignore_ascii_case(".git"),
            _ => true,
        })
    {
        return Err(invalid());
    }
    if !conflicted_paths(git, repo).await?.iter().any(|c| c == rel) {
        return Err(
            AppError::new(ErrorCode::GitFailed, format!("{rel} não está em conflito"))
                .with_action("Atualize a lista de alterações"),
        );
    }
    let root = repo.canonicalize().map_err(AppError::from)?;
    let full = root.join(p);
    let meta = std::fs::symlink_metadata(&full).map_err(AppError::from)?;
    if !meta.is_file() {
        return Err(invalid());
    }
    let real = full.canonicalize().map_err(AppError::from)?;
    let git_dir = crate::refs::git_dir(git, repo)
        .await?
        .canonicalize()
        .map_err(AppError::from)?;
    if !real.starts_with(&root) || real.starts_with(&git_dir) {
        return Err(invalid());
    }
    Ok(real)
}

/// Limite para abrir um arquivo no editor de conflitos.
const CONFLICT_FILE_LIMIT: u64 = 4 * 1024 * 1024;

/// Conteúdo atual (com os marcadores de conflito) de um arquivo em conflito.
pub async fn read_conflicted(git: &GitCli, repo: &Path, rel: &str) -> Result<String, AppError> {
    let path = conflicted_file(git, repo, rel).await?;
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
    let path = conflicted_file(git, repo, rel).await?;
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

/// `prune`: apaga as branches remotas que sumiram do servidor.
pub async fn fetch(
    git: &GitCli,
    repo: &Path,
    prune: bool,
    ctx: &JobContext,
) -> Result<(), AppError> {
    let prune = if prune { "--prune" } else { "--no-prune" };
    git.run_job(repo, &["fetch", "--all", prune, "--progress"], ctx)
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
#[derive(Debug, Clone, Default)]
pub struct CloneOptions {
    /// Clona também os submódulos (`--recurse-submodules`).
    pub submodules: bool,
    /// Só o último commit (`--depth 1`).
    pub shallow: bool,
    /// Branch a deixar ativa (`--branch`); sem ela, a padrão do remoto.
    pub branch: Option<String>,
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
    // Se a pasta não existia, um clone cancelado ou com erro não a deixa pela metade.
    let existed = dest.exists();
    let target = dest.to_string_lossy();
    let mut args = vec!["clone", "--progress"];
    if opts.submodules {
        args.push("--recurse-submodules");
    }
    if opts.shallow {
        args.extend(["--depth", "1"]);
    }
    if let Some(branch) = opts.branch.as_deref() {
        args.extend(["--branch", arg(branch)?]);
    }
    args.extend(["--", arg(url)?, &target]);
    let result = git.run_job(parent, &args, ctx).await.map(drop);
    if result.is_err() && !existed && dest.exists() {
        let _ = std::fs::remove_dir_all(dest);
    }
    result
}

/// `branch`: nome da branch inicial; sem ele vale o `init.defaultBranch` do git.
pub async fn init(git: &GitCli, path: &Path, branch: Option<&str>) -> Result<(), AppError> {
    std::fs::create_dir_all(path)?;
    let mut args = vec!["init", "-q"];
    if let Some(b) = branch.map(str::trim).filter(|b| !b.is_empty()) {
        git.read(
            path.parent().unwrap_or(path),
            &["check-ref-format", "--branch", arg(b)?],
        )
        .await
        .map_err(|_| AppError::new(ErrorCode::Internal, format!("nome de branch inválido: {b}")))?;
        args.extend(["-b", b]);
    }
    git.write(path, &args).await.map(drop)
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
