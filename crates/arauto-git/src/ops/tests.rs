use super::*;
use crate::refs::{RefKind, git_dir, list_refs, list_stashes, pending_op};
use crate::status::status;
use arauto_core::{JobKind, JobQueue};
use std::path::PathBuf;

/// Operação de rede usada no teste: recebe git, caminho e contexto do job.
type NetOp =
    fn(
        GitCli,
        PathBuf,
        JobContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), AppError>> + Send>>;

async fn setup() -> (tempfile::TempDir, GitCli, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let git = GitCli::discover().await.unwrap();
    let p = dir.path().join("repo");
    init(&git, &p, None).await.unwrap();
    for (k, v) in [
        ("user.name", "Ana"),
        ("user.email", "a@e"),
        ("commit.gpgsign", "false"),
        ("init.defaultBranch", "main"),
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

async fn head_subject(git: &GitCli, p: &Path) -> String {
    git.read(p, &["log", "-1", "--format=%s"])
        .await
        .unwrap()
        .stdout_str()
        .trim()
        .to_owned()
}

#[tokio::test]
async fn commit_settings_read_signing_and_hook() {
    let (_d, git, p) = setup().await;
    let s = commit_settings(&git, &p).await.unwrap();
    assert!(!s.pre_commit_hook);
    git.write(&p, &["config", "commit.gpgsign", "true"])
        .await
        .unwrap();
    git.write(&p, &["config", "gpg.format", "ssh"])
        .await
        .unwrap();
    let hooks = p.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    std::fs::write(hooks.join("pre-commit"), "#!/bin/sh\nexit 0\n").unwrap();
    let s = commit_settings(&git, &p).await.unwrap();
    assert!(s.sign);
    assert_eq!(s.sign_format, "ssh");
    assert!(s.pre_commit_hook);
}

#[tokio::test]
async fn commit_amend_branch_and_checkout() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "primeiro").await;
    assert!(
        commit(&git, &p, "   ", false, None, true, None)
            .await
            .is_err(),
        "mensagem vazia"
    );

    commit(
        &git,
        &p,
        "primeiro (corrigido)\n\ncorpo",
        true,
        Some(false),
        true,
        None,
    )
    .await
    .unwrap();
    assert_eq!(head_subject(&git, &p).await, "primeiro (corrigido)");
    assert_eq!(
        last_message(&git, &p).await.unwrap(),
        "primeiro (corrigido)\n\ncorpo"
    );

    create_branch(&git, &p, "feature", "HEAD", true)
        .await
        .unwrap();
    assert_eq!(
        status(&git, &p).await.unwrap().branch.as_deref(),
        Some("feature")
    );
    rename_branch(&git, &p, "feature", "feature-x")
        .await
        .unwrap();
    checkout(&git, &p, "main").await.unwrap();
    delete_branch(&git, &p, "feature-x", false).await.unwrap();
    assert!(
        checkout(&git, &p, "--orphan").await.is_err(),
        "nome que parece opção"
    );

    let refs = list_refs(&git, &p).await.unwrap();
    assert_eq!(refs.iter().filter(|r| r.kind == RefKind::Local).count(), 1);
}

#[tokio::test]
async fn stage_unstage_discard_and_ignore() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "base").await;
    std::fs::write(p.join("a.txt"), "2\n").unwrap();
    std::fs::write(p.join("novo.txt"), "x\n").unwrap();

    stage(&git, &p, &["a.txt".into()]).await.unwrap();
    assert!(
        status(&git, &p)
            .await
            .unwrap()
            .files
            .iter()
            .any(|f| f.path == "a.txt" && f.staged.is_some())
    );
    unstage(&git, &p, &["a.txt".into()]).await.unwrap();
    discard(&git, &p, &["a.txt".into()], &["novo.txt".into()])
        .await
        .unwrap();
    assert!(status(&git, &p).await.unwrap().files.is_empty());
    assert_eq!(std::fs::read_to_string(p.join("a.txt")).unwrap(), "1\n");

    ignore(&p, "*.log").await.unwrap();
    ignore(&p, "*.log").await.unwrap();
    assert_eq!(
        std::fs::read_to_string(p.join(".gitignore")).unwrap(),
        "*.log\n"
    );
}

#[tokio::test]
async fn unstage_works_before_the_first_commit() {
    let (_d, git, p) = setup().await;
    std::fs::write(p.join("a.txt"), "1\n").unwrap();
    stage(&git, &p, &["a.txt".into()]).await.unwrap();
    unstage(&git, &p, &["a.txt".into()]).await.unwrap();
    let st = status(&git, &p).await.unwrap();
    assert_eq!(st.files[0].staged, None);
}

#[tokio::test]
async fn merge_conflict_is_detected_and_aborted() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "f.txt", "base\n", "base").await;
    create_branch(&git, &p, "outra", "HEAD", true)
        .await
        .unwrap();
    commit_file(&git, &p, "f.txt", "deles\n", "deles").await;
    checkout(&git, &p, "main").await.unwrap();
    commit_file(&git, &p, "f.txt", "nosso\n", "nosso").await;

    let err = merge(&git, &p, "outra").await.unwrap_err();
    assert!(
        err.message.contains("CONFLICT") || err.message.contains("conflict"),
        "{}",
        err.message
    );
    let gd = git_dir(&git, &p).await.unwrap();
    assert_eq!(pending_op(&gd), Some(PendingOp::Merge));
    assert!(
        status(&git, &p)
            .await
            .unwrap()
            .files
            .iter()
            .any(|f| f.conflicted)
    );

    resolve_pending(&git, &p, PendingOp::Merge, true)
        .await
        .unwrap();
    assert_eq!(pending_op(&gd), None);
    assert_eq!(std::fs::read_to_string(p.join("f.txt")).unwrap(), "nosso\n");
}

#[tokio::test]
async fn conflict_resolved_then_continue() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "f.txt", "base\n", "base").await;
    create_branch(&git, &p, "outra", "HEAD", true)
        .await
        .unwrap();
    commit_file(&git, &p, "f.txt", "deles\n", "deles").await;
    checkout(&git, &p, "main").await.unwrap();
    commit_file(&git, &p, "f.txt", "nosso\n", "nosso").await;
    assert!(merge(&git, &p, "outra").await.is_err());

    std::fs::write(p.join("f.txt"), "resolvido\n").unwrap();
    stage(&git, &p, &["f.txt".into()]).await.unwrap();
    resolve_pending(&git, &p, PendingOp::Merge, false)
        .await
        .unwrap();
    assert_eq!(pending_op(&git_dir(&git, &p).await.unwrap()), None);
    assert!(
        head_subject(&git, &p)
            .await
            .starts_with("Merge branch 'outra'")
    );
}

#[tokio::test]
async fn remote_urls_lists_names_and_urls() {
    let (_d, git, p) = setup().await;
    assert!(remote_urls(&git, &p).await.unwrap().is_empty());
    git.write(
        &p,
        &["remote", "add", "origin", "https://github.com/a/b.git"],
    )
    .await
    .unwrap();
    git.write(
        &p,
        &["remote", "add", "outro.nome", "git@gitlab.com:c/d.git"],
    )
    .await
    .unwrap();
    assert_eq!(
        remote_urls(&git, &p).await.unwrap(),
        [
            ("origin".to_owned(), "https://github.com/a/b.git".to_owned()),
            ("outro.nome".to_owned(), "git@gitlab.com:c/d.git".to_owned()),
        ]
    );
}

#[tokio::test]
async fn commit_stats_count_files_and_lines_including_merges() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n2\n", "base").await;
    create_branch(&git, &p, "f", "HEAD", true).await.unwrap();
    commit_file(&git, &p, "b.txt", "x\n", "na f").await;
    checkout(&git, &p, "main").await.unwrap();
    commit_file(&git, &p, "a.txt", "1\n3\n", "na main").await;
    merge_into(&git, &p, "main", "f", true).await.unwrap();
    let ids: Vec<String> = git
        .read(&p, &["rev-list", "--topo-order", "HEAD"])
        .await
        .unwrap()
        .stdout_str()
        .lines()
        .map(str::to_owned)
        .collect();
    let stats = crate::diff::commit_stats(&git, &p, &ids).await.unwrap();
    assert_eq!(stats.len(), ids.len());
    let by_id = |i: usize| stats.iter().find(|s| s.id == ids[i]).unwrap();
    // Merge contra o primeiro pai: traz o b.txt da branch f.
    assert_eq!((by_id(0).files, by_id(0).additions), (1, 1));
    // Raiz: tudo é adição.
    let root = by_id(ids.len() - 1);
    assert_eq!((root.files, root.additions, root.deletions), (1, 2, 0));
    assert!(
        crate::diff::commit_stats(&git, &p, &["--help".into()])
            .await
            .is_err()
    );
}

#[tokio::test]
async fn merge_into_switches_and_creates_merge_commit() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "base").await;
    create_branch(&git, &p, "feature/teste", "HEAD", true)
        .await
        .unwrap();
    commit_file(&git, &p, "b.txt", "1\n", "na feature").await;

    // Estando na feature, arrasta a feature sobre a main.
    merge_into(&git, &p, "main", "feature/teste", true)
        .await
        .unwrap();
    let st = status(&git, &p).await.unwrap();
    assert_eq!(st.branch.as_deref(), Some("main"));
    let parents = git
        .read(&p, &["rev-list", "--parents", "-n", "1", "HEAD"])
        .await
        .unwrap()
        .stdout_str()
        .split_whitespace()
        .count();
    assert_eq!(
        parents, 3,
        "commit de merge com dois pais, mesmo podendo avançar direto"
    );
    assert_eq!(head_subject(&git, &p).await, "Merge branch 'feature/teste'");
}

#[tokio::test]
async fn merge_into_refuses_to_switch_with_uncommitted_changes() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "base").await;
    create_branch(&git, &p, "feature", "HEAD", true)
        .await
        .unwrap();
    commit_file(&git, &p, "b.txt", "1\n", "na feature").await;
    std::fs::write(p.join("a.txt"), "editado\n").unwrap();

    let err = merge_into(&git, &p, "main", "feature", true)
        .await
        .unwrap_err();
    assert!(err.message.contains("não commitadas"), "{}", err.message);
    let st = status(&git, &p).await.unwrap();
    assert_eq!(
        st.branch.as_deref(),
        Some("feature"),
        "não deveria ter trocado"
    );

    // Arquivo novo não rastreado não impede.
    std::fs::write(p.join("a.txt"), "1\n").unwrap();
    std::fs::write(p.join("novo.txt"), "x\n").unwrap();
    merge_into(&git, &p, "main", "feature", false)
        .await
        .unwrap();
    assert!(merge_into(&git, &p, "main", "main", false).await.is_err());
}

#[tokio::test]
async fn rebase_cherry_pick_revert_and_reset() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "a\n", "a").await;
    create_branch(&git, &p, "topico", "HEAD", true)
        .await
        .unwrap();
    commit_file(&git, &p, "t.txt", "t\n", "no tópico").await;
    checkout(&git, &p, "main").await.unwrap();
    commit_file(&git, &p, "b.txt", "b\n", "na main").await;

    checkout(&git, &p, "topico").await.unwrap();
    rebase(&git, &p, "main").await.unwrap();
    let log = git
        .read(&p, &["log", "--format=%s"])
        .await
        .unwrap()
        .stdout_str();
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        ["no tópico", "na main", "a"]
    );

    checkout(&git, &p, "main").await.unwrap();
    cherry_pick(&git, &p, "topico").await.unwrap();
    assert_eq!(head_subject(&git, &p).await, "no tópico");
    revert(&git, &p, "HEAD").await.unwrap();
    assert!(head_subject(&git, &p).await.starts_with("Revert"));
    reset(&git, &p, "HEAD~2", ResetMode::Hard).await.unwrap();
    assert_eq!(head_subject(&git, &p).await, "na main");
}

#[tokio::test]
async fn stash_and_tags() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "base").await;
    std::fs::write(p.join("a.txt"), "2\n").unwrap();
    std::fs::write(p.join("solto.txt"), "x\n").unwrap();
    stash_push(&git, &p, "guardado", true).await.unwrap();
    assert!(status(&git, &p).await.unwrap().files.is_empty());
    let stashes = list_stashes(&git, &p).await.unwrap();
    assert_eq!(stashes.len(), 1);
    assert!(stashes[0].message.contains("guardado"));
    stash_action(&git, &p, 0, StashAction::Pop).await.unwrap();
    assert_eq!(status(&git, &p).await.unwrap().files.len(), 2);
    assert!(list_stashes(&git, &p).await.unwrap().is_empty());

    create_tag(&git, &p, "v1", "HEAD", "").await.unwrap();
    create_tag(&git, &p, "v2", "HEAD", "anotada").await.unwrap();
    let tags: Vec<_> = list_refs(&git, &p)
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.kind == RefKind::Tag)
        .collect();
    assert_eq!(tags.len(), 2);
    assert_eq!(
        tags[0].target, tags[1].target,
        "tag anotada aponta para o mesmo commit"
    );
    delete_tag(&git, &p, "v1").await.unwrap();
}

#[tokio::test]
async fn push_fetch_pull_against_local_remote() {
    let (d, git, p) = setup().await;
    let bare = d.path().join("remoto.git");
    git.write(
        d.path(),
        &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()],
    )
    .await
    .unwrap();
    git.write(&p, &["remote", "add", "origin", bare.to_str().unwrap()])
        .await
        .unwrap();
    commit_file(&git, &p, "a.txt", "1\n", "base").await;

    let q = JobQueue::new();
    let job = |f: NetOp| {
        let (git, p) = (git.clone(), p.clone());
        q.submit("repo", JobKind::Write, "rede", move |ctx| f(git, p, ctx))
            .1
    };

    job(|g, p, c| Box::pin(async move { push(&g, &p, "main", Some("origin"), false, &c).await }))
        .await
        .unwrap()
        .unwrap();
    let st = status(&git, &p).await.unwrap();
    assert_eq!(st.upstream.as_deref(), Some("origin/main"));

    // Outro clone avança o remoto; fetch mostra "atrás 1" e pull traz o commit.
    let other = d.path().join("outro");
    let q2 = JobQueue::new();
    let (url, other2, git2) = (
        bare.to_str().unwrap().to_owned(),
        other.clone(),
        git.clone(),
    );
    q2.submit("x", JobKind::Write, "clone", move |c| async move {
        clone(&git2, &url, &other2, CloneOptions::default(), &c).await
    })
    .1
    .await
    .unwrap()
    .unwrap();
    for (k, v) in [
        ("user.name", "Bia"),
        ("user.email", "b@e"),
        ("commit.gpgsign", "false"),
    ] {
        git.write(&other, &["config", k, v]).await.unwrap();
    }
    commit_file(&git, &other, "b.txt", "2\n", "do outro").await;
    git.write(&other, &["push", "-q"]).await.unwrap();

    job(|g, p, c| Box::pin(async move { fetch(&g, &p, true, &c).await }))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(status(&git, &p).await.unwrap().behind, 1);
    job(|g, p, c| Box::pin(async move { pull(&g, &p, &c).await }))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(head_subject(&git, &p).await, "do outro");
    assert_eq!(remotes(&git, &p).await.unwrap(), ["origin"]);
}

/// Nomes de arquivo com sintaxe de pathspec só podem afetar o próprio arquivo.
#[cfg(unix)]
#[tokio::test]
async fn paths_are_literal_not_globs() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "base").await;
    std::fs::write(p.join("*"), "x\n").unwrap();
    std::fs::write(p.join("outro.txt"), "y\n").unwrap();
    std::fs::write(p.join("a.txt"), "2\n").unwrap();

    stage(&git, &p, &["*".into()]).await.unwrap();
    let st = status(&git, &p).await.unwrap();
    let staged: Vec<_> = st
        .files
        .iter()
        .filter(|f| f.staged.is_some())
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(staged, ["*"], "stage de `*` não pode pegar outros arquivos");
    unstage(&git, &p, &["*".into()]).await.unwrap();

    discard(&git, &p, &[], &["*".into()]).await.unwrap();
    assert!(!p.join("*").exists());
    assert!(
        p.join("outro.txt").exists(),
        "descartar `*` não pode apagar outros arquivos"
    );
    assert_eq!(std::fs::read_to_string(p.join("a.txt")).unwrap(), "2\n");

    let d = crate::diff::file_diff(&git, &p, "outro.txt", false, true)
        .await
        .unwrap();
    assert_eq!(d.path, "outro.txt");
}

#[tokio::test]
async fn clone_picks_branch_and_cleans_up_on_failure() {
    let (d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "um").await;
    git.write(&p, &["branch", "outra"]).await.unwrap();
    let url = format!("file://{}", p.display());

    let dest = d.path().join("com-branch");
    let (git2, dest2, url2) = (git.clone(), dest.clone(), url.clone());
    let opts = CloneOptions {
        branch: Some("outra".into()),
        ..CloneOptions::default()
    };
    JobQueue::new()
        .submit("x", JobKind::Write, "clone", move |c| async move {
            clone(&git2, &url2, &dest2, opts, &c).await
        })
        .1
        .await
        .unwrap()
        .unwrap();
    let head = git
        .read(&dest, &["symbolic-ref", "--short", "HEAD"])
        .await
        .unwrap()
        .stdout_str()
        .trim()
        .to_owned();
    assert_eq!(head, "outra");

    // Branch que não existe: o clone falha e a pasta nova some.
    let dest = d.path().join("falhou");
    let (git2, dest2) = (git.clone(), dest.clone());
    let opts = CloneOptions {
        branch: Some("nao-existe".into()),
        ..CloneOptions::default()
    };
    let result = JobQueue::new()
        .submit("x", JobKind::Write, "clone", move |c| async move {
            clone(&git2, &url, &dest2, opts, &c).await
        })
        .1
        .await
        .unwrap();
    assert!(result.is_err());
    assert!(!dest.exists());
}

#[tokio::test]
async fn shallow_clone_brings_only_the_last_commit() {
    let (d, git, p) = setup().await;
    commit_file(&git, &p, "a.txt", "1\n", "um").await;
    commit_file(&git, &p, "a.txt", "2\n", "dois").await;
    let dest = d.path().join("raso");
    // Clone local ignora --depth; com file:// ele vale.
    let url = format!("file://{}", p.display());
    let (git2, dest2) = (git.clone(), dest.clone());
    let opts = CloneOptions {
        shallow: true,
        ..CloneOptions::default()
    };
    JobQueue::new()
        .submit("x", JobKind::Write, "clone", move |c| async move {
            clone(&git2, &url, &dest2, opts, &c).await
        })
        .1
        .await
        .unwrap()
        .unwrap();
    let count = git
        .read(&dest, &["rev-list", "--count", "HEAD"])
        .await
        .unwrap()
        .stdout_str()
        .trim()
        .to_owned();
    assert_eq!(count, "1");
}

#[tokio::test]
async fn conflict_file_is_read_and_resolved_inside_the_repo() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "base.txt", "x\n", "outro arquivo").await;
    commit_file(&git, &p, "a.txt", "base\n", "base").await;
    git.write(&p, &["switch", "-q", "-c", "outra"])
        .await
        .unwrap();
    commit_file(&git, &p, "a.txt", "deles\n", "deles").await;
    git.write(&p, &["switch", "-q", "main"]).await.unwrap();
    commit_file(&git, &p, "a.txt", "nossa\n", "nossa").await;
    assert!(git.write(&p, &["merge", "outra"]).await.is_err());

    let text = read_conflicted(&git, &p, "a.txt").await.unwrap();
    assert!(text.contains("<<<<<<<") && text.contains("nossa") && text.contains("deles"));
    // Só arquivos em conflito: nada fora do repositório, nada em .git.
    assert!(read_conflicted(&git, &p, "../fora.txt").await.is_err());
    assert!(read_conflicted(&git, &p, "/etc/passwd").await.is_err());
    assert!(read_conflicted(&git, &p, "base.txt").await.is_err());
    assert!(
        write_resolution(&git, &p, ".git/hooks/pre-commit", "#!/bin/sh\n")
            .await
            .is_err()
    );
    assert!(
        write_resolution(&git, &p, ".GIT/config", "x")
            .await
            .is_err()
    );
    assert!(!p.join(".git/hooks/pre-commit").exists());

    write_resolution(&git, &p, "a.txt", "nossa\ndeles\n")
        .await
        .unwrap();
    let status = git
        .read(&p, &["diff", "--name-only", "--diff-filter=U"])
        .await
        .unwrap()
        .stdout_str();
    assert!(status.trim().is_empty(), "sem conflitos pendentes");
    assert_eq!(
        std::fs::read_to_string(p.join("a.txt")).unwrap(),
        "nossa\ndeles\n"
    );
}

#[tokio::test]
async fn interactive_rebase_reorders_drops_rewords_and_fixes_up() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "base.txt", "b\n", "base").await;
    git.write(&p, &["switch", "-q", "-c", "feat"])
        .await
        .unwrap();
    commit_file(&git, &p, "a.txt", "a\n", "um").await;
    commit_file(&git, &p, "b.txt", "b\n", "dois").await;
    commit_file(&git, &p, "a.txt", "a2\n", "ajuste do um").await;
    commit_file(&git, &p, "c.txt", "c\n", "debug").await;

    let plan = rebase_plan(&git, &p, "main").await.unwrap();
    let subjects: Vec<_> = plan.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(subjects, ["um", "dois", "ajuste do um", "debug"]);
    let sha = |i: usize| plan[i].sha.clone();
    let step = |i: usize, action, message: Option<&str>| RebaseStep {
        sha: sha(i),
        action,
        message: message.map(str::to_owned),
    };

    // Caminho com quebra de linha viraria um comando novo no todo: recusado.
    let odd = _d.path().join("repo\nexec touch pwned");
    std::fs::rename(&p, &odd).unwrap();
    let err = rebase_interactive(
        &git,
        &odd,
        "main",
        &(0..4)
            .map(|i| step(i, RebaseAction::Reword, Some("x")))
            .collect::<Vec<_>>(),
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("quebras de linha"), "{err}");
    std::fs::rename(&odd, &p).unwrap();

    // Lista que não bate com o plano é recusada.
    assert!(
        rebase_interactive(&git, &p, "main", &[step(0, RebaseAction::Pick, None)])
            .await
            .is_err()
    );
    // Juntar no primeiro também.
    let bad = [
        step(2, RebaseAction::Fixup, None),
        step(0, RebaseAction::Pick, None),
        step(1, RebaseAction::Pick, None),
        step(3, RebaseAction::Pick, None),
    ];
    assert!(rebase_interactive(&git, &p, "main", &bad).await.is_err());

    let steps = [
        step(0, RebaseAction::Reword, Some("primeiro: um")),
        step(2, RebaseAction::Fixup, None),
        step(1, RebaseAction::Pick, None),
        step(3, RebaseAction::Drop, None),
    ];
    rebase_interactive(&git, &p, "main", &steps).await.unwrap();

    let log = git
        .read(&p, &["log", "--format=%s", "main..HEAD"])
        .await
        .unwrap()
        .stdout_str();
    assert_eq!(log.lines().collect::<Vec<_>>(), ["dois", "primeiro: um"]);
    assert_eq!(std::fs::read_to_string(p.join("a.txt")).unwrap(), "a2\n");
    assert!(!p.join("c.txt").exists());
    let git_dir = git_dir(&git, &p).await.unwrap();
    assert!(!git_dir.join("arauto-rebase").exists());
    assert!(!git_dir.join("rebase-merge").exists());
}

#[tokio::test]
async fn init_with_chosen_branch() {
    let dir = tempfile::tempdir().unwrap();
    let git = GitCli::discover().await.unwrap();
    let p = dir.path().join("novo");
    init(&git, &p, Some("trunk")).await.unwrap();
    let head = git.read(&p, &["symbolic-ref", "HEAD"]).await.unwrap();
    assert_eq!(head.stdout_str().trim(), "refs/heads/trunk");
    assert!(
        init(&git, &dir.path().join("x"), Some("a..b"))
            .await
            .is_err()
    );
    assert!(init(&git, &dir.path().join("y"), Some("-b")).await.is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn commit_can_skip_hooks() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, git, p) = setup().await;
    let hook = p.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(p.join("a.txt"), "1").unwrap();
    stage(&git, &p, &["a.txt".to_owned()]).await.unwrap();
    assert!(
        commit(&git, &p, "barrado", false, None, true, None)
            .await
            .is_err()
    );
    commit(&git, &p, "sem hooks", false, None, false, None)
        .await
        .unwrap();
    assert_eq!(head_subject(&git, &p).await, "sem hooks");
}

#[tokio::test]
async fn commit_uses_profile_identity_without_touching_config() {
    let (_d, git, p) = setup().await;
    std::fs::write(p.join("a.txt"), "1").unwrap();
    stage(&git, &p, &["a.txt".to_owned()]).await.unwrap();
    let id = CommitIdentity {
        name: "Bia Trabalho".into(),
        email: "bia@empresa.dev".into(),
        sign_format: Some("ssh".into()),
        signing_key: Some("/tmp/chave.pub".into()),
    };
    commit(&git, &p, "pelo perfil", false, Some(false), true, Some(&id))
        .await
        .unwrap();
    let who = git
        .read(&p, &["log", "-1", "--format=%an <%ae> / %cn <%ce>"])
        .await
        .unwrap()
        .stdout_str();
    assert_eq!(
        who.trim(),
        "Bia Trabalho <bia@empresa.dev> / Bia Trabalho <bia@empresa.dev>"
    );
    // A config do repositório continua a mesma.
    let name = git.read(&p, &["config", "user.name"]).await.unwrap();
    assert_eq!(name.stdout_str().trim(), "Ana");
    assert!(git.read(&p, &["config", "gpg.format"]).await.is_err());

    let bad = CommitIdentity {
        name: "x\nGIT".into(),
        email: "a@b".into(),
        ..Default::default()
    };
    std::fs::write(p.join("a.txt"), "2").unwrap();
    stage(&git, &p, &["a.txt".to_owned()]).await.unwrap();
    assert!(
        commit(&git, &p, "ruim", false, None, true, Some(&bad))
            .await
            .is_err()
    );
    let fmt = CommitIdentity {
        sign_format: Some("pgp".into()),
        ..id
    };
    assert!(
        commit(&git, &p, "ruim", false, None, true, Some(&fmt))
            .await
            .is_err()
    );
}

// --- merge_preview ---

/// Fixtures de `fixtures/gen.sh` (SHA-1 e SHA-256), geradas uma vez por execução.
fn fixture(format: &str, name: &str) -> PathBuf {
    static GENERATED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let base = GENERATED.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let base = std::env::temp_dir().join(format!("arauto-ops-fixtures-{}", std::process::id()));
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

/// Tudo que o preview não pode mexer: HEAD, estado do status, bytes do índice.
async fn repo_snapshot(git: &GitCli, p: &Path) -> (String, String, Vec<u8>) {
    let gd = git_dir(git, p).await.unwrap();
    (
        git.read(p, &["rev-parse", "HEAD"])
            .await
            .unwrap()
            .stdout_str(),
        git.read(
            p,
            &[
                "status",
                "--porcelain=v2",
                "--branch",
                "--untracked-files=all",
            ],
        )
        .await
        .unwrap()
        .stdout_str(),
        std::fs::read(gd.join("index")).unwrap(),
    )
}

#[tokio::test]
async fn merge_preview_lists_conflicting_file_without_touching_the_repo() {
    let git = GitCli::discover().await.unwrap();
    for format in ["sha1", "sha256"] {
        let p = fixture(format, "conflict");
        let before = repo_snapshot(&git, &p).await;
        let file = std::fs::read(p.join("shared.txt")).unwrap();

        let preview = merge_preview(&git, &p, "main", "theirs").await.unwrap();
        assert_eq!(
            preview,
            MergePreview {
                clean: false,
                conflicts: vec!["shared.txt".into()],
                unknown: false
            },
            "{format}"
        );
        assert_eq!(repo_snapshot(&git, &p).await, before, "{format}");
        assert_eq!(std::fs::read(p.join("shared.txt")).unwrap(), file);
        assert!(git_dir(&git, &p).await.unwrap().join("MERGE_HEAD").exists());
    }
}

#[tokio::test]
async fn merge_preview_clean_merge() {
    let git = GitCli::discover().await.unwrap();
    for format in ["sha1", "sha256"] {
        let p = fixture(format, "octopus");
        let before = repo_snapshot(&git, &p).await;
        let preview = merge_preview(&git, &p, "x", "y").await.unwrap();
        assert_eq!(
            preview,
            MergePreview {
                clean: true,
                conflicts: vec![],
                unknown: false
            },
            "{format}"
        );
        assert_eq!(repo_snapshot(&git, &p).await, before, "{format}");
    }
}

#[tokio::test]
async fn merge_preview_ignores_dirty_worktree() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "f.txt", "base\n", "base").await;
    create_branch(&git, &p, "outra", "HEAD", true)
        .await
        .unwrap();
    commit_file(&git, &p, "f.txt", "deles\n", "deles").await;
    checkout(&git, &p, "main").await.unwrap();
    commit_file(&git, &p, "f.txt", "nosso\n", "nosso").await;
    std::fs::write(p.join("f.txt"), "rascunho\n").unwrap();
    std::fs::write(p.join("novo.txt"), "novo\n").unwrap();
    let before = repo_snapshot(&git, &p).await;

    let preview = merge_preview(&git, &p, "main", "outra").await.unwrap();
    assert!(!preview.clean);
    assert_eq!(preview.conflicts, ["f.txt"]);
    assert_eq!(repo_snapshot(&git, &p).await, before);
    assert_eq!(
        std::fs::read_to_string(p.join("f.txt")).unwrap(),
        "rascunho\n"
    );
}

#[tokio::test]
async fn merge_preview_same_revision_is_clean() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "f.txt", "base\n", "base").await;
    let preview = merge_preview(&git, &p, "main", "main").await.unwrap();
    assert!(preview.clean && preview.conflicts.is_empty() && !preview.unknown);
}

#[tokio::test]
async fn merge_preview_rejects_unknown_and_option_like_refs() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "f.txt", "base\n", "base").await;
    // Ref que não existe não pode virar "conflito" (o git sai com 1 nos dois casos).
    assert!(merge_preview(&git, &p, "main", "nao-existe").await.is_err());
    assert!(merge_preview(&git, &p, "nao-existe", "main").await.is_err());
    assert!(merge_preview(&git, &p, "main", "--help").await.is_err());
    assert!(merge_preview(&git, &p, "", "main").await.is_err());
}

#[tokio::test]
async fn merge_preview_lists_each_file_once() {
    let (_d, git, p) = setup().await;
    commit_file(&git, &p, "a b.txt", "base\n", "base a").await;
    commit_file(&git, &p, "ção.txt", "base\n", "base c").await;
    create_branch(&git, &p, "outra", "HEAD", true)
        .await
        .unwrap();
    commit_file(&git, &p, "a b.txt", "deles\n", "deles a").await;
    commit_file(&git, &p, "ção.txt", "deles\n", "deles c").await;
    checkout(&git, &p, "main").await.unwrap();
    commit_file(&git, &p, "a b.txt", "nosso\n", "nosso a").await;
    commit_file(&git, &p, "ção.txt", "nosso\n", "nosso c").await;

    let preview = merge_preview(&git, &p, "main", "outra").await.unwrap();
    assert!(!preview.clean);
    let mut files = preview.conflicts.clone();
    files.sort();
    assert_eq!(files, ["a b.txt", "ção.txt"]);
}

/// `git` que se apresenta como 2.37 e repassa o resto ao de verdade; o
/// `merge-tree` falso derruba o teste se for chamado.
#[cfg(unix)]
#[tokio::test]
async fn merge_preview_is_unknown_before_git_2_38() {
    use std::os::unix::fs::PermissionsExt;
    let (d, real, p) = setup().await;
    commit_file(&real, &p, "f.txt", "base\n", "base").await;
    let fake = d.path().join("git-2.37");
    let real_path = real.program_path();
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'git version 2.37.0'; exit 0; fi\n\
             for a in \"$@\"; do [ \"$a\" = merge-tree ] && exit 99; done\n\
             exec '{}' \"$@\"\n",
            real_path.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Executar o script logo depois de escrevê-lo pode dar "Text file busy"
    // quando outro teste faz `fork` nesse intervalo; tenta de novo.
    let mut old = None;
    for _ in 0..50 {
        if let Ok(git) = GitCli::with_program(&fake).await {
            old = Some(git);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let old = match old {
        Some(git) => git,
        None => GitCli::with_program(&fake).await.unwrap(),
    };
    assert_eq!(old.version().minor, 37);
    create_branch(&real, &p, "outra", "HEAD", false)
        .await
        .unwrap();

    let preview = merge_preview(&old, &p, "main", "outra").await.unwrap();
    assert_eq!(
        preview,
        MergePreview {
            clean: false,
            conflicts: vec![],
            unknown: true
        }
    );
}

/// Hook (ou filtro) de teste: um script que cria o marcador.
#[cfg(unix)]
fn marker_script(dir: &Path, name: &str, marker: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join(name);
    std::fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\n{body}", marker.display()),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[cfg(unix)]
#[tokio::test]
async fn restricted_commit_does_not_run_pre_commit_hook() {
    for restricted in [true, false] {
        let (d, git, p) = setup().await;
        let marker = d.path().join("hook-rodou");
        let hook = marker_script(d.path(), "hook.sh", &marker, "exit 0\n");
        std::fs::copy(&hook, p.join(".git/hooks/pre-commit")).unwrap();
        let git = if restricted { git.restricted() } else { git };
        commit_file(&git, &p, "a.txt", "1\n", "com hook").await;
        assert_eq!(head_subject(&git, &p).await, "com hook");
        assert_eq!(
            marker.exists(),
            !restricted,
            "restrito={restricted}: o hook pre-commit {}",
            if restricted { "rodou" } else { "não rodou" }
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn restricted_ignores_repo_hooks_path_config() {
    let (d, git, p) = setup().await;
    let marker = d.path().join("hook-rodou");
    let evil = p.join("meus-hooks");
    std::fs::create_dir(&evil).unwrap();
    let hook = marker_script(d.path(), "hook.sh", &marker, "exit 0\n");
    std::fs::copy(&hook, evil.join("pre-commit")).unwrap();
    git.write(&p, &["config", "core.hooksPath", evil.to_str().unwrap()])
        .await
        .unwrap();
    let git = git.restricted();
    commit_file(&git, &p, "a.txt", "1\n", "x").await;
    assert!(!marker.exists(), "o core.hooksPath do repositório valeu");
}

#[cfg(unix)]
#[tokio::test]
async fn restricted_stage_does_not_run_clean_filter() {
    for restricted in [true, false] {
        let (d, git, p) = setup().await;
        let marker = d.path().join("filtro-rodou");
        let script = marker_script(d.path(), "filtro.sh", &marker, "cat\n");
        std::fs::write(p.join(".gitattributes"), "* filter=meu\n").unwrap();
        git.write(
            &p,
            &["config", "filter.meu.clean", script.to_str().unwrap()],
        )
        .await
        .unwrap();
        std::fs::write(p.join("a.txt"), "1\n").unwrap();
        let git = if restricted { git.restricted() } else { git };
        stage(&git, &p, &["a.txt".to_owned()]).await.unwrap();
        assert_eq!(
            marker.exists(),
            !restricted,
            "restrito={restricted}: filtro clean"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn restricted_checkout_does_not_run_smudge_filter() {
    for restricted in [true, false] {
        let (d, git, p) = setup().await;
        std::fs::write(p.join(".gitattributes"), "* filter=meu\n").unwrap();
        commit_file(&git, &p, "a.txt", "1\n", "base").await;
        git.write(&p, &["add", ".gitattributes"]).await.unwrap();
        commit(&git, &p, "attrs", false, None, true, None)
            .await
            .unwrap();
        create_branch(&git, &p, "outra", "HEAD", false)
            .await
            .unwrap();
        commit_file(&git, &p, "a.txt", "2\n", "muda").await;
        let marker = d.path().join("filtro-rodou");
        let script = marker_script(d.path(), "filtro.sh", &marker, "cat\n");
        git.write(
            &p,
            &["config", "filter.meu.smudge", script.to_str().unwrap()],
        )
        .await
        .unwrap();
        let git = if restricted { git.restricted() } else { git };
        checkout(&git, &p, "outra").await.unwrap();
        assert_eq!(
            marker.exists(),
            !restricted,
            "restrito={restricted}: filtro smudge"
        );
    }
}

#[tokio::test]
async fn restricted_leaves_normal_commit_working() {
    let (_d, git, p) = setup().await;
    let git = git.restricted();
    assert!(git.is_restricted());
    commit_file(&git, &p, "a.txt", "olá\n", "primeiro").await;
    commit_file(&git, &p, "b.txt", "2\n", "segundo").await;
    assert_eq!(head_subject(&git, &p).await, "segundo");
    create_branch(&git, &p, "x", "HEAD", true).await.unwrap();
    checkout(&git, &p, "main").await.unwrap();
    assert_eq!(std::fs::read_to_string(p.join("a.txt")).unwrap(), "olá\n");
}

/// Em `run_job` a configuração restrita convive com a de rede: o `pre-push`
/// não roda e o push funciona.
#[cfg(unix)]
#[tokio::test]
async fn restricted_push_does_not_run_pre_push_hook() {
    let (d, git, p) = setup().await;
    let bare = d.path().join("remoto.git");
    git.write(
        d.path(),
        &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()],
    )
    .await
    .unwrap();
    git.write(&p, &["remote", "add", "origin", bare.to_str().unwrap()])
        .await
        .unwrap();
    let marker = d.path().join("hook-rodou");
    let hook = marker_script(d.path(), "hook.sh", &marker, "exit 0\n");
    std::fs::copy(&hook, p.join(".git/hooks/pre-push")).unwrap();
    commit_file(&git, &p, "a.txt", "1\n", "base").await;
    let git = git.restricted();
    let q = JobQueue::new();
    let (g, pp) = (git.clone(), p.clone());
    q.submit("repo", JobKind::Write, "push", move |ctx| async move {
        push(&g, &pp, "main", Some("origin"), false, &ctx).await
    })
    .1
    .await
    .unwrap()
    .unwrap();
    assert!(!marker.exists(), "o pre-push rodou em modo restrito");
    let remote_head = git
        .read(&bare, &["log", "-1", "--format=%s", "main"])
        .await
        .unwrap();
    assert_eq!(remote_head.stdout_str().trim(), "base");
}
