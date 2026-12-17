use super::*;
use crate::RunOpts;
use crate::ops::{commit, init, stage};
use arauto_core::{JobKind, JobQueue};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

const SECRET: &str = "SECRET=hunter2\n";

// --- Puras ---

#[test]
fn validates_paths() {
    for ok in [".env", "config/.env", "com espaço.txt", "café.txt", "a\"b"] {
        assert_eq!(validate_path(ok), Ok(()), "{ok}");
    }
    for bad in [
        "",
        "/etc/passwd",
        "../fora",
        "a/../b",
        "dir/",
        "-rf",
        ".git/config",
        "a\0b",
        "./a",
        "a//b",
        " ",
    ] {
        assert_eq!(
            validate_path(bad),
            Err(PurgeBlocker::InvalidPath),
            "{bad:?}"
        );
    }
}

#[test]
fn recognizes_secrets_by_name_and_content() {
    for name in [
        ".env",
        ".env.production",
        "app/.env",
        "server.pem",
        "id_rsa",
        "deploy.key",
        ".npmrc",
        ".netrc",
        "credentials.json",
        "my-secrets.yml",
        "cert.p12",
    ] {
        assert!(secret_reason(name, b"").is_some(), "{name}");
    }
    for name in ["src/main.rs", ".env.example", "README.md", "key.rs"] {
        assert!(secret_reason(name, b"fn main() {}").is_none(), "{name}");
    }
    assert!(secret_reason("a.txt", b"-----BEGIN RSA PRIVATE KEY-----\nabc").is_some());
    assert!(secret_reason("a.txt", b"aws=AKIAIOSFODNN7EXAMPLE").is_some());
    assert!(secret_reason("a.txt", b"token ghp_abcdefghijklmnopqrstuvwxyz0123456789").is_some());
    assert!(secret_reason("a.txt", b"password = 'x'").is_some());
    assert!(secret_reason("a.txt", b"nada de mais").is_none());
}

#[test]
fn backup_id_format() {
    assert_eq!(backup_id(0), "19700101-000000");
    assert_eq!(backup_id(1_700_000_000), "20231114-221320");
    assert_eq!(backup_id(1_797_481_169), "20261217-041929");
}

#[test]
fn parses_signed_commits_from_raw_log() {
    let raw = "commit aaaa\ntree t\nauthor A <a@e> 1 +0000\ncommitter A <a@e> 1 +0000\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n abc\n -----END PGP SIGNATURE-----\n\n    gpgsig na mensagem\n\ncommit bbbb\ntree t\nparent aaaa\n\n    gpgsig na mensagem, sem assinatura\n\ncommit cccc\ngpgsig-sha256 xxx\n\n    s\n";
    let got = parse_raw_signed(raw);
    let mut got: Vec<_> = got.iter().map(String::as_str).collect();
    got.sort_unstable();
    assert_eq!(got, ["aaaa", "cccc"]);
}

// --- Repositórios ---

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Fixture de `fixtures/gen.sh` no formato pedido, gerada uma vez por execução.
fn fixture(format: &str, name: &str) -> PathBuf {
    static GENERATED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let base = GENERATED.get_or_init(|| {
        let base =
            std::env::temp_dir().join(format!("arauto-purge-fixtures-{}", std::process::id()));
        for format in ["sha1", "sha256"] {
            let status = Command::new("bash")
                .arg(root().join("fixtures/gen.sh"))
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

async fn out(git: &GitCli, p: &Path, args: &[&str]) -> String {
    git.read(p, args)
        .await
        .unwrap()
        .stdout_str()
        .trim()
        .to_owned()
}

async fn config_user(git: &GitCli, p: &Path) {
    for (k, v) in [
        ("user.name", "Ana"),
        ("user.email", "a@e"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
    ] {
        git.write(p, &["config", k, v]).await.unwrap();
    }
}

async fn setup() -> (tempfile::TempDir, GitCli, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let git = GitCli::discover().await.unwrap();
    let p = dir.path().join("repo");
    init(&git, &p, None).await.unwrap();
    config_user(&git, &p).await;
    git.write(&p, &["switch", "-q", "-c", "main"])
        .await
        .unwrap();
    (dir, git, p)
}

async fn commit_file(git: &GitCli, p: &Path, file: &str, content: &str, msg: &str) {
    if let Some(parent) = Path::new(file).parent() {
        std::fs::create_dir_all(p.join(parent)).unwrap();
    }
    std::fs::write(p.join(file), content).unwrap();
    stage(git, p, &[file.to_owned()]).await.unwrap();
    commit(git, p, msg, false, None, true, None).await.unwrap();
}

/// Cópia de uma fixture com `.env` na raiz de todo o histórico (cada commit
/// herda o arquivo) e uma tag anotada. Nunca mexe na fixture original.
async fn secret_fixture(format: &str, name: &str) -> (tempfile::TempDir, GitCli, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("repo");
    let status = Command::new("cp")
        .arg("-a")
        .arg(fixture(format, name))
        .arg(&p)
        .status()
        .unwrap();
    assert!(status.success());
    let git = GitCli::discover().await.unwrap();
    config_user(&git, &p).await;
    let blob = git
        .run(
            &p,
            &["hash-object", "-w", "--stdin"],
            RunOpts {
                stdin: Some(SECRET.as_bytes()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .stdout_str();
    let filter = format!(
        "git update-index --add --cacheinfo 100644,{},.env",
        blob.trim()
    );
    git.run(
        &p,
        &[
            "filter-branch",
            "-f",
            "--tag-name-filter",
            "cat",
            "--index-filter",
            &filter,
            "--",
            "--branches",
            "--tags",
        ],
        RunOpts {
            env: &[("FILTER_BRANCH_SQUELCH_WARNING", "1")],
            ..Default::default()
        },
    )
    .await
    .unwrap();
    // O backup do filter-branch não pode contar como histórico.
    for r in out(
        &git,
        &p,
        &["for-each-ref", "--format=%(refname)", "refs/original"],
    )
    .await
    .lines()
    {
        git.write(&p, &["update-ref", "-d", r]).await.unwrap();
    }
    git.write(&p, &["tag", "-a", "-m", "anotada", "v-ann", "main"])
        .await
        .unwrap();
    git.write(&p, &["switch", "-q", "main"]).await.unwrap();
    git.write(&p, &["reset", "-q", "--hard"]).await.unwrap();
    (dir, git, p)
}

async fn refs_map(git: &GitCli, p: &Path) -> BTreeMap<String, String> {
    out(
        git,
        p,
        &[
            "for-each-ref",
            "--format=%(refname) %(objectname)",
            "refs/heads",
            "refs/tags",
        ],
    )
    .await
    .lines()
    .filter_map(|l| l.split_once(' '))
    .map(|(a, b)| (a.to_owned(), b.to_owned()))
    .collect()
}

async fn count(git: &GitCli, p: &Path, extra: &[&str]) -> usize {
    let mut args = vec!["rev-list", "--branches", "--tags", "--count"];
    args.extend_from_slice(extra);
    out(git, p, &args).await.parse().unwrap()
}

async fn in_history(git: &GitCli, p: &Path, path: &str) -> bool {
    !out(
        git,
        p,
        &[
            "rev-list",
            "-n1",
            "--branches",
            "--tags",
            "--full-history",
            "--",
            path,
        ],
    )
    .await
    .is_empty()
}

/// `push_branch` como o app o roda: dentro de um job, com contexto.
async fn push(git: &GitCli, p: &Path, remote: &str, branch: &str) -> Result<(), AppError> {
    let (git, p) = (git.clone(), p.to_owned());
    let (remote, branch) = (remote.to_owned(), branch.to_owned());
    JobQueue::new()
        .submit("repo", JobKind::Write, "push", move |ctx| async move {
            push_branch(&git, &p, &remote, &branch, &ctx).await
        })
        .1
        .await
        .unwrap()
}

fn blocked(err: &AppError, b: PurgeBlocker) {
    assert_eq!(err.code, ErrorCode::Blocked, "{err:?}");
    assert_eq!(err.message, b.message());
}

// --- Ponta a ponta ---

#[tokio::test]
async fn purge_removes_the_file_everywhere_and_backup_restores_original_shas() {
    for format in ["sha1", "sha256"] {
        for name in ["linear", "merges", "octopus"] {
            let (_d, git, p) = secret_fixture(format, name).await;
            let ctx = format!("{format}/{name}");
            assert!(in_history(&git, &p, ".env").await, "{ctx}: plantou");
            let before = refs_map(&git, &p).await;
            let commits = count(&git, &p, &[]).await;
            let merges = count(&git, &p, &["--merges"]).await;

            let prev = preview(&git, &p, ".env").await.unwrap();
            assert!(prev.blockers.is_empty(), "{ctx}: {:?}", prev.blockers);
            assert_eq!(prev.total_commits as usize, commits, "{ctx}");
            assert_eq!(
                prev.affected_commits as usize, commits,
                "{ctx}: o arquivo está na raiz"
            );
            assert!(prev.secret_hint.is_some() && prev.tracked && !prev.already_pushed);

            let res = purge(&git, &p, ".env", ".env", None).await.unwrap();
            assert_eq!(res.affected_commits as usize, commits, "{ctx}");

            assert!(
                !in_history(&git, &p, ".env").await,
                "{ctx}: arquivo sumiu de todos os commits"
            );
            assert_eq!(
                count(&git, &p, &[]).await,
                commits,
                "{ctx}: nenhum commit some"
            );
            assert_eq!(
                count(&git, &p, &["--merges"]).await,
                merges,
                "{ctx}: merges ficam"
            );
            assert_eq!(
                out(&git, &p, &["cat-file", "-t", "refs/tags/v-ann"]).await,
                "tag",
                "{ctx}: tag anotada"
            );
            assert_eq!(
                out(&git, &p, &["tag", "-l", "-n1", "v-ann"]).await,
                "v-ann           anotada"
            );
            // O arquivo continua na pasta, sem ser rastreado, e o índice acompanha o HEAD.
            assert_eq!(
                std::fs::read_to_string(p.join(".env")).unwrap(),
                SECRET,
                "{ctx}"
            );
            assert_eq!(
                out(&git, &p, &["status", "--porcelain"]).await,
                "?? .env",
                "{ctx}"
            );

            let list = backups(&git, &p).await.unwrap();
            assert_eq!(list.len(), 1, "{ctx}");
            assert_eq!(
                (list[0].id.as_str(), list[0].path.as_str()),
                (res.backup.as_str(), ".env")
            );
            assert_eq!(list[0].refs as usize, before.len());
            assert!(
                out(
                    &git,
                    &p,
                    &[
                        "rev-parse",
                        "--verify",
                        &format!("refs/arauto/backup/{}/heads/main", res.backup)
                    ]
                )
                .await
                .len()
                    >= 40
            );

            undo(&git, &p, &res.backup).await.unwrap();
            assert_eq!(
                refs_map(&git, &p).await,
                before,
                "{ctx}: SHAs originais de volta"
            );
            assert!(in_history(&git, &p, ".env").await, "{ctx}");
            assert!(backups(&git, &p).await.unwrap().is_empty());
            assert_eq!(out(&git, &p, &["for-each-ref", "refs/arauto"]).await, "");
            assert_eq!(
                out(&git, &p, &["status", "--porcelain"]).await,
                "",
                "{ctx}: arquivo rastreado de novo"
            );
        }
    }
}

#[tokio::test]
async fn commits_that_do_not_descend_from_the_file_keep_their_sha() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "raiz").await;
    git.write(&p, &["switch", "-q", "-c", "outra"])
        .await
        .unwrap();
    commit_file(&git, &p, "o.txt", "o\n", "da outra").await;
    git.write(&p, &["switch", "-q", "main"]).await.unwrap();
    commit_file(&git, &p, ".env", SECRET, "adiciona .env").await;
    commit_file(&git, &p, "b.txt", "b\n", "depois").await;
    git.write(&p, &["tag", "leve"]).await.unwrap();
    git.write(&p, &["tag", "-a", "-m", "n", "antiga", "outra"])
        .await
        .unwrap();
    let before = refs_map(&git, &p).await;

    let prev = preview(&git, &p, ".env").await.unwrap();
    assert_eq!((prev.total_commits, prev.affected_commits), (4, 2));
    let names: Vec<_> = prev
        .refs
        .iter()
        .map(|r| (r.name.as_str(), r.kind))
        .collect();
    assert_eq!(
        names,
        [("main", PurgeRefKind::Branch), ("leve", PurgeRefKind::Tag)]
    );

    purge(&git, &p, ".env", ".env", None).await.unwrap();
    let after = refs_map(&git, &p).await;
    assert_eq!(after["refs/heads/outra"], before["refs/heads/outra"]);
    assert_eq!(
        after["refs/tags/antiga"], before["refs/tags/antiga"],
        "tag de commit intacto"
    );
    assert_ne!(after["refs/heads/main"], before["refs/heads/main"]);
    assert_eq!(after["refs/tags/leve"], after["refs/heads/main"]);
    assert_eq!(count(&git, &p, &[]).await, 4);
}

#[tokio::test]
async fn renamed_file_goes_away_too() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "raiz").await;
    commit_file(&git, &p, ".env", SECRET, "adiciona").await;
    git.write(&p, &["mv", ".env", ".env.old"]).await.unwrap();
    commit(&git, &p, "renomeia", false, None, true, None)
        .await
        .unwrap();
    std::fs::create_dir(p.join("cfg")).unwrap();
    git.write(&p, &["mv", ".env.old", "cfg/app.env"])
        .await
        .unwrap();
    commit(&git, &p, "renomeia de novo", false, None, true, None)
        .await
        .unwrap();

    let prev = preview(&git, &p, "cfg/app.env").await.unwrap();
    let mut paths = prev.paths.clone();
    paths.sort();
    assert_eq!(paths, [".env", ".env.old", "cfg/app.env"]);
    assert_eq!(prev.paths[0], "cfg/app.env", "o pedido vem primeiro");

    purge(&git, &p, "cfg/app.env", "cfg/app.env", None)
        .await
        .unwrap();
    for name in [".env", ".env.old", "cfg/app.env"] {
        assert!(!in_history(&git, &p, name).await, "{name}");
    }
    assert!(in_history(&git, &p, "a.txt").await);
}

#[tokio::test]
async fn paths_with_space_and_accents_are_purged() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "raiz").await;
    commit_file(&git, &p, "meus segredos/café \"q\".txt", SECRET, "adiciona").await;
    commit_file(&git, &p, "meus segredos/outro.txt", "x\n", "outro").await;
    purge(
        &git,
        &p,
        "meus segredos/café \"q\".txt",
        "meus segredos/café \"q\".txt",
        None,
    )
    .await
    .unwrap();
    assert!(!in_history(&git, &p, "meus segredos/café \"q\".txt").await);
    assert!(in_history(&git, &p, "meus segredos/outro.txt").await);
}

#[tokio::test]
async fn signed_commits_are_counted_and_lose_the_signature() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "raiz").await;
    commit_file(&git, &p, "b.txt", "2\n", "assinado").await;
    commit_file(&git, &p, ".env", SECRET, "adiciona").await;
    // Troca o commit do meio por um com cabeçalho `gpgsig` (sem precisar de gpg).
    let raw = out(&git, &p, &["cat-file", "commit", "HEAD~1"]).await;
    let (head, msg) = raw.split_once("\n\n").unwrap();
    let body = format!(
        "{head}\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n fake\n -----END PGP SIGNATURE-----\n\n{msg}\n"
    );
    let new = git
        .run(
            &p,
            &["hash-object", "-t", "commit", "-w", "--stdin"],
            RunOpts {
                stdin: Some(body.as_bytes()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .stdout_str();
    let child = out(&git, &p, &["cat-file", "commit", "HEAD"]).await;
    let old_mid = out(&git, &p, &["rev-parse", "HEAD~1"]).await;
    let child = child.replace(&old_mid, new.trim());
    let child = git
        .run(
            &p,
            &["hash-object", "-t", "commit", "-w", "--stdin"],
            RunOpts {
                stdin: Some(format!("{child}\n").as_bytes()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .stdout_str();
    git.write(&p, &["update-ref", "refs/heads/main", child.trim()])
        .await
        .unwrap();
    git.write(&p, &["reset", "-q", "--hard"]).await.unwrap();
    assert!(
        out(&git, &p, &["log", "--format=raw"])
            .await
            .contains("gpgsig")
    );

    let prev = preview(&git, &p, ".env").await.unwrap();
    assert_eq!(prev.signed_commits, 1);
    purge(&git, &p, ".env", ".env", None).await.unwrap();
    assert!(
        !out(&git, &p, &["log", "--format=raw"])
            .await
            .contains("gpgsig")
    );
}

// --- Pré-condições ---

async fn assert_blocks(git: &GitCli, p: &Path, expected: PurgeBlocker) {
    let before = refs_map(git, p).await;
    let prev = preview(git, p, ".env").await.unwrap();
    assert!(
        prev.blockers.contains(&expected),
        "{expected:?} em {:?}",
        prev.blockers
    );
    let err = purge(git, p, ".env", ".env", None).await.unwrap_err();
    blocked(&err, expected);
    assert_eq!(refs_map(git, p).await, before, "nada mudou");
    assert_eq!(
        out(git, p, &["for-each-ref", "refs/arauto"]).await,
        "",
        "sem backup"
    );
}

async fn repo_with_env() -> (tempfile::TempDir, GitCli, PathBuf) {
    let (d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "raiz").await;
    commit_file(&git, &p, ".env", SECRET, "adiciona .env").await;
    commit_file(&git, &p, "b.txt", "2\n", "depois").await;
    (d, git, p)
}

#[tokio::test]
async fn dirty_tree_blocks_but_untracked_files_do_not() {
    let (_d, git, p) = repo_with_env().await;
    std::fs::write(p.join("novo.txt"), "solto\n").unwrap();
    assert!(preview(&git, &p, ".env").await.unwrap().blockers.is_empty());
    std::fs::write(p.join("a.txt"), "mudou\n").unwrap();
    assert_blocks(&git, &p, PurgeBlocker::DirtyTree).await;
    git.write(&p, &["add", "a.txt"]).await.unwrap();
    assert_blocks(&git, &p, PurgeBlocker::DirtyTree).await;
}

#[tokio::test]
async fn operation_in_progress_blocks() {
    let (_d, git, p) = repo_with_env().await;
    let sha = out(&git, &p, &["rev-parse", "HEAD"]).await;
    std::fs::write(p.join(".git/MERGE_HEAD"), format!("{sha}\n")).unwrap();
    assert_blocks(&git, &p, PurgeBlocker::OperationInProgress).await;
}

#[tokio::test]
async fn detached_head_blocks() {
    let (_d, git, p) = repo_with_env().await;
    git.write(&p, &["switch", "-q", "--detach", "HEAD~1"])
        .await
        .unwrap();
    assert_blocks(&git, &p, PurgeBlocker::DetachedHead).await;
}

#[tokio::test]
async fn shallow_clone_blocks() {
    let (d, git, p) = repo_with_env().await;
    let clone = d.path().join("raso");
    git.write(
        d.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "1",
            &format!("file://{}", p.display()),
            clone.to_str().unwrap(),
        ],
    )
    .await
    .unwrap();
    config_user(&git, &clone).await;
    let prev = preview(&git, &clone, ".env").await.unwrap();
    assert!(
        prev.blockers.contains(&PurgeBlocker::ShallowClone),
        "{:?}",
        prev.blockers
    );
    blocked(
        &purge(&git, &clone, ".env", ".env", None).await.unwrap_err(),
        PurgeBlocker::ShallowClone,
    );
}

#[tokio::test]
async fn path_not_in_history_and_invalid_paths_block() {
    let (_d, git, p) = repo_with_env().await;
    let prev = preview(&git, &p, "nao-existe.txt").await.unwrap();
    assert_eq!(prev.blockers, [PurgeBlocker::PathNotInHistory]);
    blocked(
        &purge(&git, &p, "nao-existe.txt", "nao-existe.txt", None)
            .await
            .unwrap_err(),
        PurgeBlocker::PathNotInHistory,
    );
    for bad in ["", "../x", "/abs", "-rf", "dir/"] {
        let prev = preview(&git, &p, bad).await.unwrap();
        assert_eq!(prev.blockers, [PurgeBlocker::InvalidPath], "{bad:?}");
        blocked(
            &purge(&git, &p, bad, bad, None).await.unwrap_err(),
            PurgeBlocker::InvalidPath,
        );
    }
}

#[tokio::test]
async fn confirmation_must_match_exactly() {
    let (_d, git, p) = repo_with_env().await;
    for wrong in ["", ".env ", ".ENV", "env", "./.env"] {
        blocked(
            &purge(&git, &p, ".env", wrong, None).await.unwrap_err(),
            PurgeBlocker::ConfirmationMismatch,
        );
    }
    assert!(in_history(&git, &p, ".env").await);
    assert_eq!(out(&git, &p, &["for-each-ref", "refs/arauto"]).await, "");
}

// --- Prévia contra um remoto ---

async fn with_remote() -> (tempfile::TempDir, GitCli, PathBuf, PathBuf) {
    let (d, git, p) = repo_with_env().await;
    let bare = d.path().join("remoto.git");
    git.write(d.path(), &["init", "-q", "--bare", bare.to_str().unwrap()])
        .await
        .unwrap();
    git.write(&p, &["remote", "add", "origin", bare.to_str().unwrap()])
        .await
        .unwrap();
    git.write(&p, &["push", "-q", "-u", "origin", "main"])
        .await
        .unwrap();
    (d, git, p, bare)
}

#[tokio::test]
async fn preview_marks_what_was_already_pushed() {
    let (_d, git, p, _bare) = with_remote().await;
    git.write(&p, &["switch", "-q", "-c", "local"])
        .await
        .unwrap();
    commit_file(&git, &p, "c.txt", "3\n", "so local").await;
    git.write(&p, &["switch", "-q", "main"]).await.unwrap();

    let prev = preview(&git, &p, ".env").await.unwrap();
    assert!(prev.already_pushed);
    assert_eq!(
        prev.affected_commits, 3,
        "2 da main (com o arquivo e o seguinte) + 1 só local"
    );
    assert_eq!(
        prev.pushed_commits, 2,
        "os dois da main afetados já estão no remoto"
    );
    let main = prev.refs.iter().find(|r| r.name == "main").unwrap();
    let local = prev.refs.iter().find(|r| r.name == "local").unwrap();
    assert!(main.pushed && main.remote.as_deref() == Some("origin/main"));
    assert!(!local.pushed && local.remote.is_none());
}

#[tokio::test]
async fn unpushed_file_has_no_force_push_and_remote_refs_are_left_alone() {
    let (d, git, p) = repo_with_env().await;
    let bare = d.path().join("remoto.git");
    git.write(d.path(), &["init", "-q", "--bare", bare.to_str().unwrap()])
        .await
        .unwrap();
    git.write(&p, &["remote", "add", "origin", bare.to_str().unwrap()])
        .await
        .unwrap();
    git.write(&p, &["push", "-q", "origin", "main~2:refs/heads/main"])
        .await
        .unwrap();
    git.write(&p, &["fetch", "-q", "origin"]).await.unwrap();
    let remote_before = out(&git, &p, &["rev-parse", "origin/main"]).await;
    let prev = preview(&git, &p, ".env").await.unwrap();
    assert!(
        !prev.already_pushed,
        "só a raiz foi enviada e ela não tem o arquivo"
    );
    purge(&git, &p, ".env", ".env", None).await.unwrap();
    assert_eq!(
        out(&git, &p, &["rev-parse", "origin/main"]).await,
        remote_before
    );
}

#[tokio::test]
async fn push_branch_uses_lease_one_branch_at_a_time() {
    let (d, git, p, bare) = with_remote().await;
    purge(&git, &p, ".env", ".env", None).await.unwrap();
    let local = out(&git, &p, &["rev-parse", "main"]).await;
    assert_ne!(
        out(&git, &p, &["rev-parse", "origin/main"]).await,
        local,
        "o purge não enviou nada"
    );
    assert_ne!(
        out(
            &git,
            &p,
            &["--git-dir", bare.to_str().unwrap(), "rev-parse", "main"]
        )
        .await,
        local
    );

    push(&git, &p, "origin", "main").await.unwrap();
    assert_eq!(
        out(
            &git,
            &p,
            &["--git-dir", bare.to_str().unwrap(), "rev-parse", "main"]
        )
        .await,
        local
    );
    assert_eq!(out(&git, &p, &["rev-parse", "origin/main"]).await, local);

    // Outra pessoa avança o remoto: o lease recusa e nada é sobrescrito.
    let other = d.path().join("outra");
    git.write(
        d.path(),
        &[
            "clone",
            "-q",
            "-b",
            "main",
            bare.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    )
    .await
    .unwrap();
    config_user(&git, &other).await;
    commit_file(&git, &other, "z.txt", "z\n", "de outra pessoa").await;
    git.write(&other, &["push", "-q", "origin", "main"])
        .await
        .unwrap();
    commit_file(&git, &p, "y.txt", "y\n", "meu").await;
    let err = push(&git, &p, "origin", "main").await.unwrap_err();
    assert_eq!(err.code, ErrorCode::GitFailed, "{err:?}");
    // Nome de remoto ou branch que viraria opção é recusado.
    assert!(push(&git, &p, "--mirror", "main").await.is_err());
    assert!(push(&git, &p, "origin", "--all").await.is_err());
    assert!(push(&git, &p, "naoexiste", "main").await.is_err());
}

// --- Backup, desfazer e limpeza ---

#[tokio::test]
async fn undo_is_blocked_when_a_branch_moved_after_the_rewrite() {
    let (_d, git, p) = repo_with_env().await;
    let res = purge(&git, &p, ".env", ".env", None).await.unwrap();
    commit_file(&git, &p, "novo.txt", "n\n", "trabalho novo").await;
    let moved = refs_map(&git, &p).await;
    blocked(
        &undo(&git, &p, &res.backup).await.unwrap_err(),
        PurgeBlocker::BackupDiverged,
    );
    assert_eq!(refs_map(&git, &p).await, moved);
    assert_eq!(
        backups(&git, &p).await.unwrap().len(),
        1,
        "o backup continua"
    );
    blocked(
        &undo(&git, &p, "19990101-000000").await.unwrap_err(),
        PurgeBlocker::BackupNotFound,
    );
    assert!(undo(&git, &p, "../x").await.is_err());
}

#[tokio::test]
async fn undo_needs_a_clean_tree() {
    let (_d, git, p) = repo_with_env().await;
    let res = purge(&git, &p, ".env", ".env", None).await.unwrap();
    std::fs::write(p.join("a.txt"), "sujo\n").unwrap();
    blocked(
        &undo(&git, &p, &res.backup).await.unwrap_err(),
        PurgeBlocker::DirtyTree,
    );
}

#[tokio::test]
async fn two_purges_in_the_same_second_get_distinct_backups() {
    let (_d, git, p) = repo_with_env().await;
    commit_file(&git, &p, "x.env", SECRET, "outro").await;
    let a = purge(&git, &p, ".env", ".env", None).await.unwrap();
    let b = purge(&git, &p, "x.env", "x.env", None).await.unwrap();
    assert_ne!(a.backup, b.backup);
    let ids: Vec<_> = backups(&git, &p)
        .await
        .unwrap()
        .into_iter()
        .map(|b| b.id)
        .collect();
    assert_eq!(ids.len(), 2);
}

#[tokio::test]
async fn cleanup_deletes_backup_and_old_objects_and_reports_what_still_reaches_the_file() {
    let (_d, git, p, _bare) = with_remote().await;
    let blob = out(&git, &p, &["rev-parse", "HEAD~1:.env"]).await;
    let res = purge(&git, &p, ".env", ".env", None).await.unwrap();
    git.write(&p, &["cat-file", "-e", &blob]).await.unwrap();

    let clean = cleanup(&git, &p, &res.backup, None).await.unwrap();
    assert_eq!(
        clean.remaining,
        ["refs/remotes/origin/main"],
        "o remoto local ainda guarda o arquivo"
    );
    assert!(backups(&git, &p).await.unwrap().is_empty());
    blocked(
        &undo(&git, &p, &res.backup).await.unwrap_err(),
        PurgeBlocker::BackupNotFound,
    );
    // Ainda alcançável pelo remoto: o objeto continua; depois do push, não.
    git.write(&p, &["cat-file", "-e", &blob]).await.unwrap();
    push(&git, &p, "origin", "main").await.unwrap();
    git.write(&p, &["reflog", "expire", "--expire=now", "--all"])
        .await
        .unwrap();
    git.write(&p, &["gc", "-q", "--prune=now"]).await.unwrap();
    assert!(git.write(&p, &["cat-file", "-e", &blob]).await.is_err());
    assert_eq!(
        out(&git, &p, &["log", "--all", "--format=%H", "--", ".env"]).await,
        "",
        "depois do push, nem o remoto local guarda"
    );
    // `git log --all` só acha o arquivo em refs do próprio repositório; sem mais nenhuma, não acha.
    assert_eq!(
        out(&git, &p, &["log", "--all", "--format=%H", "--", ".env"]).await,
        ""
    );
}

#[tokio::test]
async fn push_branch_refuses_a_branch_without_remote_ref() {
    let (_d, git, p, _bare) = with_remote().await;
    git.write(&p, &["switch", "-q", "-c", "so-local"])
        .await
        .unwrap();
    assert!(push(&git, &p, "origin", "so-local").await.is_err());
    assert!(push(&git, &p, "origin", "nao-existe").await.is_err());
}

#[tokio::test]
async fn cleanup_without_remotes_frees_the_secret() {
    let (_d, git, p) = repo_with_env().await;
    let blob = out(&git, &p, &["rev-parse", "HEAD~1:.env"]).await;
    let res = purge(&git, &p, ".env", ".env", None).await.unwrap();
    let clean = cleanup(&git, &p, &res.backup, None).await.unwrap();
    assert!(clean.remaining.is_empty());
    assert!(
        git.write(&p, &["cat-file", "-e", &blob]).await.is_err(),
        "objeto apagado de vez"
    );
    assert_eq!(
        out(&git, &p, &["log", "--all", "--format=%H", "--", ".env"]).await,
        "",
        "git log --all não acha mais"
    );
    assert!(cleanup(&git, &p, &res.backup, None).await.is_err());
}

// --- Atalho e stashes ---

#[tokio::test]
async fn untrack_stops_tracking_and_ignores_without_rewriting() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "raiz").await;
    commit_file(&git, &p, ".env", SECRET, "adiciona").await;
    let head = out(&git, &p, &["rev-parse", "HEAD"]).await;
    untrack(&git, &p, ".env").await.unwrap();
    assert_eq!(std::fs::read_to_string(p.join(".env")).unwrap(), SECRET);
    assert_eq!(
        std::fs::read_to_string(p.join(".gitignore")).unwrap(),
        "/.env\n"
    );
    assert_eq!(
        out(&git, &p, &["rev-parse", "HEAD"]).await,
        head,
        "nada reescrito"
    );
    let st = out(&git, &p, &["status", "--porcelain"]).await;
    assert!(
        st.contains("D  .env") && st.contains("?? .gitignore") && !st.contains("?? .env"),
        "{st}"
    );
    assert!(untrack(&git, &p, "../x").await.is_err());
    assert!(untrack(&git, &p, "nao-rastreado.txt").await.is_err());
}

#[tokio::test]
async fn cleanup_keeps_stashes_and_reports_them_as_still_reaching_the_file() {
    let (_d, git, p) = repo_with_env().await;
    for n in ["um", "dois"] {
        std::fs::write(p.join("a.txt"), format!("{n}\n")).unwrap();
        git.write(&p, &["stash", "-q"]).await.unwrap();
    }
    let res = purge(&git, &p, ".env", ".env", None).await.unwrap();
    let clean = cleanup(&git, &p, &res.backup, None).await.unwrap();
    assert_eq!(clean.remaining, ["refs/stash"], "o stash não é reescrito");
    assert_eq!(
        out(&git, &p, &["stash", "list"]).await.lines().count(),
        2,
        "nenhum stash perdido"
    );
}

#[tokio::test]
async fn preview_reports_stashes() {
    let (_d, git, p) = repo_with_env().await;
    std::fs::write(p.join("a.txt"), "guardar\n").unwrap();
    git.write(&p, &["stash", "-q"]).await.unwrap();
    assert_eq!(preview(&git, &p, ".env").await.unwrap().stashes, 1);
}
