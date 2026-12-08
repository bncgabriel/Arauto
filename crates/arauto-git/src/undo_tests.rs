use super::*;
use crate::ops::{commit, create_branch, init, merge, stage};
use std::path::PathBuf;

async fn setup() -> (tempfile::TempDir, GitCli, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let git = GitCli::discover().await.unwrap();
    let p = dir.path().join("repo");
    init(&git, &p, None).await.unwrap();
    for (k, v) in [
        ("user.name", "Ana"),
        ("user.email", "a@e"),
        ("commit.gpgsign", "false"),
    ] {
        git.write(&p, &["config", k, v]).await.unwrap();
    }
    git.write(&p, &["switch", "-q", "-c", "main"])
        .await
        .unwrap();
    (dir, git, p)
}

async fn commit_file(git: &GitCli, p: &Path, file: &str, content: &str, msg: &str) {
    std::fs::write(p.join(file), content).unwrap();
    stage(git, p, &[file.to_owned()]).await.unwrap();
    commit(git, p, msg, false, None, true, None).await.unwrap();
}

async fn out(git: &GitCli, p: &Path, args: &[&str]) -> String {
    git.read(p, args)
        .await
        .unwrap()
        .stdout_str()
        .trim()
        .to_owned()
}

/// Faz a operação e devolve o estado antes e depois, como o app grava.
async fn around<F, Fut>(git: &GitCli, p: &Path, op: F) -> (RefState, RefState)
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let before = snapshot(git, p).await.unwrap();
    op().await;
    let after = snapshot(git, p).await.unwrap();
    (before, after)
}

#[tokio::test]
async fn undo_commit_keeps_changes_staged_and_redo_restores() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "um").await;
    let (before, after) = around(&git, &p, || commit_file(&git, &p, "a.txt", "2\n", "dois")).await;

    restore(&git, &p, &after, &before, UndoMode::Soft)
        .await
        .unwrap();
    assert_eq!(out(&git, &p, &["log", "-1", "--format=%s"]).await, "um");
    // A mudança do commit desfeito volta ao stage.
    assert_eq!(
        out(&git, &p, &["diff", "--cached", "--name-only"]).await,
        "a.txt"
    );
    assert_eq!(std::fs::read_to_string(p.join("a.txt")).unwrap(), "2\n");

    restore(&git, &p, &before, &after, UndoMode::Soft)
        .await
        .unwrap();
    assert_eq!(out(&git, &p, &["log", "-1", "--format=%s"]).await, "dois");
    assert_eq!(out(&git, &p, &["status", "--porcelain"]).await, "");
}

#[tokio::test]
async fn undo_first_commit_removes_branch_and_keeps_index() {
    let (_d, git, p) = setup().await;
    let (before, after) = around(&git, &p, || commit_file(&git, &p, "a.txt", "1\n", "um")).await;
    restore(&git, &p, &after, &before, UndoMode::Soft)
        .await
        .unwrap();
    assert!(
        git.read(&p, &["rev-parse", "--verify", "-q", "HEAD"])
            .await
            .is_err()
    );
    assert_eq!(
        out(&git, &p, &["diff", "--cached", "--name-only"]).await,
        "a.txt"
    );
}

#[tokio::test]
async fn undo_create_and_switch_branch() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "um").await;
    let (before, after) = around(&git, &p, || async {
        create_branch(&git, &p, "nova", "HEAD", true).await.unwrap();
    })
    .await;
    assert_eq!(out(&git, &p, &["branch", "--show-current"]).await, "nova");

    restore(&git, &p, &after, &before, UndoMode::Keep)
        .await
        .unwrap();
    assert_eq!(out(&git, &p, &["branch", "--show-current"]).await, "main");
    assert_eq!(out(&git, &p, &["branch", "--list", "nova"]).await, "");

    restore(&git, &p, &before, &after, UndoMode::Keep)
        .await
        .unwrap();
    assert_eq!(out(&git, &p, &["branch", "--show-current"]).await, "nova");
}

#[tokio::test]
async fn undo_merge_moves_branch_and_tree_back() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "um").await;
    create_branch(&git, &p, "lado", "HEAD", true).await.unwrap();
    commit_file(&git, &p, "b.txt", "b\n", "lado").await;
    git.write(&p, &["switch", "-q", "main"]).await.unwrap();
    commit_file(&git, &p, "c.txt", "c\n", "principal").await;

    let (before, after) = around(&git, &p, || async {
        merge(&git, &p, "lado").await.unwrap();
    })
    .await;
    assert!(p.join("b.txt").exists());

    restore(&git, &p, &after, &before, UndoMode::Keep)
        .await
        .unwrap();
    assert_eq!(
        out(&git, &p, &["log", "-1", "--format=%s"]).await,
        "principal"
    );
    assert!(!p.join("b.txt").exists());
}

#[tokio::test]
async fn refuses_when_repo_changed_outside() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "um").await;
    let (before, after) = around(&git, &p, || commit_file(&git, &p, "a.txt", "2\n", "dois")).await;
    // Commit feito fora do app depois da operação.
    commit_file(&git, &p, "a.txt", "3\n", "tres").await;
    assert!(
        restore(&git, &p, &after, &before, UndoMode::Soft)
            .await
            .is_err()
    );
    assert_eq!(out(&git, &p, &["log", "-1", "--format=%s"]).await, "tres");
}

fn state(head: &str, refs: &[(&str, &str)]) -> RefState {
    RefState {
        head: Head::Branch(head.to_owned()),
        refs: refs
            .iter()
            .map(|(r, s)| ((*r).to_owned(), (*s).to_owned()))
            .collect(),
    }
}

#[test]
fn record_pushes_shifts_and_clears() {
    let a = state("refs/heads/main", &[("refs/heads/main", "a")]);
    let b = state("refs/heads/main", &[("refs/heads/main", "b")]);
    let c = state("refs/heads/main", &[("refs/heads/main", "c")]);
    let mut h = UndoHistory::default();
    h.record("Commit", UndoMode::Soft, a.clone(), b.clone(), false);
    h.record("Commit", UndoMode::Soft, b.clone(), c.clone(), false);
    assert_eq!(h.state().undo.as_deref(), Some("Commit"));
    h.shift(false);
    assert_eq!(h.state().redo.as_deref(), Some("Commit"));
    assert_eq!(h.peek(false).unwrap().after, b);

    // Operação nova apaga o refazer.
    h.record("Merge", UndoMode::Keep, b.clone(), c.clone(), false);
    assert_eq!(h.state().redo, None);
    assert_eq!(h.state().undo.as_deref(), Some("Merge"));

    // Sem mudança: nada a registrar.
    h.record("Fetch", UndoMode::Keep, c.clone(), c.clone(), false);
    assert_eq!(h.state().undo.as_deref(), Some("Merge"));

    // Mudou por fora: o histórico antigo some.
    h.record("Commit", UndoMode::Soft, a.clone(), b.clone(), false);
    h.shift(false);
    assert_eq!(h.state().undo, None);
}

#[test]
fn record_joins_continued_operation() {
    let a = state("refs/heads/main", &[("refs/heads/main", "a")]);
    let b = state("refs/heads/main", &[("refs/heads/main", "b")]);
    let c = state("refs/heads/main", &[("refs/heads/main", "c")]);
    let mut h = UndoHistory::default();
    h.record("Rebase", UndoMode::Keep, a.clone(), b.clone(), false);
    h.record("Continuar", UndoMode::Keep, b.clone(), c.clone(), true);
    let top = h.peek(false).unwrap();
    assert_eq!(
        (top.label.as_str(), &top.before, &top.after),
        ("Rebase", &a, &c)
    );

    // Abortar voltando ao início desfaz a entrada inteira.
    h.record("Abortar", UndoMode::Keep, c.clone(), a.clone(), true);
    assert_eq!(h.state().undo, None);
}

#[test]
fn keeps_at_most_fifty_entries() {
    let mut h = UndoHistory::default();
    for i in 0..60 {
        let a = state("refs/heads/main", &[("refs/heads/main", &i.to_string())]);
        let b = state(
            "refs/heads/main",
            &[("refs/heads/main", &(i + 1).to_string())],
        );
        h.record("Commit", UndoMode::Soft, a, b, false);
    }
    let mut n = 0;
    while h.peek(false).is_some() {
        h.shift(false);
        n += 1;
    }
    assert_eq!(n, 50);
}

#[tokio::test]
async fn refuses_branch_name_that_looks_like_an_option() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1", "um").await;
    // Ref criada à mão em .git: o git não deixaria criar com `branch`.
    let sha = out(&git, &p, &["rev-parse", "HEAD"]).await;
    std::fs::write(p.join(".git/refs/heads/--orphan=x"), format!("{sha}\n")).unwrap();
    let mut to = snapshot(&git, &p).await.unwrap();
    to.head = Head::Branch("refs/heads/--orphan=x".into());
    let err = restore(
        &git,
        &p,
        &snapshot(&git, &p).await.unwrap(),
        &to,
        UndoMode::Keep,
    )
    .await
    .unwrap_err();
    assert!(err.message.contains("inválido"), "{}", err.message);
    assert_eq!(
        out(&git, &p, &["symbolic-ref", "HEAD"]).await,
        "refs/heads/main"
    );
}
