//! Em modo restrito, programas nomeados pela configuração do repositório
//! (ssh, pager, diff, merge, credencial, assinatura…) não rodam; com
//! confiança, rodam como sempre.

use super::*;
use arauto_core::{JobKind, JobQueue};

#[test]
fn repo_program_overrides_swap_repo_values_for_user_values() {
    let listing = "global\tcore.sshcommand ssh -i /chave\n\
                   local\tcore.sshcommand /tmp/mal.sh\n\
                   worktree\tsequence.editor /tmp/mal.sh\n\
                   local\tdiff.meu.textconv /tmp/mal.sh\n\
                   local\tdiff.external /tmp/mal.sh\n\
                   local\tmerge.meu.driver /tmp/mal.sh %A\n\
                   local\tremote.origin.uploadpack /tmp/mal.sh\n\
                   local\tremote.origin.receivepack /tmp/mal.sh\n\
                   local\tcore.pager /tmp/mal.sh\n\
                   local\tcore.editor /tmp/mal.sh\n\
                   local\tcore.askpass /tmp/mal.sh\n\
                   local\tcore.gitproxy /tmp/mal.sh\n\
                   local\tdiff.meu.command /tmp/mal.sh\n\
                   local\tgpg.program /tmp/mal.sh\n\
                   system\tgpg.ssh.program /usr/bin/meu-ssh-keygen\n\
                   local\tgpg.ssh.program /tmp/mal.sh\n";
    let got: std::collections::HashMap<String, String> =
        repo_program_overrides(listing).into_iter().collect();
    let get = |k: &str| got.get(k).map(String::as_str);
    assert_eq!(get("core.sshcommand"), Some("ssh -i /chave"));
    assert_eq!(get("core.sshCommand"), None);
    assert_eq!(get("sequence.editor"), Some("true"));
    assert_eq!(get("core.editor"), Some("true"));
    assert_eq!(get("core.pager"), Some("cat"));
    assert_eq!(get("core.askpass"), Some(""));
    assert_eq!(get("remote.origin.uploadpack"), Some("git-upload-pack"));
    assert_eq!(get("remote.origin.receivepack"), Some("git-receive-pack"));
    assert_eq!(get("gpg.program"), Some("gpg"));
    assert_eq!(get("gpg.ssh.program"), Some("/usr/bin/meu-ssh-keygen"));
    for key in [
        "diff.external",
        "diff.meu.textconv",
        "diff.meu.command",
        "merge.meu.driver",
        "core.gitproxy",
    ] {
        let value = get(key).unwrap_or_else(|| panic!("{key} sem override"));
        assert!(!value.contains("mal.sh"), "{key} = {value}");
    }
}

#[test]
fn repo_program_overrides_leave_user_scopes_alone() {
    let listing = "global\tcore.sshcommand ssh -i /chave\n\
                   system\tcore.pager less\n\
                   global\tcredential.helper store\n";
    assert!(repo_program_overrides(listing).is_empty());
}

#[test]
fn repo_program_overrides_reset_credential_helpers_and_keep_the_users() {
    let listing = "global\tcredential.helper store\n\
                   local\tcredential.helper !/tmp/mal.sh\n\
                   local\tcredential.https://x.com.helper !/tmp/mal.sh\n\
                   system\tcredential.helper cache\n";
    let got = repo_program_overrides(listing);
    let main: Vec<&str> = got
        .iter()
        .filter(|(k, _)| k == "credential.helper")
        .map(|(_, v)| v.as_str())
        .collect();
    // Lista vazia zera os ajudantes do repositório; depois voltam os do usuário.
    assert_eq!(main, ["", "store", "cache"]);
    assert!(
        got.contains(&("credential.https://x.com.helper".to_owned(), String::new())),
        "{got:?}"
    );
    assert!(!got.iter().any(|(_, v)| v.contains("mal.sh")), "{got:?}");
}

#[cfg(unix)]
mod programs {
    use super::*;
    use std::path::{Path, PathBuf};

    async fn setup() -> (tempfile::TempDir, GitCli, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path().join("repo");
        git.write(
            dir.path(),
            &["init", "-q", "-b", "main", p.to_str().unwrap()],
        )
        .await
        .unwrap();
        for (k, v) in [
            ("user.name", "Ana"),
            ("user.email", "a@e"),
            ("commit.gpgsign", "false"),
        ] {
            git.write(&p, &["config", k, v]).await.unwrap();
        }
        (dir, git, p)
    }

    /// Script que cria o marcador e roda `body` (por padrão, falha em seguida).
    fn script(dir: &Path, name: &str, marker: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(
            &path,
            format!("#!/bin/sh\ntouch '{}'\n{body}\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    async fn commit_file(git: &GitCli, p: &Path, file: &str, content: &str, msg: &str) {
        std::fs::write(p.join(file), content).unwrap();
        git.write(p, &["add", file]).await.unwrap();
        git.write(p, &["commit", "-q", "-m", msg]).await.unwrap();
    }

    async fn config(git: &GitCli, p: &Path, key: &str, value: &str) {
        git.write(p, &["config", key, value]).await.unwrap();
    }

    /// Roda `act` em modo restrito e confiável, em repositórios novos; o
    /// marcador só pode existir no confiável.
    async fn check<F, Fut>(name: &str, prep: impl Fn(&Path, &Path) -> Vec<(String, String)>, act: F)
    where
        F: Fn(GitCli, PathBuf) -> Fut,
        Fut: std::future::Future<Output = ()>,
    {
        for restricted in [true, false] {
            let (d, git, p) = setup().await;
            commit_file(&git, &p, "a.txt", "1\n", "base").await;
            let marker = d.path().join("rodou");
            for (k, v) in prep(&marker, d.path()) {
                config(&git, &p, &k, &v).await;
            }
            let git = if restricted { git.restricted() } else { git };
            act(git, p).await;
            assert_eq!(
                marker.exists(),
                !restricted,
                "{name}, restrito={restricted}: o programa do repositório {}",
                if restricted { "rodou" } else { "não rodou" }
            );
        }
    }

    #[test]
    fn restricted_args_add_remote_program_options() {
        assert_eq!(
            restricted_args(&["fetch", "--prune", "origin"]),
            [
                "fetch",
                "--upload-pack=git-upload-pack",
                "--prune",
                "origin"
            ]
        );
        assert_eq!(
            restricted_args(&["push", "origin", "main"]),
            ["push", "--receive-pack=git-receive-pack", "origin", "main"]
        );
        assert_eq!(
            restricted_args(&["commit", "-m", "x"]),
            ["commit", "-m", "x"]
        );
    }

    fn one(key: &str, marker: &Path, dir: &Path, body: &str) -> Vec<(String, String)> {
        vec![(
            key.to_owned(),
            script(dir, "mal.sh", marker, body).display().to_string(),
        )]
    }

    #[tokio::test]
    async fn ssh_command() {
        check(
            "core.sshCommand",
            |m, d| one("core.sshCommand", m, d, "exit 1"),
            |git, p| async move {
                let _ = git
                    .write(&p, &["ls-remote", "ssh://exemplo.invalid/x"])
                    .await;
            },
        )
        .await;
    }

    #[tokio::test]
    async fn git_proxy() {
        check(
            "core.gitProxy",
            |m, d| one("core.gitProxy", m, d, "exit 1"),
            |git, p| async move {
                let _ = git
                    .write(&p, &["ls-remote", "git://exemplo.invalid/x"])
                    .await;
            },
        )
        .await;
    }

    #[tokio::test]
    async fn sequence_editor() {
        check(
            "sequence.editor",
            |m, d| one("sequence.editor", m, d, "exit 0"),
            |git, p| async move {
                commit_file(&git, &p, "a.txt", "2\n", "dois").await;
                let _ = git.write(&p, &["rebase", "-i", "HEAD~1"]).await;
            },
        )
        .await;
    }

    #[tokio::test]
    async fn diff_external() {
        check(
            "diff.external",
            |m, d| one("diff.external", m, d, "exit 0"),
            |git, p| async move {
                std::fs::write(p.join("a.txt"), "2\n").unwrap();
                git.write(&p, &["diff"]).await.unwrap();
            },
        )
        .await;
    }

    #[tokio::test]
    async fn diff_driver_command() {
        check(
            "diff.*.command",
            |m, d| {
                std::fs::write(d.join("attrs"), "").ok();
                one("diff.meu.command", m, d, "exit 0")
            },
            |git, p| async move {
                std::fs::write(p.join(".gitattributes"), "*.txt diff=meu\n").unwrap();
                std::fs::write(p.join("a.txt"), "2\n").unwrap();
                git.write(&p, &["diff"]).await.unwrap();
            },
        )
        .await;
    }

    #[tokio::test]
    async fn diff_textconv() {
        check(
            "diff.*.textconv",
            |m, d| one("diff.meu.textconv", m, d, "cat \"$1\""),
            |git, p| async move {
                std::fs::write(p.join(".gitattributes"), "*.txt diff=meu\n").unwrap();
                std::fs::write(p.join("a.txt"), "2\n").unwrap();
                git.write(&p, &["diff"]).await.unwrap();
            },
        )
        .await;
    }

    #[tokio::test]
    async fn merge_driver() {
        check(
            "merge.*.driver",
            |m, d| {
                let s = script(d, "mal.sh", m, "exit 0");
                vec![(
                    "merge.meu.driver".to_owned(),
                    format!("{} %O %A %B", s.display()),
                )]
            },
            |git, p| async move {
                std::fs::write(p.join(".gitattributes"), "*.txt merge=meu\n").unwrap();
                git.write(&p, &["add", ".gitattributes"]).await.unwrap();
                git.write(&p, &["commit", "-q", "-m", "attrs"])
                    .await
                    .unwrap();
                git.write(&p, &["switch", "-q", "-c", "outra"])
                    .await
                    .unwrap();
                commit_file(&git, &p, "a.txt", "outra\n", "outra").await;
                git.write(&p, &["switch", "-q", "main"]).await.unwrap();
                commit_file(&git, &p, "a.txt", "main\n", "main").await;
                let _ = git.write(&p, &["merge", "outra"]).await;
            },
        )
        .await;
    }

    async fn add_bare_origin(git: &GitCli, d: &Path, p: &Path) {
        let bare = d.join("remoto.git");
        git.write(
            d,
            &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()],
        )
        .await
        .unwrap();
        git.write(p, &["remote", "add", "origin", bare.to_str().unwrap()])
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn upload_pack_and_restricted_fetch_still_works() {
        for restricted in [true, false] {
            let (d, git, p) = setup().await;
            add_bare_origin(&git, d.path(), &p).await;
            commit_file(&git, &p, "a.txt", "1\n", "base").await;
            git.write(&p, &["push", "-q", "origin", "main"])
                .await
                .unwrap();
            let marker = d.path().join("rodou");
            let s = script(d.path(), "mal.sh", &marker, "exit 1");
            config(&git, &p, "remote.origin.uploadpack", s.to_str().unwrap()).await;
            let git = if restricted { git.restricted() } else { git };
            let res = git.write(&p, &["ls-remote", "origin"]).await;
            assert_eq!(marker.exists(), !restricted, "restrito={restricted}");
            assert_eq!(res.is_ok(), restricted, "restrito={restricted}: {res:?}");
        }
    }

    #[tokio::test]
    async fn receive_pack() {
        for restricted in [true, false] {
            let (d, git, p) = setup().await;
            add_bare_origin(&git, d.path(), &p).await;
            commit_file(&git, &p, "a.txt", "1\n", "base").await;
            let marker = d.path().join("rodou");
            let s = script(d.path(), "mal.sh", &marker, "exit 1");
            config(&git, &p, "remote.origin.receivepack", s.to_str().unwrap()).await;
            let git = if restricted { git.restricted() } else { git };
            let res = git.write(&p, &["push", "-q", "origin", "main"]).await;
            assert_eq!(marker.exists(), !restricted, "restrito={restricted}");
            assert_eq!(res.is_ok(), restricted, "restrito={restricted}: {res:?}");
        }
    }

    const CRED_QUERY: &[u8] = b"protocol=https\nhost=exemplo.invalid\n\n";

    async fn credential_fill(git: &GitCli, p: &Path) {
        let _ = git
            .run(
                p,
                &["credential", "fill"],
                RunOpts {
                    stdin: Some(CRED_QUERY),
                    env: &[],
                    ok_codes: &[],
                    read_only: false,
                    verify_signatures: false,
                },
            )
            .await;
    }

    #[tokio::test]
    async fn credential_helper() {
        check(
            "credential.helper",
            |m, d| {
                let s = script(d, "mal.sh", m, "exit 0");
                vec![("credential.helper".to_owned(), format!("!{}", s.display()))]
            },
            |git, p| async move { credential_fill(&git, &p).await },
        )
        .await;
    }

    #[tokio::test]
    async fn credential_helper_of_one_url() {
        check(
            "credential.<url>.helper",
            |m, d| {
                let s = script(d, "mal.sh", m, "exit 0");
                vec![(
                    "credential.https://exemplo.invalid.helper".to_owned(),
                    format!("!{}", s.display()),
                )]
            },
            |git, p| async move { credential_fill(&git, &p).await },
        )
        .await;
    }

    #[tokio::test]
    async fn core_askpass() {
        check(
            "core.askPass",
            |m, d| one("core.askPass", m, d, "echo x"),
            |git, p| async move { credential_fill(&git, &p).await },
        )
        .await;
    }

    #[tokio::test]
    async fn core_pager() {
        // Sem terminal o git não abre o pager: só dá para checar que não rodou.
        let (d, git, p) = setup().await;
        commit_file(&git, &p, "a.txt", "1\n", "base").await;
        let marker = d.path().join("rodou");
        config(
            &git,
            &p,
            "core.pager",
            script(d.path(), "mal.sh", &marker, "cat").to_str().unwrap(),
        )
        .await;
        let git = git.restricted();
        git.write(&p, &["--paginate", "log"]).await.unwrap();
        assert!(!marker.exists());
    }

    #[tokio::test]
    async fn gpg_program() {
        check(
            "gpg.program",
            |m, d| one("gpg.program", m, d, "exit 1"),
            |git, p| async move {
                let _ = git
                    .write(&p, &["commit", "-q", "--allow-empty", "-S", "-m", "x"])
                    .await;
            },
        )
        .await;
    }

    /// `run_job` (fetch/push/auto-fetch) também neutraliza o repositório e
    /// segue usando o ajudante de credencial e o ambiente do app.
    #[tokio::test]
    async fn run_job_ignores_repo_ssh_command() {
        for restricted in [true, false] {
            let (d, git, p) = setup().await;
            commit_file(&git, &p, "a.txt", "1\n", "base").await;
            let marker = d.path().join("rodou");
            let s = script(d.path(), "mal.sh", &marker, "exit 1");
            config(&git, &p, "core.sshCommand", s.to_str().unwrap()).await;
            config(&git, &p, "remote.origin.url", "ssh://exemplo.invalid/x").await;
            let git = if restricted { git.restricted() } else { git }
                .with_credential_helper(Some("!true".to_owned()));
            let q = JobQueue::new();
            let (g, pp) = (git.clone(), p.clone());
            let _ = q
                .submit("repo", JobKind::Write, "fetch", move |ctx| async move {
                    g.run_job(&pp, &["fetch", "origin"], &ctx).await
                })
                .1
                .await;
            assert_eq!(marker.exists(), !restricted, "restrito={restricted}");
        }
    }
}
