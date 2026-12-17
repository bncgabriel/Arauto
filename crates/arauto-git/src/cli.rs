//! Runner do `git` do sistema.
//!
//! Ambiente fixo em toda execução: `LC_ALL=C` para a saída ser parseável,
//! nenhum prompt no terminal (nos comandos de rede, senha e passphrase vão
//! para a interface pelo helper de askpass, ver [`Askpass`]) e, em leituras,
//! `GIT_OPTIONAL_LOCKS=0` para não disputar o index com o usuário.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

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

/// Variáveis que o runner passa ao helper de askpass (o próprio app).
pub const ENV_ASKPASS_ENDPOINT: &str = "ARAUTO_ASKPASS_ENDPOINT";
pub const ENV_ASKPASS_TOKEN: &str = "ARAUTO_ASKPASS_TOKEN";
pub const ENV_ASKPASS_RUN: &str = "ARAUTO_ASKPASS_RUN";

/// Execuções de rede em andamento que o usuário cancelou num pedido de
/// credencial. Compartilhado entre o servidor de askpass (que marca) e o
/// runner (que consulta quando o git falha).
#[derive(Debug, Default)]
pub struct AskpassRuns {
    last: AtomicU64,
    cancelled: Mutex<HashSet<u64>>,
}

impl AskpassRuns {
    /// O usuário clicou em Cancelar num pedido da execução `run`.
    pub fn mark_cancelled(&self, run: u64) {
        self.cancelled.lock().unwrap().insert(run);
    }

    /// Se o usuário cancelou um pedido dessa execução (sem consumir a marca).
    pub fn was_cancelled(&self, run: u64) -> bool {
        self.cancelled.lock().unwrap().contains(&run)
    }

    fn start(&self) -> u64 {
        self.last.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn take_cancelled(&self, run: u64) -> bool {
        self.cancelled.lock().unwrap().remove(&run)
    }
}

/// Como o git e o ssh chegam à interface quando precisam de senha: o próprio
/// executável do app é o `GIT_ASKPASS`/`SSH_ASKPASS` e fala com o servidor
/// local em `endpoint`, provando-se com `token`.
#[derive(Debug, Clone)]
pub struct Askpass {
    exe: PathBuf,
    endpoint: String,
    token: String,
    runs: Arc<AskpassRuns>,
}

impl Askpass {
    pub fn new(
        exe: impl Into<PathBuf>,
        endpoint: impl Into<String>,
        token: impl Into<String>,
        runs: Arc<AskpassRuns>,
    ) -> Self {
        Self {
            exe: exe.into(),
            endpoint: endpoint.into(),
            token: token.into(),
            runs,
        }
    }

    /// Variáveis de ambiente de uma execução.
    fn envs(&self, run: u64) -> Vec<(&'static str, String)> {
        let exe = self.exe.to_string_lossy().into_owned();
        vec![
            ("GIT_ASKPASS", exe.clone()),
            ("SSH_ASKPASS", exe),
            ("SSH_ASKPASS_REQUIRE", "force".to_owned()),
            (ENV_ASKPASS_ENDPOINT, self.endpoint.clone()),
            (ENV_ASKPASS_TOKEN, self.token.clone()),
            (ENV_ASKPASS_RUN, run.to_string()),
        ]
    }
}

#[derive(Debug, Clone)]
pub struct GitCli {
    program: PathBuf,
    version: GitVersion,
    /// Ajudante de credencial do app, usado só nos comandos de rede. Vai
    /// depois dos ajudantes que o usuário já configurou: eles têm prioridade.
    credential_helper: Option<String>,
    /// Repositório sem confiança: escritas rodam sem hooks nem filtros dele.
    restricted: bool,
    /// Leva perguntas de senha/passphrase/host do git e do ssh para a interface.
    askpass: Option<Askpass>,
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
            restricted: false,
            askpass: None,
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

    /// Cópia que roda as escritas em modo restrito (repositório sem confiança).
    pub fn restricted(&self) -> Self {
        Self {
            restricted: true,
            ..self.clone()
        }
    }

    pub fn is_restricted(&self) -> bool {
        self.restricted
    }

    /// Perguntas de credencial dos comandos de rede passam a ir para a interface.
    pub fn with_askpass(mut self, askpass: Option<Askpass>) -> Self {
        self.askpass = askpass;
        self
    }

    /// Comando de leitura: não pega locks opcionais.
    pub async fn read(&self, cwd: &Path, args: &[&str]) -> Result<GitOutput, AppError> {
        let mut cmd = self.command(cwd, args);
        let overrides = read_only_overrides(&self.program, cwd, false).await?;
        cmd.env("GIT_OPTIONAL_LOCKS", "0");
        set_config_env(&mut cmd, &overrides);
        run_collect(cmd, args).await
    }

    /// Comando de escrita sem progresso.
    pub async fn write(&self, cwd: &Path, args: &[&str]) -> Result<GitOutput, AppError> {
        let mut cmd = self.command(cwd, args);
        let overrides = self.restricted_config(cwd).await?;
        set_config_env(&mut cmd, &overrides);
        run_collect(cmd, args).await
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
        let mut overrides = Vec::new();
        if opts.read_only {
            overrides
                .extend(read_only_overrides(&self.program, cwd, opts.verify_signatures).await?);
            cmd.env("GIT_OPTIONAL_LOCKS", "0");
        }
        overrides.extend(self.restricted_config(cwd).await?);
        set_config_env(&mut cmd, &overrides);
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
        let mut overrides = self.restricted_config(cwd).await?;
        if let Some(helper) = &self.credential_helper {
            // Configuração de linha de comando é acrescentada à lista de
            // ajudantes, não a substitui.
            overrides.push(("credential.helper".to_owned(), helper.clone()));
        }
        // Proxy, certificados e tempo limite das configurações do app.
        overrides.extend(net.git_overrides());
        set_config_env(&mut cmd, &overrides);
        for (k, v) in net.git_env() {
            match v {
                Some(v) => cmd.env(k, v),
                None => cmd.env_remove(k),
            };
        }
        let askpass_run = self.askpass.as_ref().map(|askpass| {
            let run = askpass.runs.start();
            for (k, v) in askpass.envs(run) {
                cmd.env(k, v);
            }
            (askpass.runs.clone(), run)
        });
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
        let res = finish(status, GitOutput { stdout, stderr }, args);
        if let Some((runs, run)) = askpass_run {
            let cancelled = runs.take_cancelled(run);
            if res.is_err() && cancelled {
                return Err(AppError::new(ErrorCode::Cancelled, "Cancelado"));
            }
        }
        res
    }

    /// Configuração extra das escritas em modo restrito (vazia no normal).
    async fn restricted_config(&self, cwd: &Path) -> Result<Vec<(String, String)>, AppError> {
        if !self.restricted {
            return Ok(Vec::new());
        }
        let filters = filter_listing(&self.program, cwd).await?;
        let programs = program_listing(&self.program, cwd).await?;
        Ok(restricted_overrides(&filters, &programs))
    }

    fn command(&self, cwd: &Path, args: &[&str]) -> Command {
        let mut cmd = base_command(&self.program);
        cmd.current_dir(cwd);
        if self.restricted {
            cmd.args(restricted_args(args));
        } else {
            cmd.args(args);
        }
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
async fn read_only_overrides(
    program: &Path,
    cwd: &Path,
    verify_signatures: bool,
) -> Result<Vec<(String, String)>, AppError> {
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
    overrides.extend(repo_filter_overrides(&filter_listing(program, cwd).await?));
    Ok(overrides)
}

/// Linhas `escopo\tchave` das chaves de filtro de todos os escopos.
async fn filter_listing(program: &Path, cwd: &Path) -> Result<String, AppError> {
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
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `remote.*.uploadpack`/`receivepack` e `core.gitProxy` valem o primeiro
/// valor encontrado, então a lista `GIT_CONFIG_*` (que vem por último) não
/// consegue trocá-los. Para o primeiro par, o git aceita a opção de linha de
/// comando, que vence a configuração; o proxy tem a variável de ambiente.
fn restricted_args(args: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    if let Some(i) = args.iter().position(|a| !a.starts_with('-')) {
        let extra = match args[i] {
            "fetch" | "pull" | "ls-remote" => Some("--upload-pack=git-upload-pack"),
            "push" => Some("--receive-pack=git-receive-pack"),
            _ => None,
        };
        if let Some(extra) = extra {
            out.insert(i + 1, extra.to_owned());
        }
    }
    out
}

/// Uma única lista `GIT_CONFIG_COUNT/KEY/VALUE` por processo: quem monta
/// várias origens de configuração junta tudo antes de chamar aqui.
fn set_config_env(cmd: &mut Command, overrides: &[(String, String)]) {
    if overrides.is_empty() {
        return;
    }
    if let Some((_, proxy)) = overrides.iter().find(|(k, _)| k == "core.gitproxy") {
        // Só o comando puro; a forma "comando for host" não cabe na variável.
        let plain = if proxy.contains(" for ") { "" } else { proxy };
        cmd.env("GIT_PROXY_COMMAND", plain);
    }
    cmd.env("GIT_CONFIG_COUNT", overrides.len().to_string());
    for (i, (k, v)) in overrides.iter().enumerate() {
        cmd.env(format!("GIT_CONFIG_KEY_{i}"), k)
            .env(format!("GIT_CONFIG_VALUE_{i}"), v);
    }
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

/// Chaves de configuração das escritas em modo restrito: hooks desligados,
/// fsmonitor desligado e os filtros do repositório (`filter_listing`, saída de
/// `config --show-scope --name-only`) e os programas nomeados pela configuração
/// do repositório (`program_listing`, ver `repo_program_overrides`) trocados
/// pelos do usuário ou pelos padrões do git.
fn restricted_overrides(filter_listing: &str, program_listing: &str) -> Vec<(String, String)> {
    let no_hooks = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let mut out: Vec<(String, String)> = [
        ("core.hooksPath", no_hooks),
        ("core.fsmonitor", "false"),
        // Entrar em submódulos traria os filtros deles, que a listagem não vê.
        ("submodule.recurse", "false"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    out.extend(repo_filter_overrides(filter_listing));
    out.extend(repo_program_overrides(program_listing));
    out
}

/// Chaves cujo valor é um programa que o git roda (sem contar as de assinatura,
/// tratadas por `repo_gpg_program_overrides`), em todos os escopos, como linhas
/// `escopo\tchave valor`. Ler a configuração não executa nada.
async fn program_listing(program: &Path, cwd: &Path) -> Result<String, AppError> {
    let out = base_command(program)
        .current_dir(cwd)
        .args([
            "config",
            "--includes",
            "--show-scope",
            "--get-regexp",
            r"^(core\.(sshcommand|editor|pager|askpass|gitproxy)|sequence\.editor|diff\.external|diff\..*\.(textconv|command)|merge\..*\.driver|remote\..*\.(uploadpack|receivepack)|credential\.(.*\.)?helper|gpg\.(openpgp\.|ssh\.|x509\.)?program)$",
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

/// Para cada programa que o repositório (escopos fora do sistema e do global)
/// define, o valor que vale no lugar: o do usuário, ou o padrão do git. Chaves
/// que o repositório não toca ficam como estão. Listas de ajudantes de
/// credencial são zeradas (valor vazio) e refeitas só com as do usuário.
fn repo_program_overrides(listing: &str) -> Vec<(String, String)> {
    let mut repo_keys: Vec<&str> = Vec::new();
    let mut user: Vec<(&str, &str)> = Vec::new();
    let mut gpg_lines: Vec<&str> = Vec::new();
    for line in listing.lines() {
        let Some((scope, rest)) = line.split_once('\t') else {
            continue;
        };
        let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
        if key.starts_with("gpg.") {
            gpg_lines.push(line);
        } else if matches!(scope, "system" | "global") {
            user.push((key, value.trim()));
        } else if !repo_keys.contains(&key) {
            repo_keys.push(key);
        }
    }
    let mut out = Vec::new();
    for key in repo_keys {
        let mine: Vec<&str> = user
            .iter()
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .collect();
        if is_credential_helper(key) {
            out.push((key.to_owned(), String::new()));
            out.extend(mine.into_iter().map(|v| (key.to_owned(), v.to_owned())));
        } else {
            let value = mine
                .last()
                .map_or_else(|| program_default(key).to_owned(), |v| (*v).to_owned());
            out.push((key.to_owned(), value));
        }
    }
    out.extend(repo_gpg_program_overrides(&gpg_lines.join("\n")));
    out
}

fn is_credential_helper(key: &str) -> bool {
    key.starts_with("credential.") && key.ends_with(".helper") || key == "credential.helper"
}

/// Valor que desliga o programa de `key` sem quebrar o comando.
fn program_default(key: &str) -> &'static str {
    let var = key.rsplit_once('.').map_or(key, |(_, v)| v);
    match var {
        "sshcommand" => "ssh",
        "editor" => "true",
        "pager" => "cat",
        // Sem programa; o git aceita vazio.
        "askpass" | "gitproxy" => "",
        // Vazio quebra o diff; `true` não imprime nada e sai com sucesso.
        "external" | "command" => "true",
        // `cat` não converte nada.
        "textconv" => "cat",
        "driver" => "false",
        "uploadpack" => "git-upload-pack",
        "receivepack" => "git-receive-pack",
        _ => "",
    }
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
    fn restricted_config_lists_hooks_fsmonitor_and_repo_filters() {
        let got = restricted_overrides("global\tfilter.lfs.clean\nlocal\tfilter.a.smudge\n", "");
        let has = |k: &str, v: &str| got.iter().any(|(a, b)| a == k && b == v);
        assert!(has(
            "core.hooksPath",
            if cfg!(windows) { "NUL" } else { "/dev/null" }
        ));
        assert!(has("core.fsmonitor", "false"));
        assert!(has("filter.a.smudge", ""));
        assert!(!got.iter().any(|(k, _)| k == "filter.lfs.clean"));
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

    /// "git" de mentira: informa a versão e, em qualquer outro comando, mostra
    /// no stderr o ambiente que recebeu e falha.
    #[cfg(unix)]
    fn fake_git(dir: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("git-falso");
        std::fs::write(
            &path,
            "#!/bin/sh\n\
             if [ \"$1\" = \"--version\" ]; then echo 'git version 2.43.0'; exit 0; fi\n\
             env | grep -E '^(GIT_ASKPASS|SSH_ASKPASS|SSH_ASKPASS_REQUIRE|GIT_TERMINAL_PROMPT|ARAUTO_ASKPASS_[A-Z]+)=' >&2\n\
             exit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Escrever e executar o script logo em seguida pode dar "Text file busy"
    /// quando outro teste faz `fork` nesse intervalo; tenta de novo.
    #[cfg(unix)]
    async fn fake_git_cli(dir: &Path) -> GitCli {
        let program = fake_git(dir);
        for _ in 0..50 {
            if let Ok(git) = GitCli::with_program(&program).await {
                return git;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        GitCli::with_program(&program).await.unwrap()
    }

    async fn run_fake_fetch(git: &GitCli, dir: &Path) -> AppError {
        let queue = JobQueue::new();
        let cwd = dir.to_path_buf();
        let git = git.clone();
        let (_, handle) = queue.submit("r", JobKind::Write, "fetch", move |ctx| async move {
            git.run_job(&cwd, &["fetch"], &ctx).await
        });
        handle.await.unwrap().unwrap_err()
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn network_commands_get_the_askpass_environment() {
        let dir = tempfile::tempdir().unwrap();
        let runs = Arc::new(AskpassRuns::default());
        let git = fake_git_cli(dir.path())
            .await
            .with_askpass(Some(Askpass::new(
                "/opt/arauto/arauto",
                "/run/arauto.sock",
                "segredo",
                runs,
            )));
        let err = run_fake_fetch(&git, dir.path()).await;
        assert_eq!(err.code, ErrorCode::GitFailed);
        for want in [
            "GIT_ASKPASS=/opt/arauto/arauto",
            "SSH_ASKPASS=/opt/arauto/arauto",
            "SSH_ASKPASS_REQUIRE=force",
            "GIT_TERMINAL_PROMPT=0",
            "ARAUTO_ASKPASS_ENDPOINT=/run/arauto.sock",
            "ARAUTO_ASKPASS_TOKEN=segredo",
            "ARAUTO_ASKPASS_RUN=1",
        ] {
            assert!(
                err.message.contains(want),
                "faltou {want} em {}",
                err.message
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn without_askpass_nothing_is_exported() {
        let dir = tempfile::tempdir().unwrap();
        let git = fake_git_cli(dir.path()).await;
        let err = run_fake_fetch(&git, dir.path()).await;
        assert!(!err.message.contains("ARAUTO_ASKPASS"), "{}", err.message);
    }

    /// Cancelar o pedido de senha derruba o job como "Cancelado"; sem o
    /// clique em Cancelar, a falha segue o caminho normal.
    #[cfg(unix)]
    #[tokio::test]
    async fn cancelling_the_prompt_cancels_the_job() {
        let dir = tempfile::tempdir().unwrap();
        let runs = Arc::new(AskpassRuns::default());
        let git = fake_git_cli(dir.path())
            .await
            .with_askpass(Some(Askpass::new("/x/arauto", "/s", "t", runs.clone())));

        runs.mark_cancelled(1); // a primeira execução é a de número 1
        let err = run_fake_fetch(&git, dir.path()).await;
        assert_eq!(err.code, ErrorCode::Cancelled);
        assert_eq!(err.message, "Cancelado");

        // A marca vale uma vez só: a execução 2 falha normalmente.
        let err = run_fake_fetch(&git, dir.path()).await;
        assert_eq!(err.code, ErrorCode::GitFailed);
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

#[cfg(test)]
#[path = "restricted_programs_tests.rs"]
mod restricted_programs_tests;
