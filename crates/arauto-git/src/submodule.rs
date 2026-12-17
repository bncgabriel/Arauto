//! Submódulos: lista com estado e atualização. Tudo pelo `git` do sistema.

use std::path::Path;

use arauto_core::{AppError, ErrorCode, JobContext};
use serde::Serialize;
use ts_rs::TS;

use crate::GitCli;

/// Situação do commit do submódulo em relação ao que o repositório registra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SubmoduleState {
    UpToDate,
    NotInitialized,
    CommitDiffers,
    Conflict,
}

/// Um submódulo do repositório.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Submodule {
    pub path: String,
    /// Commit que o git encontrou (o registrado, se não inicializado).
    pub sha: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub describe: Option<String>,
    pub state: SubmoduleState,
    /// Alterações na árvore de trabalho do submódulo.
    pub dirty: bool,
}

/// Lê a saída de `git submodule status`: prefixo (espaço, `-`, `+` ou `U`), sha,
/// caminho e, quando o git consegue descrever o commit, ` (descrição)`.
pub fn parse_status(text: &str) -> Vec<Submodule> {
    text.lines().filter_map(parse_line).collect()
}

fn parse_line(line: &str) -> Option<Submodule> {
    let mut chars = line.chars();
    let state = match chars.next()? {
        ' ' => SubmoduleState::UpToDate,
        '-' => SubmoduleState::NotInitialized,
        '+' => SubmoduleState::CommitDiffers,
        'U' => SubmoduleState::Conflict,
        _ => return None,
    };
    let (sha, rest) = chars.as_str().split_once(' ')?;
    let rest = rest.trim_end();
    if sha.is_empty() || rest.is_empty() {
        return None;
    }
    // Só quem tem commit conhecido é descrito; nos outros, tudo é o caminho.
    let (path, describe) = match state {
        SubmoduleState::UpToDate | SubmoduleState::CommitDiffers => match rest
            .strip_suffix(')')
            .and_then(|r| r.rfind(" (").map(|i| (&r[..i], &r[i + 2..])))
        {
            Some((path, desc)) => (path, Some(desc.to_owned())),
            None => (rest, None),
        },
        _ => (rest, None),
    };
    Some(Submodule {
        path: path.to_owned(),
        sha: sha.to_owned(),
        describe,
        state,
        dirty: false,
    })
}

async fn status_list(git: &GitCli, repo: &Path) -> Result<Vec<Submodule>, AppError> {
    if !repo.join(".gitmodules").exists() {
        return Ok(Vec::new());
    }
    let out = git.read(repo, &["submodule", "status"]).await?;
    Ok(parse_status(&out.stdout_str()))
}

/// Submódulos do repositório, cada um com o estado e se está sujo.
pub async fn list(git: &GitCli, repo: &Path) -> Result<Vec<Submodule>, AppError> {
    let mut subs = status_list(git, repo).await?;
    for sub in &mut subs {
        if !matches!(
            sub.state,
            SubmoduleState::UpToDate | SubmoduleState::CommitDiffers
        ) {
            continue;
        }
        let dir = repo.join(&sub.path);
        // Sem `.git` próprio o git subiria até o repositório de fora.
        if !dir.join(".git").exists() {
            continue;
        }
        // Pelo caminho de leitura (sem filtros da configuração do submódulo) e
        // sem descer nos submódulos dele.
        sub.dirty = git
            .read(
                &dir,
                &["status", "--porcelain", "--ignore-submodules=dirty"],
            )
            .await
            .is_ok_and(|o| !o.stdout.iter().all(u8::is_ascii_whitespace));
    }
    Ok(subs)
}

/// `git submodule update` (com `--init` se pedido) nos `paths`, que precisam
/// ser submódulos do repositório. Como job, com progresso.
pub async fn update(
    git: &GitCli,
    repo: &Path,
    paths: &[String],
    init: bool,
    ctx: &JobContext,
) -> Result<(), AppError> {
    if paths.is_empty() {
        return Err(AppError::new(
            ErrorCode::Internal,
            "nenhum submódulo selecionado",
        ));
    }
    let known = status_list(git, repo).await?;
    if let Some(bad) = paths.iter().find(|p| !known.iter().any(|s| &s.path == *p)) {
        return Err(AppError::new(
            ErrorCode::Internal,
            format!("não é um submódulo deste repositório: {bad}"),
        ));
    }
    let mut args = vec!["submodule", "update"];
    if init {
        args.push("--init");
    }
    args.extend(["--recursive", "--progress", "--"]);
    args.extend(paths.iter().map(String::as_str));
    git.run_job(repo, &args, ctx).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arauto_core::{JobKind, JobQueue};
    use std::path::PathBuf;

    /// Repositórios de `fixtures/gen.sh` no formato pedido, gerados uma vez por
    /// execução de testes (mesmo esquema de `read::tests`, que é privado).
    fn fixture(format: &str, name: &str) -> PathBuf {
        static GENERATED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        let base = GENERATED.get_or_init(|| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let base = std::env::temp_dir()
                .join(format!("arauto-fixtures-submodule-{}", std::process::id()));
            for format in ["sha1", "sha256"] {
                let status = std::process::Command::new("bash")
                    .arg(root.join("fixtures/gen.sh"))
                    .arg(base.join(format))
                    .env("ARAUTO_OBJECT_FORMAT", format)
                    .stdout(std::process::Stdio::null())
                    .status()
                    .expect("bash para gerar fixtures");
                assert!(status.success(), "fixtures/gen.sh ({format}) falhou");
            }
            base
        });
        base.join(format).join(name)
    }

    const SHA1: &str = "0123456789abcdef0123456789abcdef01234567";
    const SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_dir(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), &target).unwrap();
            }
        }
    }

    /// Cópia gravável do fixture `submodule` com o `linear` ao lado (a URL do
    /// submódulo é relativa: `../linear`).
    fn working_copy(format: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        copy_dir(&fixture(format, "linear"), &dir.path().join("linear"));
        copy_dir(&fixture(format, "submodule"), &dir.path().join("submodule"));
        let root = dir.path().join("submodule");
        (dir, root)
    }

    async fn update_job(
        git: &GitCli,
        root: &Path,
        paths: &[&str],
        init: bool,
    ) -> Result<(), AppError> {
        let (git, root) = (git.clone(), root.to_owned());
        let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
        let (_, handle) =
            JobQueue::new().submit("repo", JobKind::Write, "teste", move |ctx| async move {
                update(&git, &root, &paths, init, &ctx).await
            });
        handle.await.unwrap()
    }

    #[test]
    fn parses_the_four_prefixes() {
        let text = format!(
            " {SHA1} libs/ok (heads/main)\n\
             -{SHA1} libs/novo\n\
             +{SHA1} libs/outro (v1.0-3-gabcdef0)\n\
             U{} libs/conflito\n",
            "0".repeat(40)
        );
        let subs = parse_status(&text);
        let view: Vec<_> = subs
            .iter()
            .map(|s| (s.path.as_str(), s.state, s.describe.as_deref()))
            .collect();
        assert_eq!(
            view,
            [
                ("libs/ok", SubmoduleState::UpToDate, Some("heads/main")),
                ("libs/novo", SubmoduleState::NotInitialized, None),
                (
                    "libs/outro",
                    SubmoduleState::CommitDiffers,
                    Some("v1.0-3-gabcdef0")
                ),
                ("libs/conflito", SubmoduleState::Conflict, None),
            ]
        );
        assert_eq!(subs[0].sha, SHA1);
        assert!(subs.iter().all(|s| !s.dirty));
    }

    #[test]
    fn parses_sha256_spaces_and_parentheses_in_paths() {
        let text = format!(
            " {SHA256} meus libs/a (b) (heads/main)\n\
             -{SHA256} pasta/nome (rascunho)\n"
        );
        let subs = parse_status(&text);
        assert_eq!(subs.len(), 2);
        assert_eq!(subs[0].sha, SHA256);
        assert_eq!(subs[0].path, "meus libs/a (b)");
        assert_eq!(subs[0].describe.as_deref(), Some("heads/main"));
        // Não inicializado não tem descrição: o que vem depois do sha é o caminho inteiro.
        assert_eq!(subs[1].path, "pasta/nome (rascunho)");
        assert_eq!(subs[1].describe, None);
    }

    #[test]
    fn parse_ignores_blank_lines() {
        assert!(parse_status("").is_empty());
        assert!(parse_status("\n  \n").is_empty());
    }

    #[tokio::test]
    async fn lists_the_fixture_submodule() {
        let git = GitCli::discover().await.unwrap();
        for format in ["sha1", "sha256"] {
            let subs = list(&git, &fixture(format, "submodule")).await.unwrap();
            assert_eq!(subs.len(), 1, "{format}");
            assert_eq!(subs[0].path, "libs/linear");
            assert_eq!(subs[0].state, SubmoduleState::UpToDate);
            assert!(!subs[0].dirty);
            assert!(!subs[0].sha.is_empty());
        }
    }

    #[tokio::test]
    async fn no_gitmodules_means_empty_list() {
        let git = GitCli::discover().await.unwrap();
        assert!(
            list(&git, &fixture("sha1", "linear"))
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn marks_dirty_and_commit_differs() {
        let git = GitCli::discover().await.unwrap();
        let (_d, root) = working_copy("sha1");
        let sub = root.join("libs/linear");

        std::fs::write(sub.join("novo.txt"), "x").unwrap();
        let subs = list(&git, &root).await.unwrap();
        assert_eq!(subs[0].state, SubmoduleState::UpToDate);
        assert!(subs[0].dirty);
        std::fs::remove_file(sub.join("novo.txt")).unwrap();

        git.write(&sub, &["switch", "--quiet", "--detach", "HEAD~3"])
            .await
            .unwrap();
        let subs = list(&git, &root).await.unwrap();
        assert_eq!(subs[0].state, SubmoduleState::CommitDiffers);
        assert!(!subs[0].dirty);
    }

    #[tokio::test]
    async fn update_syncs_the_recorded_commit() {
        let git = GitCli::discover().await.unwrap();
        let (_d, root) = working_copy("sha1");
        let sub = root.join("libs/linear");
        git.write(&sub, &["switch", "--quiet", "--detach", "HEAD~3"])
            .await
            .unwrap();
        assert_eq!(
            list(&git, &root).await.unwrap()[0].state,
            SubmoduleState::CommitDiffers
        );

        update_job(&git, &root, &["libs/linear"], false)
            .await
            .unwrap();
        let subs = list(&git, &root).await.unwrap();
        assert_eq!(subs[0].state, SubmoduleState::UpToDate);
    }

    #[tokio::test]
    async fn update_with_init_restores_a_deinitialized_submodule() {
        let git = GitCli::discover().await.unwrap();
        let (_d, root) = working_copy("sha1");
        git.write(
            &root,
            &["submodule", "deinit", "--quiet", "--force", "libs/linear"],
        )
        .await
        .unwrap();
        assert_eq!(
            list(&git, &root).await.unwrap()[0].state,
            SubmoduleState::NotInitialized
        );

        update_job(&git, &root, &["libs/linear"], true)
            .await
            .unwrap();
        let subs = list(&git, &root).await.unwrap();
        assert_eq!(subs[0].state, SubmoduleState::UpToDate);
    }

    #[tokio::test]
    async fn update_rejects_paths_that_are_not_submodules() {
        let git = GitCli::discover().await.unwrap();
        let (_d, root) = working_copy("sha1");
        for bad in [
            vec![],
            vec!["--help"],
            vec!["*"],
            vec!["nao/existe"],
            vec!["file.txt"],
        ] {
            let err = update_job(&git, &root, &bad, true).await.unwrap_err();
            assert!(!err.message.is_empty(), "{bad:?}");
        }
    }

    #[test]
    fn opens_the_submodule_as_a_repository() {
        let sub = fixture("sha1", "submodule").join("libs/linear");
        assert!(crate::open_repo(&sub).is_ok());
    }
}
