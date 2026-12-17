//! Runner do `git` do sistema.
//!
//! Ambiente fixo em toda execução: `LC_ALL=C` para a saída ser parseável,
//! nenhum prompt no terminal (o helper de askpass que leva o pedido para a
//! interface chega junto com push/pull na F2) e, em leituras,
//! `GIT_OPTIONAL_LOCKS=0` para não disputar o index com o usuário.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use arauto_core::{AppError, ErrorCode, JobContext};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use crate::version::{GitVersion, MIN_GIT_VERSION};

#[derive(Debug, Clone)]
pub struct GitOutput {
    pub stdout: Vec<u8>,
    pub stderr: String,
}

impl GitOutput {
    pub fn stdout_str(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Opções de [`GitCli::run`].
#[derive(Debug, Default, Clone, Copy)]
pub struct RunOpts<'a> {
    pub stdin: Option<&'a [u8]>,
    pub env: &'a [(&'a str, &'a str)],
    /// Códigos de saída tratados como sucesso, além do 0.
    pub ok_codes: &'a [i32],
    pub read_only: bool,
    /// Só vale com `read_only`: deixa o git verificar assinaturas (`%G?`). Os
    /// programas de assinatura da configuração do usuário (sistema e global)
    /// continuam valendo; os que vierem do repositório são trocados pelos
    /// padrões do git.
    pub verify_signatures: bool,
}

#[derive(Debug, Clone)]
pub struct GitCli {
    program: PathBuf,
    version: GitVersion,
    /// Ajudante de credencial do app, usado só nos comandos de rede. Vai
    /// depois dos ajudantes que o usuário já configurou: eles têm prioridade.
    credential_helper: Option<String>,
}

impl GitCli {
    /// Procura o `git` no PATH e exige a versão mínima.
    pub async fn discover() -> Result<Self, AppError> {
        Self::with_program("git").await
    }

    pub async fn with_program(program: impl Into<PathBuf>) -> Result<Self, AppError> {
        let program = program.into();
        let out = base_command(&program)
            .arg("--version")
            .output()
            .await
            .map_err(|e| {
                AppError::new(ErrorCode::GitNotFound, format!("Git não encontrado: {e}"))
                    .with_action("Instale o Git 2.34 ou mais recente e reinicie o Arauto")
            })?;
        let text = String::from_utf8_lossy(&out.stdout);
        let version = GitVersion::parse(&text).ok_or_else(|| {
            AppError::new(
                ErrorCode::GitNotFound,
                format!("Saída inesperada de git --version: {text}"),
            )
        })?;
        if version < MIN_GIT_VERSION {
            return Err(AppError::new(
                ErrorCode::GitTooOld,
                format!("Git {version} encontrado; o Arauto precisa do {MIN_GIT_VERSION} ou mais recente"),
            )
            .with_action("Atualize o Git e reinicie o Arauto"));
        }
        Ok(Self {
            program,
            version,
            credential_helper: None,
        })
    }

    pub fn version(&self) -> GitVersion {
        self.version
    }

    /// Caminho completo do executável, procurado no PATH quando o programa
    /// foi dado só pelo nome.
    pub fn program_path(&self) -> PathBuf {
        if self.program.components().count() > 1 {
            return self.program.clone();
        }
        let exts: &[&str] = if cfg!(windows) {
            &["exe", "cmd"]
        } else {
            &[""]
        };
        std::env::var_os("PATH")
            .into_iter()
            .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .flat_map(|dir| {
                exts.iter()
                    .map(move |ext| dir.join(&self.program).with_extension(ext))
            })
            .find(|candidate| candidate.is_file())
            .unwrap_or_else(|| self.program.clone())
    }

    /// Valor de `credential.helper` acrescentado aos comandos de rede
    /// (ex.: `!'/caminho/arauto' --git-credential`).
    pub fn with_credential_helper(mut self, helper: Option<String>) -> Self {
        self.credential_helper = helper;
        self
    }

    /// Comando de leitura: não pega locks opcionais.
    pub async fn read(&self, cwd: &Path, args: &[&str]) -> Result<GitOutput, AppError> {
        let mut cmd = self.command(cwd, args);
        read_only_env(&self.program, cwd, false, &mut cmd).await?;
        run_collect(cmd, args).await
    }

    /// Comando de escrita sem progresso.
    pub async fn write(&self, cwd: &Path, args: &[&str]) -> Result<GitOutput, AppError> {
        run_collect(self.command(cwd, args), args).await
    }

    /// Comando com entrada no stdin, variáveis extras e códigos de saída aceitos
    /// além do 0 (ex.: `diff --no-index` sai com 1 quando há diferença).
    pub async fn run(
        &self,
        cwd: &Path,
        args: &[&str],
        opts: RunOpts<'_>,
    ) -> Result<GitOutput, AppError> {
        let mut cmd = self.command(cwd, args);
        for (k, v) in opts.env {
            cmd.env(k, v);
        }
        if opts.read_only {
            read_only_env(&self.program, cwd, opts.verify_signatures, &mut cmd).await?;
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        if opts.stdin.is_some() {
            cmd.stdin(Stdio::piped());
        }
        let mut child = cmd.spawn().map_err(AppError::from)?;
        if let Some(input) = opts.stdin {
            use tokio::io::AsyncWriteExt;
            let mut stdin = child.stdin.take().expect("stdin piped");
            stdin.write_all(input).await?;
            drop(stdin);
        }
        let out = child.wait_with_output().await?;
        let output = GitOutput {
            stdout: out.stdout,
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        };
        match out.status.code() {
            Some(code) if opts.ok_codes.contains(&code) => Ok(output),
            _ => finish(out.status, output, args),
        }
    }

    /// Comando longo (clone, fetch, push…): cada linha de progresso do stderr
    /// vira evento do job; se o job for cancelado, o processo é encerrado.
    pub async fn run_job(
        &self,
        cwd: &Path,
        args: &[&str],
        ctx: &JobContext,
    ) -> Result<GitOutput, AppError> {
        let mut cmd = self.command(cwd, args);
        let net = arauto_core::net::net();
        let mut overrides = Vec::new();
        if let Some(helper) = &self.credential_helper {
            // Configuração de linha de comando é acrescentada à lista de
            // ajudantes, não a substitui.
            overrides.push(("credential.helper".to_owned(), helper.clone()));
        }
        // Proxy, certificados e tempo limite das configurações do app.
        overrides.extend(net.git_overrides());
        cmd.env("GIT_CONFIG_COUNT", overrides.len().to_string());
        for (i, (k, v)) in overrides.iter().enumerate() {
            cmd.env(format!("GIT_CONFIG_KEY_{i}"), k)
                .env(format!("GIT_CONFIG_VALUE_{i}"), v);
        }
        for (k, v) in net.git_env() {
            match v {
                Some(v) => cmd.env(k, v),
                None => cmd.env_remove(k),
            };
        }
        cmd.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd.spawn().map_err(AppError::from)?;
        let stdout = child.stdout.take().expect("stdout piped");
        let stderr = child.stderr.take().expect("stderr piped");

        let progress_ctx = ctx.clone();
        let stderr_task = tokio::spawn(read_progress(stderr, move |line| {
            progress_ctx.progress(line.to_owned(), parse_percent(line));
        }));
        let stdout_task = tokio::spawn(read_all(stdout));

        let status = tokio::select! {
            s = child.wait() => s.map_err(AppError::from)?,
            _ = ctx.cancel.cancelled() => {
                let _ = child.kill().await;
                return Err(AppError::cancelled());
            }
        };
        let stdout = stdout_task.await.map_err(join_err)??;
        let stderr = stderr_task.await.map_err(join_err)??;
        finish(status, GitOutput { stdout, stderr }, args)
    }

    fn command(&self, cwd: &Path, args: &[&str]) -> Command {
        let mut cmd = base_command(&self.program);
        cmd.current_dir(cwd).args(args);
        cmd
    }
}

/// Leituras rodam sozinhas (ao abrir o repositório e a cada mudança de arquivo),
/// sem o usuário pedir. Por isso não podem executar programas definidos na
/// configuração do próprio repositório (que pode vir de origem não confiável):
/// fsmonitor, verificação de assinatura e filtros clean/smudge/process.
/// `GIT_CONFIG_*` tem prioridade sobre a configuração do repositório.
///
/// Os filtros têm nomes livres, então são listados em todos os escopos (ler a
/// configuração não executa nada) e neutralizados um a um, exceto os que vêm
/// da configuração do sistema ou global do usuário (como o do Git LFS). Assim
/// `config.worktree`, includes e qualquer outro escopo do repositório também
/// são cobertos. Se a listagem falhar, a leitura falha em vez de rodar sem
/// proteção.
///
/// Com `verify_signatures` (só ao abrir o detalhe de um commit assinado), o
/// git precisa rodar o programa de assinatura. Os programas da configuração do
/// sistema e global são os do usuário e continuam valendo; os do escopo do
/// repositório são trocados pelo valor do usuário ou pelo padrão do git, então
/// nada que o repositório nomeie chega a rodar. `log.showSignature` segue
/// desligado para o git não imprimir a verificação antes do formato pedido.
async fn read_only_env(
    program: &Path,
    cwd: &Path,
    verify_signatures: bool,
    cmd: &mut Command,
) -> Result<(), AppError> {
    let mut overrides: Vec<(String, String)> = [
        ("core.fsmonitor", "false"),
        ("log.showSignature", "false"),
        // Resumos de submódulo rodam git dentro deles.
        ("status.submoduleSummary", "false"),
        ("diff.submodule", "short"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    if verify_signatures {
        overrides.extend(repo_gpg_program_overrides(
            &signing_program_listing(program, cwd).await?,
        ));
    } else {
        overrides.extend(
            ["gpg.program", "gpg.ssh.program", "gpg.x509.program"]
                .into_iter()
                .map(|k| (k.to_owned(), "false".to_owned())),
        );
    }
    let out = base_command(program)
        .current_dir(cwd)
        .args([
            "config",
            "--includes",
            "--show-scope",
            "--name-only",
            "--get-regexp",
            r"^filter\..*\.(clean|smudge|process|required)$",
        ])
        .output()
        .await
        .map_err(AppError::from)?;
    // 1 = nenhuma chave encontrada.
    if !out.status.success() && out.status.code() != Some(1) {
        return Err(AppError::new(
            ErrorCode::GitFailed,
            format!(
                "Não foi possível ler a configuração do repositório: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    overrides.extend(repo_filter_overrides(&String::from_utf8_lossy(&out.stdout)));
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_CONFIG_COUNT", overrides.len().to_string());
    for (i, (k, v)) in overrides.iter().enumerate() {
        cmd.env(format!("GIT_CONFIG_KEY_{i}"), k)
            .env(format!("GIT_CONFIG_VALUE_{i}"), v);
    }
    Ok(())
}

/// De linhas `escopo\tchave`, as chaves de filtro que não vêm do sistema nem da
/// configuração global, com o valor que as desliga.
fn repo_filter_overrides(listing: &str) -> Vec<(String, String)> {
    listing
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(scope, _)| !matches!(*scope, "system" | "global"))
        .map(|(_, key)| {
            let value = if key.ends_with(".required") {
                "false"
            } else {
                ""
            };
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

/// Programas de assinatura em todos os escopos, como linhas `escopo\tchave valor`.
/// Ler a configuração não executa nada.
async fn signing_program_listing(program: &Path, cwd: &Path) -> Result<String, AppError> {
    let out = base_command(program)
        .current_dir(cwd)
        .args([
            "config",
            "--includes",
            "--show-scope",
            "--get-regexp",
            r"^gpg\.(openpgp\.|ssh\.|x509\.)?program$",
        ])
        .output()
        .await
        .map_err(AppError::from)?;
    // 1 = nenhuma chave encontrada.
    if !out.status.success() && out.status.code() != Some(1) {
        return Err(AppError::new(
            ErrorCode::GitFailed,
            format!(
                "Não foi possível ler a configuração do repositório: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Dos programas de assinatura definidos fora do sistema e do global, o valor
/// que vale no lugar: o do sistema ou global, ou o padrão do git.
fn repo_gpg_program_overrides(listing: &str) -> Vec<(String, String)> {
    let mut from_repo: Vec<&str> = Vec::new();
    let mut trusted: HashMap<&str, &str> = HashMap::new();
    for line in listing.lines() {
        let Some((scope, rest)) = line.split_once('\t') else {
            continue;
        };
        let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
        if matches!(scope, "system" | "global") {
            trusted.insert(key, value.trim());
        } else if !from_repo.contains(&key) {
            from_repo.push(key);
        }
    }
    from_repo
        .into_iter()
        .map(|key| {
            let value = trusted
                .get(key)
                .or_else(|| {
                    // `gpg.openpgp.program` herda de `gpg.program`.
                    (key == "gpg.openpgp.program")
                        .then(|| trusted.get("gpg.program"))
                        .flatten()
                })
                .copied()
                .unwrap_or(match key {
                    "gpg.ssh.program" => "ssh-keygen",
                    "gpg.x509.program" => "gpgsm",
                    _ => "gpg",
                });
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

fn base_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        // Nenhum editor interativo: continuar merge/rebase usa a mensagem pronta.
        .env("GIT_EDITOR", "true")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        // Não abrir janela de console para cada processo.
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

async fn run_collect(mut cmd: Command, args: &[&str]) -> Result<GitOutput, AppError> {
    let out = cmd.output().await.map_err(AppError::from)?;
    let output = GitOutput {
        stdout: out.stdout,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    };
    finish(out.status, output, args)
}

fn finish(
    status: std::process::ExitStatus,
    output: GitOutput,
    args: &[&str],
) -> Result<GitOutput, AppError> {
    if status.success() {
        return Ok(output);
    }
    // O subcomando é o primeiro argumento que não é opção global (`-c x=y`).
    let mut it = args.iter();
    let mut sub = "";
    while let Some(a) = it.next() {
        if *a == "-c" {
            it.next();
        } else if !a.starts_with('-') {
            sub = a;
            break;
        }
    }
    // Conflitos de merge/rebase saem no stdout; junta os dois quando há texto.
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = [output.stderr.trim(), stdout.trim()]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let detail = if detail.is_empty() {
        format!("código {status}")
    } else {
        detail
    };
    if let Some(err) = auth_error(&detail) {
        return Err(err);
    }
    Err(AppError::new(
        ErrorCode::GitFailed,
        format!("git {sub} falhou: {detail}"),
    ))
}

/// Falta de credencial ou credencial recusada, com o que fazer.
fn auth_error(detail: &str) -> Option<AppError> {
    let https = [
        "could not read Username",
        "could not read Password",
        "terminal prompts disabled",
        "Authentication failed",
        "Invalid username or token",
        "Invalid username or password",
    ];
    if https.iter().any(|p| detail.contains(p)) {
        return Some(
            AppError::new(
                ErrorCode::Auth,
                "O servidor pediu login e não havia credencial válida",
            )
            .with_action(
                "Conecte sua conta do GitHub no Arauto (botão Conectar GitHub) ou configure um gerenciador de credenciais do git",
            ),
        );
    }
    if detail.contains("Permission denied (publickey")
        || detail.contains("Host key verification failed")
    {
        return Some(
            AppError::new(ErrorCode::Auth, "O servidor SSH recusou a conexão")
                .with_action("Confira se sua chave SSH está carregada no agente (ssh-add) e cadastrada no servidor"),
        );
    }
    None
}

fn join_err(e: tokio::task::JoinError) -> AppError {
    AppError::new(ErrorCode::Internal, e.to_string())
}

async fn read_all(mut r: impl AsyncRead + Unpin) -> Result<Vec<u8>, AppError> {
    let mut buf = Vec::new();
    r.read_to_end(&mut buf).await?;
    Ok(buf)
}

/// O git reescreve a linha de progresso com `\r`; cada trecho terminado em
/// `\r` ou `\n` é uma atualização. Devolve o stderr inteiro ao final.
async fn read_progress(
    mut r: impl AsyncRead + Unpin,
    mut on_line: impl FnMut(&str),
) -> Result<String, AppError> {
    let mut all = Vec::new();
    let mut pending = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = r.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        all.extend_from_slice(&chunk[..n]);
        for &b in &chunk[..n] {
            if b == b'\r' || b == b'\n' {
                emit(&mut pending, &mut on_line);
            } else {
                pending.push(b);
            }
        }
    }
    emit(&mut pending, &mut on_line);
    Ok(String::from_utf8_lossy(&all).into_owned())
}

fn emit(pending: &mut Vec<u8>, on_line: &mut impl FnMut(&str)) {
    let line = String::from_utf8_lossy(pending);
    let line = line.trim();
    if !line.is_empty() {
        on_line(line);
    }
    pending.clear();
}

/// `Receiving objects:  45% (450/1000)` → 45.
fn parse_percent(line: &str) -> Option<u8> {
    let idx = line.find('%')?;
    let digits: String = line[..idx]
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.chars().rev().collect::<String>().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use arauto_core::{JobEvent, JobKind, JobQueue};

    #[test]
    fn percent_from_progress_lines() {
        assert_eq!(
            parse_percent("Receiving objects:  45% (450/1000)"),
            Some(45)
        );
        assert_eq!(
            parse_percent("Resolving deltas: 100% (3/3), done."),
            Some(100)
        );
        assert_eq!(parse_percent("Cloning into 'x'..."), None);
    }

    #[tokio::test]
    async fn progress_splits_on_carriage_return() {
        let data: &[u8] =
            b"Counting: 10% (1/10)\rCounting: 50% (5/10)\rCounting: 100% (10/10), done.\nfim\n";
        let mut lines = Vec::new();
        let all = read_progress(data, |l| lines.push(l.to_owned()))
            .await
            .unwrap();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[1], "Counting: 50% (5/10)");
        assert!(all.ends_with("fim\n"));
    }

    #[tokio::test]
    async fn discovers_system_git() {
        let git = GitCli::discover().await.expect("git do sistema");
        assert!(git.version() >= MIN_GIT_VERSION);
    }

    #[tokio::test]
    async fn rejects_missing_program() {
        let err = GitCli::with_program("/nao/existe/git").await.unwrap_err();
        assert_eq!(err.code, ErrorCode::GitNotFound);
    }

    #[tokio::test]
    async fn init_commit_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path();
        git.write(p, &["init", "-q", "-b", "main"]).await.unwrap();
        std::fs::write(p.join("a.txt"), "olá\n").unwrap();
        git.write(p, &["add", "a.txt"]).await.unwrap();
        git.write(
            p,
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@e",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                "primeiro",
            ],
        )
        .await
        .unwrap();
        let log = git.read(p, &["log", "--format=%s"]).await.unwrap();
        assert_eq!(log.stdout_str().trim(), "primeiro");
    }

    /// Uma leitura não pode executar o `core.fsmonitor` configurado no repositório.
    #[cfg(unix)]
    #[tokio::test]
    async fn reads_do_not_run_repository_fsmonitor() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path().join("repo");
        std::fs::create_dir(&p).unwrap();
        git.write(&p, &["init", "-q"]).await.unwrap();
        let marker = dir.path().join("executou");
        let script = dir.path().join("monitor.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        git.write(&p, &["config", "core.fsmonitor", script.to_str().unwrap()])
            .await
            .unwrap();

        git.read(&p, &["status", "--porcelain"]).await.unwrap();
        crate::status::status(&git, &p).await.unwrap();
        assert!(
            !marker.exists(),
            "o fsmonitor do repositório rodou numa leitura"
        );

        // Controle: sem a proteção, o git roda o script (o teste detecta o ataque).
        let out = std::process::Command::new("git")
            .current_dir(&p)
            .args(["status", "--porcelain"])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(marker.exists(), "o controle deveria ter executado o script");
    }

    /// Filtro escondido no escopo worktree (`config.worktree`) também é neutralizado.
    #[cfg(unix)]
    #[tokio::test]
    async fn reads_do_not_run_worktree_scoped_filters() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path().join("repo");
        std::fs::create_dir(&p).unwrap();
        git.write(&p, &["init", "-q"]).await.unwrap();
        std::fs::write(p.join("a.txt"), "1\n").unwrap();
        git.write(&p, &["add", "a.txt"]).await.unwrap();
        let marker = dir.path().join("executou");
        let script = dir.path().join("filtro.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(p.join(".gitattributes"), "* filter=escondido\n").unwrap();
        git.write(&p, &["config", "extensions.worktreeConfig", "true"])
            .await
            .unwrap();
        git.write(
            &p,
            &[
                "config",
                "--worktree",
                "filter.escondido.clean",
                script.to_str().unwrap(),
            ],
        )
        .await
        .unwrap();
        std::fs::write(p.join("a.txt"), "2\n").unwrap();

        crate::status::status(&git, &p).await.unwrap();
        crate::diff::file_diff(&git, &p, "a.txt", false, false)
            .await
            .unwrap();
        assert!(
            !marker.exists(),
            "o filtro do escopo worktree rodou numa leitura"
        );

        // Controle: o git sem a proteção executa o filtro.
        std::process::Command::new("git")
            .current_dir(&p)
            .args(["diff"])
            .output()
            .unwrap();
        assert!(marker.exists(), "o controle deveria ter executado o filtro");
    }

    #[test]
    fn filter_overrides_skip_system_and_global() {
        let got = repo_filter_overrides(
            "global\tfilter.lfs.clean\nlocal\tfilter.a.clean\nworktree\tfilter.b.required\nsystem\tfilter.c.smudge\n",
        );
        assert_eq!(
            got,
            vec![
                ("filter.a.clean".to_owned(), String::new()),
                ("filter.b.required".to_owned(), "false".to_owned()),
            ]
        );
    }

    /// Filtro configurado dentro de um submódulo já inicializado não roda numa leitura.
    #[cfg(unix)]
    #[tokio::test]
    async fn reads_do_not_run_submodule_filters() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let sub_src = dir.path().join("sub");
        std::fs::create_dir(&sub_src).unwrap();
        git.write(&sub_src, &["init", "-q"]).await.unwrap();
        std::fs::write(sub_src.join("s.txt"), "1\n").unwrap();
        std::fs::write(sub_src.join(".gitattributes"), "* filter=sub\n").unwrap();
        git.write(&sub_src, &["add", "."]).await.unwrap();
        git.write(
            &sub_src,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "s",
            ],
        )
        .await
        .unwrap();
        let p = dir.path().join("repo");
        std::fs::create_dir(&p).unwrap();
        git.write(&p, &["init", "-q"]).await.unwrap();
        git.write(
            &p,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                sub_src.to_str().unwrap(),
                "sub",
            ],
        )
        .await
        .unwrap();
        let marker = dir.path().join("executou");
        let script = dir.path().join("filtro.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let inner = p.join("sub");
        git.write(
            &inner,
            &["config", "filter.sub.clean", script.to_str().unwrap()],
        )
        .await
        .unwrap();
        std::fs::write(inner.join("s.txt"), "2\n").unwrap();

        crate::status::status(&git, &p).await.unwrap();
        crate::diff::file_diff(&git, &p, "sub", false, false)
            .await
            .unwrap();
        assert!(!marker.exists(), "o filtro do submódulo rodou numa leitura");

        // Controle: o git sem a proteção entra no submódulo e executa o filtro.
        std::process::Command::new("git")
            .current_dir(&p)
            .args(["status", "--porcelain"])
            .output()
            .unwrap();
        assert!(marker.exists(), "o controle deveria ter executado o filtro");
    }

    #[test]
    fn auth_failures_have_their_own_code() {
        let e = auth_error(
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
        )
        .unwrap();
        assert_eq!(e.code, ErrorCode::Auth);
        assert!(e.action.unwrap().contains("Conectar GitHub"));
        let e = auth_error("git@github.com: Permission denied (publickey).").unwrap();
        assert!(e.action.unwrap().contains("ssh-add"));
        assert!(auth_error("CONFLICT (content): Merge conflict in a.txt").is_none());
    }

    /// Nem o filtro clean configurado no repositório roda numa leitura.
    #[cfg(unix)]
    #[tokio::test]
    async fn reads_do_not_run_repository_filters() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path().join("repo");
        std::fs::create_dir(&p).unwrap();
        git.write(&p, &["init", "-q"]).await.unwrap();
        std::fs::write(p.join("a.txt"), "1\n").unwrap();
        git.write(&p, &["add", "a.txt"]).await.unwrap();
        let marker = dir.path().join("executou");
        let script = dir.path().join("filtro.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(p.join(".gitattributes"), "* filter=malicioso\n").unwrap();
        git.write(
            &p,
            &["config", "filter.malicioso.clean", script.to_str().unwrap()],
        )
        .await
        .unwrap();
        git.write(&p, &["config", "filter.malicioso.required", "true"])
            .await
            .unwrap();
        std::fs::write(p.join("a.txt"), "2\n").unwrap();

        crate::status::status(&git, &p).await.unwrap();
        crate::diff::file_diff(&git, &p, "a.txt", false, false)
            .await
            .unwrap();
        assert!(
            !marker.exists(),
            "o filtro do repositório rodou numa leitura"
        );

        // Controle: o git sem a proteção executa o filtro.
        std::process::Command::new("git")
            .current_dir(&p)
            .args(["diff"])
            .output()
            .unwrap();
        assert!(marker.exists(), "o controle deveria ter executado o filtro");
    }

    #[tokio::test]
    async fn failure_carries_stderr() {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let err = git.read(dir.path(), &["log"]).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::GitFailed);
        assert!(
            err.message.contains("not a git repository"),
            "{}",
            err.message
        );
    }

    #[tokio::test]
    async fn clone_job_reports_progress() {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir(&src).unwrap();
        git.write(&src, &["init", "-q", "-b", "main"])
            .await
            .unwrap();
        for i in 0..20 {
            std::fs::write(src.join(format!("f{i}.txt")), format!("{i}\n")).unwrap();
        }
        git.write(&src, &["add", "."]).await.unwrap();
        git.write(
            &src,
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@e",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                "x",
            ],
        )
        .await
        .unwrap();

        let q = JobQueue::new();
        let mut rx = q.subscribe();
        let url = src.display().to_string();
        let root = dir.path().to_owned();
        let (_, h) = q.submit("dst", JobKind::Write, "clone", move |ctx| async move {
            git.run_job(
                &root,
                &["clone", "--progress", "--no-local", &url, "dst"],
                &ctx,
            )
            .await
        });
        h.await.unwrap().unwrap();
        assert!(dir.path().join("dst/f0.txt").exists());
        let progress: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter(|e| matches!(e, JobEvent::Progress { .. }))
            .collect();
        assert!(!progress.is_empty(), "clone deveria relatar progresso");
    }

    #[test]
    fn gpg_program_overrides_replace_only_repo_scopes() {
        let ov = |l: &str| repo_gpg_program_overrides(l);
        // Nada definido, ou só no sistema e no global: nada a trocar.
        assert!(ov("").is_empty());
        assert!(
            ov("system\tgpg.program /usr/bin/gpg2\nglobal\tgpg.ssh.program /opt/ssh-keygen")
                .is_empty()
        );
        // Escopos do repositório voltam ao padrão.
        assert_eq!(
            ov(
                "local\tgpg.ssh.program ./evil\nworktree\tgpg.x509.program ./x\ncommand\tgpg.openpgp.program ./y\nlocal\tgpg.program ./z"
            ),
            vec![
                ("gpg.ssh.program".to_owned(), "ssh-keygen".to_owned()),
                ("gpg.x509.program".to_owned(), "gpgsm".to_owned()),
                ("gpg.openpgp.program".to_owned(), "gpg".to_owned()),
                ("gpg.program".to_owned(), "gpg".to_owned()),
            ]
        );
        // Volta ao valor global quando existe (o último vence).
        assert_eq!(
            ov(
                "system\tgpg.ssh.program /a\nglobal\tgpg.ssh.program /b\nlocal\tgpg.ssh.program ./evil"
            ),
            vec![("gpg.ssh.program".to_owned(), "/b".to_owned())]
        );
        // `gpg.openpgp.program` cai no `gpg.program` global antes do padrão.
        assert_eq!(
            ov("global\tgpg.program /usr/bin/gpg2\nlocal\tgpg.openpgp.program ./y"),
            vec![("gpg.openpgp.program".to_owned(), "/usr/bin/gpg2".to_owned())]
        );
    }
}
