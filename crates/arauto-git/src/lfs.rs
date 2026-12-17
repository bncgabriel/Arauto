//! Git LFS: detecção por `.gitattributes` e ações (`git lfs pull` e `track`).

use std::path::Path;

use arauto_core::{AppError, ErrorCode, JobContext};
use gix::glob::{Pattern, pattern::Case, wildmatch};

use crate::GitCli;

/// O que as linhas de um `.gitattributes` dizem sobre `filter` para `path`
/// (relativo à pasta do arquivo): `Some(true)` se a última linha que casa
/// manda usar `filter=lfs`, `Some(false)` se manda outra coisa (outro filtro,
/// `-filter`, `!filter`, `filter` sem valor), `None` se nenhuma linha decide.
pub fn lfs_attr(text: &str, path: &str) -> Option<bool> {
    let mut result = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("[attr]") {
            continue;
        }
        let Some((pattern, attrs)) = split_pattern(line) else {
            continue;
        };
        let Some(decision) = filter_decision(attrs) else {
            continue;
        };
        if pattern_matches(&pattern, path) {
            result = Some(decision);
        }
    }
    result
}

/// Separa o padrão (com ou sem aspas) dos atributos.
fn split_pattern(line: &str) -> Option<(String, &str)> {
    let Some(quoted) = line.strip_prefix('"') else {
        let end = line.find([' ', '\t']).unwrap_or(line.len());
        return Some((line[..end].to_owned(), &line[end..]));
    };
    let mut out = String::new();
    let mut chars = quoted.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &quoted[i + 1..])),
            '\\' => match chars.next()?.1 {
                't' => out.push('\t'),
                'n' => out.push('\n'),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// Decisão sobre `filter` numa lista de atributos; vale o último token.
fn filter_decision(attrs: &str) -> Option<bool> {
    attrs.split_whitespace().fold(None, |acc, tok| match tok {
        "filter=lfs" => Some(true),
        "-filter" | "!filter" | "filter" => Some(false),
        t if t.starts_with("filter=") => Some(false),
        _ => acc,
    })
}

fn pattern_matches(pattern: &str, path: &str) -> bool {
    let Some(p) = Pattern::from_bytes_without_negation(pattern.as_bytes()) else {
        return false;
    };
    let basename = path.rfind('/').map(|i| i + 1);
    p.matches_repo_relative_path(
        path.as_bytes().into(),
        basename,
        Some(false),
        Case::Sensitive,
        wildmatch::Mode::NO_MATCH_SLASH_LITERAL,
    )
}

/// `layers`: (pasta relativa à raiz, texto do `.gitattributes` dela), da raiz
/// para o fundo; o mais fundo vence.
pub fn is_lfs_path(layers: &[(&str, &str)], path: &str) -> bool {
    let mut result = None;
    for (dir, text) in layers {
        let rel = if dir.is_empty() {
            path
        } else {
            match path.strip_prefix(dir).and_then(|r| r.strip_prefix('/')) {
                Some(rel) => rel,
                None => continue,
            }
        };
        if let Some(v) = lfs_attr(text, rel) {
            result = Some(v);
        }
    }
    result.unwrap_or(false)
}

/// `path` (relativo à raiz) casa com `filter=lfs` nos `.gitattributes` da
/// árvore de trabalho (raiz e pastas do caminho).
pub fn is_tracked(repo: &Path, path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if path.starts_with('/') || parts.iter().any(|p| *p == ".." || p.is_empty()) {
        return false;
    }
    let mut texts = Vec::new();
    let mut dir = String::new();
    for i in 0..parts.len() {
        if i > 0 {
            if !dir.is_empty() {
                dir.push('/');
            }
            dir.push_str(parts[i - 1]);
        }
        let file = repo.join(&dir).join(".gitattributes");
        if let Ok(text) = std::fs::read_to_string(file) {
            texts.push((dir.clone(), text));
        }
    }
    let layers: Vec<(&str, &str)> = texts
        .iter()
        .map(|(d, t)| (d.as_str(), t.as_str()))
        .collect();
    is_lfs_path(&layers, path)
}

/// `git lfs` está disponível.
pub async fn installed(git: &GitCli, repo: &Path) -> bool {
    git.read(repo, &["lfs", "version"]).await.is_ok()
}

async fn require_installed(git: &GitCli, repo: &Path) -> Result<(), AppError> {
    if installed(git, repo).await {
        Ok(())
    } else {
        Err(AppError::new(
            ErrorCode::GitFailed,
            "Git LFS não está instalado neste computador",
        ))
    }
}

/// Baixa os arquivos LFS do commit atual (`git lfs pull`), como job.
pub async fn pull(git: &GitCli, repo: &Path, ctx: &JobContext) -> Result<(), AppError> {
    require_installed(git, repo).await?;
    git.run_job(repo, &["lfs", "pull"], ctx).await.map(drop)
}

/// O padrão vira argumento do `git lfs track`: nada de opção nem de várias linhas.
pub fn validate_pattern(pattern: &str) -> Result<(), AppError> {
    if pattern.trim().is_empty() || pattern.starts_with('-') || pattern.contains(['\n', '\r', '\0'])
    {
        return Err(AppError::new(
            ErrorCode::Internal,
            format!("padrão inválido: {pattern:?}"),
        ));
    }
    Ok(())
}

/// Passa a rastrear `pattern` com o LFS (`git lfs track`): só edita o
/// `.gitattributes`.
pub async fn track(git: &GitCli, repo: &Path, pattern: &str) -> Result<(), AppError> {
    validate_pattern(pattern)?;
    require_installed(git, repo).await?;
    git.write(repo, &["lfs", "track", pattern]).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lfs(text: &str, path: &str) -> bool {
        is_lfs_path(&[("", text)], path)
    }

    #[test]
    fn matches_by_extension_and_name_at_any_depth() {
        let t = "*.psd filter=lfs diff=lfs merge=lfs -text\nbig.bin filter=lfs\n";
        assert!(lfs(t, "a.psd"));
        assert!(lfs(t, "dir/sub/a.psd"));
        assert!(lfs(t, "x/big.bin"));
        assert!(!lfs(t, "a.psd.txt"));
        assert!(!lfs(t, "notbig.bin"));
        assert!(!lfs(t, "a.png"));
    }

    #[test]
    fn patterns_with_slash_are_anchored() {
        let t = "assets/*.png filter=lfs\n/raiz.dat filter=lfs\nmedia/** filter=lfs\n**/cache/*.bin filter=lfs\n";
        assert!(lfs(t, "assets/a.png"));
        assert!(!lfs(t, "assets/sub/a.png"));
        assert!(!lfs(t, "x/assets/a.png"));
        assert!(lfs(t, "raiz.dat"));
        assert!(!lfs(t, "x/raiz.dat"));
        assert!(lfs(t, "media/a/b/c.mov"));
        assert!(lfs(t, "cache/a.bin"));
        assert!(lfs(t, "x/y/cache/a.bin"));
        assert!(!lfs(t, "x/cache/z/a.bin"));
    }

    #[test]
    fn later_lines_override_earlier_ones() {
        let t = "*.bin filter=lfs\nsmall.bin -filter\nother.bin filter=outro\nkeep.bin filter=lfs\nkeep.bin !filter\n";
        assert!(lfs(t, "a.bin"));
        assert!(!lfs(t, "small.bin"));
        assert!(!lfs(t, "other.bin"));
        assert!(!lfs(t, "keep.bin"));
        let t = "*.bin filter=lfs -text\n*.bin filter\n";
        assert!(!lfs(t, "a.bin"));
        // Mesmo token repetido na linha: vale o último.
        assert!(lfs("*.a filter=outro filter=lfs\n", "x.a"));
        assert!(!lfs("*.a filter=lfs filter=outro\n", "x.a"));
    }

    #[test]
    fn ignores_comments_macros_and_blank_lines() {
        let t = "# *.psd filter=lfs\n\n[attr]lfs filter=lfs\n   \n*.zip filter=lfs\n";
        assert!(!lfs(t, "a.psd"));
        assert!(!lfs(t, "lfs"));
        assert!(lfs(t, "a.zip"));
        assert!(lfs("*.zip\tfilter=lfs\r\n", "a.zip"));
    }

    #[test]
    fn supports_classes_question_marks_quotes_and_escapes() {
        assert!(lfs("*.[ab]x filter=lfs\n", "f.ax"));
        assert!(!lfs("*.[ab]x filter=lfs\n", "f.cx"));
        assert!(lfs("*.[!ab]x filter=lfs\n", "f.cx"));
        assert!(lfs("f?.dat filter=lfs\n", "f1.dat"));
        assert!(!lfs("f?.dat filter=lfs\n", "f12.dat"));
        assert!(lfs(
            "meu[[:space:]]arquivo.bin filter=lfs\n",
            "meu arquivo.bin"
        ));
        assert!(lfs("\"com espaco.bin\" filter=lfs\n", "com espaco.bin"));
        assert!(lfs("a\\*b filter=lfs\n", "a*b"));
        assert!(!lfs("a\\*b filter=lfs\n", "axb"));
    }

    #[test]
    fn trailing_slash_patterns_never_match() {
        assert!(!lfs("dir/ filter=lfs\n", "dir/a.bin"));
    }

    #[test]
    fn deeper_layers_override_shallower_ones() {
        let root = "*.bin filter=lfs\n";
        let sub = "*.bin -filter\nlocal.dat filter=lfs\n";
        let layers = [("", root), ("sub", sub)];
        assert!(is_lfs_path(&layers, "a.bin"));
        assert!(!is_lfs_path(&layers, "sub/a.bin"));
        assert!(!is_lfs_path(&layers, "sub/deep/a.bin"));
        assert!(is_lfs_path(&layers, "sub/local.dat"));
        assert!(!is_lfs_path(&[("sub", "*.bin filter=lfs\n")], "subx/a.bin"));
        // Padrão ancorado é relativo à pasta do arquivo de atributos.
        let layers = [("sub", "x/*.bin filter=lfs\n")];
        assert!(is_lfs_path(&layers, "sub/x/a.bin"));
        assert!(!is_lfs_path(&layers, "x/a.bin"));
    }

    #[test]
    fn is_tracked_reads_root_and_nested_gitattributes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("sub/deep")).unwrap();
        std::fs::write(root.join(".gitattributes"), "*.psd filter=lfs\n").unwrap();
        std::fs::write(
            root.join("sub/.gitattributes"),
            "*.psd -filter\n*.raw filter=lfs\n",
        )
        .unwrap();
        assert!(is_tracked(root, "a.psd"));
        assert!(!is_tracked(root, "sub/deep/a.psd"));
        assert!(is_tracked(root, "sub/deep/a.raw"));
        assert!(!is_tracked(root, "a.raw"));
        let empty = tempfile::tempdir().unwrap();
        assert!(!is_tracked(empty.path(), "a.psd"));
    }

    #[test]
    fn rejects_bad_track_patterns() {
        for bad in ["", "-x", "a\nb", "a\0b"] {
            assert!(validate_pattern(bad).is_err(), "{bad:?}");
        }
        assert!(validate_pattern("*.psd").is_ok());
    }

    #[cfg(unix)]
    mod with_stub {
        use super::*;
        use arauto_core::{JobKind, JobQueue};
        use std::os::unix::fs::PermissionsExt;
        use std::path::PathBuf;

        fn script(path: &Path, body: &str) {
            std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        /// `git` que enxerga um `git-lfs` falso (ou ausente) primeiro no PATH.
        async fn git_with_lfs(dir: &Path, present: bool) -> (GitCli, PathBuf) {
            let bin = dir.join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            let log = dir.join("lfs.log");
            let body = if present {
                format!(
                    "echo \"$@\" >> '{}'\n\
                     case \"$1\" in\n\
                       version) echo 'git-lfs/3.4.1 (stub)';;\n\
                       pull) echo 'Downloading LFS objects: 100% (1/1)' >&2;;\n\
                       track) echo \"$2 filter=lfs diff=lfs merge=lfs -text\" >> .gitattributes;;\n\
                     esac",
                    log.display()
                )
            } else {
                "echo 'git-lfs: não instalado' >&2; exit 127".to_owned()
            };
            script(&bin.join("git-lfs"), &body);
            let wrapper = dir.join("git-wrapper");
            script(
                &wrapper,
                &format!("PATH='{}':\"$PATH\" exec git \"$@\"", bin.display()),
            );
            (GitCli::with_program(&wrapper).await.unwrap(), log)
        }

        async fn repo(dir: &Path) -> PathBuf {
            let p = dir.join("repo");
            std::fs::create_dir_all(&p).unwrap();
            let git = GitCli::discover().await.unwrap();
            git.write(&p, &["init", "-q"]).await.unwrap();
            p
        }

        async fn pull_job(git: &GitCli, p: &Path) -> Result<(), AppError> {
            let (git, p) = (git.clone(), p.to_owned());
            let (_, h) = JobQueue::new().submit("r", JobKind::Write, "t", move |ctx| async move {
                pull(&git, &p, &ctx).await
            });
            h.await.unwrap()
        }

        #[tokio::test]
        async fn pull_and_track_call_git_lfs() {
            let dir = tempfile::tempdir().unwrap();
            let (git, log) = git_with_lfs(dir.path(), true).await;
            let p = repo(dir.path()).await;
            assert!(installed(&git, &p).await);
            pull_job(&git, &p).await.unwrap();
            track(&git, &p, "*.psd").await.unwrap();
            let calls = std::fs::read_to_string(log).unwrap();
            assert!(calls.contains("pull\n"), "{calls}");
            assert!(calls.contains("track *.psd\n"), "{calls}");
            assert!(is_tracked(&p, "x/a.psd"));
        }

        #[tokio::test]
        async fn without_lfs_actions_fail_in_portuguese() {
            let dir = tempfile::tempdir().unwrap();
            let (git, _log) = git_with_lfs(dir.path(), false).await;
            let p = repo(dir.path()).await;
            assert!(!installed(&git, &p).await);
            let e = pull_job(&git, &p).await.unwrap_err();
            assert!(
                e.message.contains("Git LFS não está instalado"),
                "{}",
                e.message
            );
            let e = track(&git, &p, "*.psd").await.unwrap_err();
            assert!(
                e.message.contains("Git LFS não está instalado"),
                "{}",
                e.message
            );
            assert!(!p.join(".gitattributes").exists());
        }

        #[tokio::test]
        async fn track_rejects_invalid_pattern_before_running() {
            let dir = tempfile::tempdir().unwrap();
            let (git, log) = git_with_lfs(dir.path(), true).await;
            let p = repo(dir.path()).await;
            assert!(track(&git, &p, "-x").await.is_err());
            assert!(!log.exists());
        }
    }
}
