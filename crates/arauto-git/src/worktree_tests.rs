use super::*;
use crate::ops::{commit, init, stage};
use std::path::PathBuf;

fn wt(path: &str) -> Worktree {
    Worktree {
        path: path.to_owned(),
        head: None,
        branch: None,
        bare: false,
        main: false,
        current: false,
        locked: false,
        lock_reason: None,
        prunable: false,
        prune_reason: None,
    }
}

const SHA_A: &str = "1111111111111111111111111111111111111111";
const SHA_B: &str = "2222222222222222222222222222222222222222";

// --- Parser ---

#[test]
fn parse_main_with_branch_and_linked_detached() {
    let out = format!(
        "worktree /r/main\0HEAD {SHA_A}\0branch refs/heads/main\0\0\
         worktree /r/outra\0HEAD {SHA_B}\0detached\0\0"
    );
    let list = parse_porcelain(out.as_bytes());
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].path, "/r/main");
    assert_eq!(list[0].head.as_deref(), Some(SHA_A));
    assert_eq!(list[0].branch.as_deref(), Some("main"));
    assert!(list[0].main);
    assert!(!list[1].main);
    assert_eq!(list[1].path, "/r/outra");
    assert_eq!(list[1].branch, None);
    assert_eq!(list[1].head.as_deref(), Some(SHA_B));
    assert!(!list[0].locked && !list[0].prunable && !list[0].bare);
}

#[test]
fn parse_bare_has_no_head_nor_branch() {
    let list = parse_porcelain(b"worktree /r/bare.git\0bare\0\0");
    assert_eq!(list.len(), 1);
    assert!(list[0].bare);
    assert_eq!(list[0].head, None);
    assert_eq!(list[0].branch, None);
}

#[test]
fn parse_locked_without_and_with_reason() {
    let out = format!(
        "worktree /r/a\0HEAD {SHA_A}\0branch refs/heads/a\0locked\0\0\
         worktree /r/b\0HEAD {SHA_B}\0branch refs/heads/b\0locked em um pendrive\0\0"
    );
    let list = parse_porcelain(out.as_bytes());
    assert!(list[0].locked);
    assert_eq!(list[0].lock_reason, None);
    assert!(list[1].locked);
    assert_eq!(list[1].lock_reason.as_deref(), Some("em um pendrive"));
}

#[test]
fn parse_prunable_with_reason() {
    let out = format!(
        "worktree /r/gone\0HEAD {SHA_A}\0branch refs/heads/x\0\
         prunable gitdir file points to non-existent location\0\0"
    );
    let list = parse_porcelain(out.as_bytes());
    assert!(list[0].prunable);
    assert_eq!(
        list[0].prune_reason.as_deref(),
        Some("gitdir file points to non-existent location")
    );
}

#[test]
fn parse_path_with_space_and_newline_in_z_mode() {
    let out = format!("worktree /r/minha pasta\nnova\0HEAD {SHA_A}\0detached\0\0");
    let list = parse_porcelain(out.as_bytes());
    assert_eq!(list[0].path, "/r/minha pasta\nnova");
}

#[test]
fn parse_without_z_uses_newlines() {
    let out = format!(
        "worktree /r/main\nHEAD {SHA_A}\nbranch refs/heads/feature/x\n\n\
         worktree /r/b\nHEAD {SHA_B}\ndetached\nlocked\n\n"
    );
    let list = parse_porcelain(out.as_bytes());
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].branch.as_deref(), Some("feature/x"));
    assert!(list[1].locked);
    assert_eq!(list[1].branch, None);
}

#[test]
fn parse_empty_output_is_empty_list() {
    assert!(parse_porcelain(b"").is_empty());
    assert!(parse_porcelain(b"\0\0").is_empty());
}

#[test]
fn branch_in_use_ignores_current_worktree() {
    let mut a = wt("/r/a");
    a.branch = Some("main".into());
    a.current = true;
    let mut b = wt("/r/b");
    b.branch = Some("feature".into());
    let list = [a, b];
    assert_eq!(branch_in_use(&list, "feature").unwrap().path, "/r/b");
    assert!(
        branch_in_use(&list, "main").is_none(),
        "é a da própria pasta"
    );
    assert!(branch_in_use(&list, "outra").is_none());
}

// --- Integração: cópia da fixture `linear` em diretório temporário ---

/// `fixtures/gen.sh` roda uma vez por execução; cada teste trabalha numa cópia.
fn linear_copy() -> (tempfile::TempDir, PathBuf) {
    static GENERATED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let base = GENERATED.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let base =
            std::env::temp_dir().join(format!("arauto-worktree-fixtures-{}", std::process::id()));
        let status = std::process::Command::new("bash")
            .arg(root.join("fixtures/gen.sh"))
            .arg(&base)
            .stdout(std::process::Stdio::null())
            .status()
            .expect("bash para gerar fixtures");
        assert!(status.success(), "fixtures/gen.sh falhou");
        base
    });
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("repo");
    copy_dir(&base.join("linear"), &dest);
    (dir, dest)
}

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

async fn git_with_identity(p: &Path) -> GitCli {
    let git = GitCli::discover().await.unwrap();
    for (k, v) in [
        ("user.name", "Ana"),
        ("user.email", "a@e"),
        ("commit.gpgsign", "false"),
    ] {
        git.write(p, &["config", k, v]).await.unwrap();
    }
    git
}

fn canon(p: &Path) -> String {
    std::fs::canonicalize(p).unwrap().display().to_string()
}

/// Barras para frente e sem o prefixo `\\?\` do Windows, para comparar
/// caminhos de textos (o git imprime `C:/x`, o `canonicalize` devolve `\\?\C:\x`).
fn norm(s: &str) -> String {
    s.replace('\\', "/").replace("//?/", "")
}

fn mentions(msg: &str, dir: &Path) -> bool {
    // No Windows, o git pode imprimir o caminho curto (RUNNER~1) e a caixa da
    // unidade varia: tenta o caminho como foi dado e o resolvido, sem caixa.
    let msg = norm(msg).to_lowercase();
    [norm(&canon(dir)), norm(dir.to_str().unwrap())]
        .iter()
        .any(|p| msg.contains(&p.to_lowercase()))
}

fn by_path<'a>(list: &'a [Worktree], p: &Path) -> Option<&'a Worktree> {
    let want = canon(p);
    list.iter().find(|w| {
        std::fs::canonicalize(&w.path)
            .map(|c| c.display().to_string() == want)
            .unwrap_or(false)
    })
}

#[tokio::test]
async fn lists_only_the_main_worktree_of_a_plain_repo() {
    let (_d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let list = list_worktrees(&git, &repo).await.unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].main && list[0].current);
    assert_eq!(list[0].branch.as_deref(), Some("main"));
    assert!(list[0].head.is_some());
}

#[tokio::test]
async fn add_new_branch_lists_it_and_marks_current() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let dest = d.path().join("feature-x");
    add(&git, &repo, &dest, "feature/x", true).await.unwrap();

    assert!(dest.join("file.txt").exists(), "a pasta foi populada");
    let list = list_worktrees(&git, &repo).await.unwrap();
    assert_eq!(list.len(), 2);
    let new = by_path(&list, &dest).expect("worktree nova na lista");
    assert_eq!(new.branch.as_deref(), Some("feature/x"));
    assert!(!new.current && !new.main);
    assert!(by_path(&list, &repo).unwrap().current);

    // Aberta a partir da worktree nova, é ela a atual e a principal é outra.
    let from_new = list_worktrees(&git, &dest).await.unwrap();
    assert!(by_path(&from_new, &dest).unwrap().current);
    let main = by_path(&from_new, &repo).unwrap();
    assert!(main.main && !main.current);
}

#[tokio::test]
async fn add_existing_branch_and_refuse_branch_in_use() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    git.write(&repo, &["branch", "velha"]).await.unwrap();
    let a = d.path().join("velha");
    add(&git, &repo, &a, "velha", false).await.unwrap();
    assert_eq!(
        by_path(&list_worktrees(&git, &repo).await.unwrap(), &a)
            .unwrap()
            .branch
            .as_deref(),
        Some("velha")
    );

    // Em uso na pasta `a`: outra worktree não pode pegar a mesma branch.
    let b = d.path().join("segunda");
    let err = add(&git, &repo, &b, "velha", false).await.unwrap_err();
    assert!(
        mentions(&err.message, &a),
        "a mensagem mostra a pasta em uso: {}",
        err.message
    );
    assert!(err.message.contains("em uso"), "{}", err.message);
    assert!(!b.exists());
}

#[tokio::test]
async fn add_refuses_branch_checked_out_in_the_current_worktree_too() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let err = add(&git, &repo, &d.path().join("dup"), "main", false)
        .await
        .unwrap_err();
    assert!(err.message.contains("em uso"), "{}", err.message);
    assert!(mentions(&err.message, &repo), "{}", err.message);
    assert!(!d.path().join("dup").exists());
}

#[tokio::test]
async fn add_checks_branch_existence() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let err = add(&git, &repo, &d.path().join("a"), "nao-existe", false)
        .await
        .unwrap_err();
    assert!(err.message.contains("não existe"), "{}", err.message);
    let err = add(&git, &repo, &d.path().join("b"), "main", true)
        .await
        .unwrap_err();
    assert!(err.message.contains("já existe"), "{}", err.message);
    assert_eq!(list_worktrees(&git, &repo).await.unwrap().len(), 1);
}

#[tokio::test]
async fn add_rejects_relative_path_and_dash_branch() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    assert!(
        add(&git, &repo, Path::new("relativa"), "x", true)
            .await
            .is_err()
    );
    assert!(
        add(&git, &repo, &d.path().join("y"), "--detach", true)
            .await
            .is_err()
    );
    assert_eq!(list_worktrees(&git, &repo).await.unwrap().len(), 1);
}

#[tokio::test]
async fn add_into_existing_non_empty_folder_fails_clearly() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let dest = d.path().join("ocupada");
    std::fs::create_dir(&dest).unwrap();
    std::fs::write(dest.join("a.txt"), "x").unwrap();
    let err = add(&git, &repo, &dest, "nova", true).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::GitFailed);
    assert!(err.message.contains("já existe"), "{}", err.message);
}

#[tokio::test]
async fn remove_clean_worktree() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let dest = d.path().join("limpa");
    add(&git, &repo, &dest, "limpa", true).await.unwrap();
    remove(&git, &repo, &dest, false).await.unwrap();
    assert!(!dest.exists());
    assert_eq!(list_worktrees(&git, &repo).await.unwrap().len(), 1);
}

#[tokio::test]
async fn remove_dirty_worktree_needs_force() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let dest = d.path().join("suja");
    add(&git, &repo, &dest, "suja", true).await.unwrap();
    std::fs::write(dest.join("novo.txt"), "rascunho").unwrap();

    let err = remove(&git, &repo, &dest, false).await.unwrap_err();
    assert!(
        err.message.contains("alterações"),
        "mensagem clara: {}",
        err.message
    );
    assert!(err.action.is_some(), "diz o que fazer");
    assert!(dest.exists(), "nada foi apagado");

    remove(&git, &repo, &dest, true).await.unwrap();
    assert!(!dest.exists());
}

#[tokio::test]
async fn remove_refuses_main_current_and_unknown_folder() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let dest = d.path().join("outra");
    add(&git, &repo, &dest, "outra", true).await.unwrap();

    // A principal (a aberta, aqui).
    assert!(remove(&git, &repo, &repo, true).await.is_err());
    assert!(repo.exists());
    // Aberto a partir da ligada: nem ela (atual) nem a principal saem.
    assert!(remove(&git, &dest, &dest, true).await.is_err());
    assert!(remove(&git, &dest, &repo, true).await.is_err());
    assert!(dest.exists() && repo.exists());
    // Pasta que não é worktree do repositório.
    let estranha = d.path().join("estranha");
    std::fs::create_dir(&estranha).unwrap();
    assert!(remove(&git, &repo, &estranha, true).await.is_err());
    assert!(estranha.exists());
}

#[tokio::test]
async fn remove_locked_worktree_explains() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let dest = d.path().join("travada");
    add(&git, &repo, &dest, "travada", true).await.unwrap();
    git.write(
        &repo,
        &[
            "worktree",
            "lock",
            "--reason",
            "no pendrive",
            dest.to_str().unwrap(),
        ],
    )
    .await
    .unwrap();
    let list = list_worktrees(&git, &repo).await.unwrap();
    let w = by_path(&list, &dest).unwrap();
    assert!(w.locked);
    assert_eq!(w.lock_reason.as_deref(), Some("no pendrive"));

    // Forçar não basta: o git exige destravar antes, e o app não força a trava.
    for force in [false, true] {
        let err = remove(&git, &repo, &dest, force).await.unwrap_err();
        assert!(err.message.contains("travada"), "{}", err.message);
        assert!(err.message.contains("no pendrive"), "{}", err.message);
        assert!(dest.exists());
    }
}

#[tokio::test]
async fn prune_removes_orphans_and_is_idempotent() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    prune(&git, &repo).await.unwrap(); // nada para limpar
    let dest = d.path().join("orfa");
    add(&git, &repo, &dest, "orfa", true).await.unwrap();
    std::fs::remove_dir_all(&dest).unwrap();

    let list = list_worktrees(&git, &repo).await.unwrap();
    assert!(list.iter().any(|w| w.prunable), "marcada como órfã");
    prune(&git, &repo).await.unwrap();
    let list = list_worktrees(&git, &repo).await.unwrap();
    assert_eq!(list.len(), 1);
    assert!(list.iter().all(|w| !w.prunable));
}

#[tokio::test]
async fn remove_prunable_worktree_works() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let dest = d.path().join("sumiu");
    add(&git, &repo, &dest, "sumiu", true).await.unwrap();
    std::fs::remove_dir_all(&dest).unwrap();
    remove(&git, &repo, &dest, false).await.unwrap();
    assert_eq!(list_worktrees(&git, &repo).await.unwrap().len(), 1);
}

#[tokio::test]
async fn checkout_refuses_branch_checked_out_elsewhere_and_shows_path() {
    let (d, repo) = linear_copy();
    let git = git_with_identity(&repo).await;
    let dest = d.path().join("em-uso");
    add(&git, &repo, &dest, "em-uso", true).await.unwrap();
    git.write(&repo, &["branch", "livre"]).await.unwrap();

    let err = crate::ops::checkout(&git, &repo, "em-uso")
        .await
        .unwrap_err();
    assert!(
        mentions(&err.message, &dest),
        "mostra o caminho: {}",
        err.message
    );
    let head = git
        .read(&repo, &["branch", "--show-current"])
        .await
        .unwrap()
        .stdout_str();
    assert_eq!(head.trim(), "main", "nada mudou");

    crate::ops::checkout(&git, &repo, "livre").await.unwrap();
    let head = git
        .read(&repo, &["branch", "--show-current"])
        .await
        .unwrap()
        .stdout_str();
    assert_eq!(head.trim(), "livre");
}

#[tokio::test]
async fn works_in_a_repo_created_from_scratch() {
    // Repositório novo, sem fixture: a worktree nasce de um HEAD com commit.
    let dir = tempfile::tempdir().unwrap();
    let git = GitCli::discover().await.unwrap();
    let p = dir.path().join("repo");
    init(&git, &p, Some("main")).await.unwrap();
    for (k, v) in [
        ("user.name", "Ana"),
        ("user.email", "a@e"),
        ("commit.gpgsign", "false"),
    ] {
        git.write(&p, &["config", k, v]).await.unwrap();
    }
    std::fs::write(p.join("a.txt"), "1\n").unwrap();
    stage(&git, &p, &["a.txt".to_owned()]).await.unwrap();
    commit(&git, &p, "um", false, None, true, None)
        .await
        .unwrap();
    let dest = dir.path().join("wt");
    add(&git, &p, &dest, "wt", true).await.unwrap();
    assert_eq!(list_worktrees(&git, &p).await.unwrap().len(), 2);
}
