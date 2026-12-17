//! Leitura e escrita de arquivos da árvore de trabalho, para o editor do app.

use std::path::{Component, Path, PathBuf};

use arauto_core::{AppError, ErrorCode};

/// Limite de tamanho para abrir ou gravar no editor (5 MiB).
pub const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

fn err(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::Io, msg)
}

/// Caminho real de `rel` dentro de `repo`, ou erro se o caminho sai da
/// raiz, toca no `.git`, não existe ou não é um arquivo comum.
fn resolve(repo: &Path, rel: &str) -> Result<PathBuf, AppError> {
    if rel.trim().is_empty() {
        return Err(err("Caminho vazio"));
    }
    if rel.contains('\0') {
        return Err(err("Caminho inválido"));
    }
    if rel.starts_with(['/', '\\'])
        || rel.as_bytes().get(1) == Some(&b':')
        || Path::new(rel).is_absolute()
    {
        return Err(err("O caminho precisa ser relativo ao repositório"));
    }
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(n) if n.eq_ignore_ascii_case(".git") => {
                return Err(err("Arquivos de dentro do .git não podem ser editados"));
            }
            Component::Normal(_) | Component::CurDir => {}
            _ => return Err(err("O caminho precisa ficar dentro do repositório")),
        }
    }
    let root = repo.canonicalize().map_err(AppError::from)?;
    let full = root
        .join(rel)
        .canonicalize()
        .map_err(|_| err(format!("O arquivo não existe: {rel}")))?;
    let inside = full
        .strip_prefix(&root)
        .map_err(|_| err("O caminho precisa ficar dentro do repositório"))?;
    // Depois de seguir os symlinks: um link para dentro do .git também vale.
    if inside
        .components()
        .any(|c| matches!(c, Component::Normal(n) if n.eq_ignore_ascii_case(".git")))
    {
        return Err(err("Arquivos de dentro do .git não podem ser editados"));
    }
    if !full.is_file() {
        return Err(err(format!("Não é um arquivo: {rel}")));
    }
    Ok(full)
}

fn too_big() -> AppError {
    err("Arquivo grande demais para o editor (limite de 5 MB)")
}

pub fn read_worktree_file(repo: &Path, path: &str) -> Result<String, AppError> {
    let full = resolve(repo, path)?;
    if std::fs::metadata(&full).map_err(AppError::from)?.len() > MAX_FILE_BYTES {
        return Err(too_big());
    }
    let bytes = std::fs::read(&full).map_err(AppError::from)?;
    if bytes.contains(&0) {
        return Err(err("Arquivo binário: o editor só abre texto"));
    }
    String::from_utf8(bytes).map_err(|_| err("Arquivo com codificação diferente de UTF-8"))
}

/// O arquivo usa CRLF quando tem alguma quebra CRLF e elas não são minoria.
fn uses_crlf(existing: &[u8]) -> bool {
    let crlf = existing.windows(2).filter(|w| w == b"\r\n").count();
    let lf = existing.iter().filter(|&&b| b == b'\n').count() - crlf;
    crlf > 0 && crlf >= lf
}

pub fn write_worktree_file(repo: &Path, path: &str, contents: &str) -> Result<(), AppError> {
    let full = resolve(repo, path)?;
    let existing = std::fs::read(&full).map_err(AppError::from)?;
    let text = contents.replace("\r\n", "\n");
    let out = if uses_crlf(&existing) {
        text.replace('\n', "\r\n")
    } else {
        text
    };
    // O limite vale para o que vai ao disco (CRLF aumenta o arquivo).
    if out.len() as u64 > MAX_FILE_BYTES {
        return Err(too_big());
    }
    // No lugar, sem arquivo temporário: mantém permissões e symlinks internos.
    std::fs::write(&full, out).map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GitCli, ops, status};

    fn repo() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join("src")).unwrap();
        (dir, root)
    }

    fn put(root: &Path, rel: &str, bytes: &[u8]) {
        std::fs::write(root.join(rel), bytes).unwrap();
    }

    fn disk(root: &Path, rel: &str) -> Vec<u8> {
        std::fs::read(root.join(rel)).unwrap()
    }

    #[test]
    fn reads_regular_file_as_is() {
        let (_d, r) = repo();
        put(&r, "src/a.txt", b"um\r\ndois\r\n");
        assert_eq!(
            read_worktree_file(&r, "src/a.txt").unwrap(),
            "um\r\ndois\r\n"
        );
        put(&r, "vazio", b"");
        assert_eq!(read_worktree_file(&r, "vazio").unwrap(), "");
    }

    #[test]
    fn rejects_bad_paths() {
        let (_d, r) = repo();
        put(&r, "a.txt", b"x");
        put(&r, "src/b.txt", b"x");
        #[cfg(unix)]
        {
            put(&r, "C:\\x", b"x");
            put(&r, "\\x", b"x");
        }
        std::fs::create_dir_all(r.join(".git")).unwrap();
        put(&r, ".git/config", b"x");
        for bad in [
            "",
            "../fora",
            "src/../a.txt",
            "/etc/passwd",
            "\\x",
            "C:\\x",
            "a\0b",
            ".git/config",
            ".GIT/config",
            "src",
            "nao-existe.txt",
        ] {
            assert!(read_worktree_file(&r, bad).is_err(), "leitura: {bad:?}");
            assert!(
                write_worktree_file(&r, bad, "y").is_err(),
                "escrita: {bad:?}"
            );
        }
        assert_eq!(disk(&r, "a.txt"), b"x");
        assert_eq!(disk(&r, ".git/config"), b"x");
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_must_stay_inside() {
        use std::os::unix::fs::symlink;
        let (d, r) = repo();
        let outside = d.path().join("fora");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("segredo"), "s").unwrap();
        symlink(outside.join("segredo"), r.join("link")).unwrap();
        symlink(&outside, r.join("pasta")).unwrap();
        std::fs::create_dir_all(r.join(".git")).unwrap();
        put(&r, ".git/config", b"cfg");
        symlink(r.join(".git/config"), r.join("cfg")).unwrap();
        assert!(read_worktree_file(&r, "cfg").is_err());
        assert!(write_worktree_file(&r, "cfg", "x").is_err());
        assert_eq!(disk(&r, ".git/config"), b"cfg");
        put(&r, "src/real.txt", b"dentro");
        symlink(r.join("src/real.txt"), r.join("ok")).unwrap();

        assert!(read_worktree_file(&r, "link").is_err());
        assert!(write_worktree_file(&r, "link", "x").is_err());
        assert!(read_worktree_file(&r, "pasta/segredo").is_err());
        assert!(write_worktree_file(&r, "pasta/segredo", "x").is_err());
        assert_eq!(
            std::fs::read_to_string(outside.join("segredo")).unwrap(),
            "s"
        );

        assert_eq!(read_worktree_file(&r, "ok").unwrap(), "dentro");
        write_worktree_file(&r, "ok", "novo").unwrap();
        assert_eq!(disk(&r, "src/real.txt"), b"novo");
    }

    #[test]
    fn size_limit_on_read_and_write() {
        let (_d, r) = repo();
        let max = MAX_FILE_BYTES as usize;
        put(&r, "limite.txt", &vec![b'a'; max]);
        assert_eq!(read_worktree_file(&r, "limite.txt").unwrap().len(), max);
        put(&r, "grande.txt", &vec![b'a'; max + 1]);
        assert!(read_worktree_file(&r, "grande.txt").is_err());

        put(&r, "w.txt", b"x");
        assert!(write_worktree_file(&r, "w.txt", &"a".repeat(max + 1)).is_err());
        assert_eq!(disk(&r, "w.txt"), b"x");
        write_worktree_file(&r, "w.txt", &"a".repeat(max)).unwrap();
    }

    #[test]
    fn rejects_binary_and_non_utf8() {
        let (_d, r) = repo();
        put(&r, "bin", b"ab\0cd");
        put(&r, "latin", &[0x63, 0x61, 0x66, 0xe9]);
        assert!(read_worktree_file(&r, "bin").is_err());
        assert!(read_worktree_file(&r, "latin").is_err());
    }

    #[test]
    fn write_keeps_line_endings() {
        let (_d, r) = repo();
        put(&r, "crlf.txt", b"a\r\nb\r\n");
        write_worktree_file(&r, "crlf.txt", "a\nb\nc\n").unwrap();
        assert_eq!(disk(&r, "crlf.txt"), b"a\r\nb\r\nc\r\n");

        // O texto já vindo com CRLF não duplica o \r.
        write_worktree_file(&r, "crlf.txt", "x\r\ny").unwrap();
        assert_eq!(disk(&r, "crlf.txt"), b"x\r\ny");

        put(&r, "lf.txt", b"a\nb\n");
        write_worktree_file(&r, "lf.txt", "a\r\nb\r\nc\n").unwrap();
        assert_eq!(disk(&r, "lf.txt"), b"a\nb\nc\n");

        put(&r, "vazio.txt", b"");
        write_worktree_file(&r, "vazio.txt", "a\nb").unwrap();
        assert_eq!(disk(&r, "vazio.txt"), b"a\nb");

        put(&r, "misto.txt", b"a\r\nb\r\nc\n");
        write_worktree_file(&r, "misto.txt", "a\nb\nc\n").unwrap();
        assert_eq!(disk(&r, "misto.txt"), b"a\r\nb\r\nc\r\n");
    }

    #[test]
    fn size_limit_counts_crlf_expansion() {
        let (_d, r) = repo();
        put(&r, "crlf.txt", b"a\r\n");
        let lines = "x\n".repeat(MAX_FILE_BYTES as usize / 2 - 10);
        assert!(lines.len() < MAX_FILE_BYTES as usize);
        assert!(write_worktree_file(&r, "crlf.txt", &lines).is_err());
        assert_eq!(disk(&r, "crlf.txt"), b"a\r\n");
    }

    #[cfg(unix)]
    #[test]
    fn write_keeps_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let (_d, r) = repo();
        put(&r, "run.sh", b"#!/bin/sh\n");
        std::fs::set_permissions(r.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        write_worktree_file(&r, "run.sh", "#!/bin/sh\necho\n").unwrap();
        let mode = std::fs::metadata(r.join("run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
    }

    #[tokio::test]
    async fn saved_file_shows_up_in_status() {
        let (_d, r) = repo();
        let git = GitCli::discover().await.unwrap();
        ops::init(&git, &r, None).await.unwrap();
        for (k, v) in [
            ("user.name", "Ana"),
            ("user.email", "a@e"),
            ("commit.gpgsign", "false"),
        ] {
            git.write(&r, &["config", k, v]).await.unwrap();
        }
        put(&r, "a.txt", b"um\n");
        ops::stage(&git, &r, &["a.txt".to_owned()]).await.unwrap();
        ops::commit(&git, &r, "primeiro", false, None, true, None)
            .await
            .unwrap();
        assert!(status::status(&git, &r).await.unwrap().files.is_empty());
        write_worktree_file(&r, "a.txt", "dois\n").unwrap();
        let st = status::status(&git, &r).await.unwrap();
        assert_eq!(st.files.len(), 1);
        assert_eq!(st.files[0].path, "a.txt");
    }
}
