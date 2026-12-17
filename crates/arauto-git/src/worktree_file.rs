//! Leitura e escrita de arquivos da árvore de trabalho, para o editor do app.
//!
//! No Unix o arquivo é aberto uma única vez, componente a componente a partir
//! da raiz (`openat` com `O_NOFOLLOW`), e leitura e escrita usam esse mesmo
//! descritor; assim ninguém consegue trocar uma pasta por um link simbólico
//! entre a checagem e o uso. Links simbólicos nunca são seguidos, nem os que
//! apontam para dentro do repositório. A gravação é atômica: arquivo
//! temporário na mesma pasta já aberta e `renameat` nela.
//!
//! No Windows não há equivalente simples de `O_NOFOLLOW`; lá o caminho é
//! resolvido com `canonicalize` e conferido antes do uso (melhor esforço, com
//! uma janela de corrida pequena que não foi fechada).

use std::ffi::OsStr;
use std::path::{Component, Path};

use arauto_core::{AppError, ErrorCode};

/// Limite de tamanho para abrir ou gravar no editor (5 MiB).
pub const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

fn err(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::Io, msg)
}

fn too_big() -> AppError {
    err("Arquivo grande demais para o editor (limite de 5 MB)")
}

fn not_found(rel: &str) -> AppError {
    err(format!("O arquivo não existe: {rel}"))
}

fn symlink_refused() -> AppError {
    err("Links simbólicos não são abertos no editor")
}

/// Valida o caminho relativo e devolve seus componentes (sem `.`).
fn components(rel: &str) -> Result<Vec<&OsStr>, AppError> {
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
    let mut out = Vec::new();
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(n) if n.eq_ignore_ascii_case(".git") => {
                return Err(err("Arquivos de dentro do .git não podem ser editados"));
            }
            Component::Normal(n) => out.push(n),
            Component::CurDir => {}
            _ => return Err(err("O caminho precisa ficar dentro do repositório")),
        }
    }
    if out.is_empty() {
        return Err(err("Caminho vazio"));
    }
    Ok(out)
}

/// Bytes de `rel`. Falha se for grande demais, ou não for um arquivo comum.
fn read_bytes(repo: &Path, rel: &str) -> Result<Vec<u8>, AppError> {
    let comps = components(rel)?;
    platform::read(repo, &comps, rel)
}

/// Troca o conteúdo de `rel` por `f(conteúdo atual)`, de forma atômica.
fn replace(
    repo: &Path,
    rel: &str,
    f: impl FnOnce(&[u8]) -> Result<Vec<u8>, AppError>,
) -> Result<(), AppError> {
    let comps = components(rel)?;
    platform::replace(repo, &comps, rel, f)
}

pub fn read_worktree_file(repo: &Path, path: &str) -> Result<String, AppError> {
    let bytes = read_bytes(repo, path)?;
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
    replace(repo, path, |existing| {
        let text = contents.replace("\r\n", "\n");
        let out = if uses_crlf(existing) {
            text.replace('\n', "\r\n")
        } else {
            text
        };
        // O limite vale para o que vai ao disco (CRLF aumenta o arquivo).
        if out.len() as u64 > MAX_FILE_BYTES {
            return Err(too_big());
        }
        Ok(out.into_bytes())
    })
}

#[cfg(unix)]
mod platform {
    use std::ffi::{OsStr, OsString};
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    use arauto_core::AppError;
    use rustix::fs::{AtFlags, CWD, Mode, OFlags, openat, renameat, unlinkat};
    use rustix::io::Errno;

    use super::{MAX_FILE_BYTES, err, not_found, symlink_refused, too_big};

    fn open_err(e: Errno, rel: &str) -> AppError {
        match e {
            Errno::NOENT => not_found(rel),
            Errno::LOOP | Errno::NOTDIR => symlink_refused(),
            e => err(format!("Não foi possível abrir {rel}: {e}")),
        }
    }

    /// Pasta que contém o arquivo (aberta por `openat` sem seguir links) e o nome dele.
    fn open_parent(
        repo: &Path,
        comps: &[&OsStr],
        rel: &str,
    ) -> Result<(OwnedFd, OsString), AppError> {
        let (name, dirs) = comps.split_last().expect("componentes não vazios");
        let mut dir = openat(
            CWD,
            repo,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| err(format!("Não foi possível abrir o repositório: {e}")))?;
        for d in dirs {
            dir = openat(
                &dir,
                *d,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|e| open_err(e, rel))?;
        }
        Ok((dir, (*name).to_owned()))
    }

    /// Abre o arquivo sem seguir link e sem travar em FIFO; confere que é comum e pequeno.
    fn open_file(dir: &OwnedFd, name: &OsStr, write: bool, rel: &str) -> Result<File, AppError> {
        let access = if write { OFlags::RDWR } else { OFlags::RDONLY };
        let fd = openat(
            dir,
            name,
            access | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| open_err(e, rel))?;
        let file = File::from(fd);
        let meta = file.metadata().map_err(AppError::from)?;
        if !meta.is_file() {
            return Err(err(format!("Não é um arquivo: {rel}")));
        }
        if meta.len() > MAX_FILE_BYTES {
            return Err(too_big());
        }
        Ok(file)
    }

    fn read_all(file: &mut File) -> Result<Vec<u8>, AppError> {
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(AppError::from)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(too_big());
        }
        Ok(bytes)
    }

    pub fn read(repo: &Path, comps: &[&OsStr], rel: &str) -> Result<Vec<u8>, AppError> {
        let (dir, name) = open_parent(repo, comps, rel)?;
        read_all(&mut open_file(&dir, &name, false, rel)?)
    }

    pub fn replace(
        repo: &Path,
        comps: &[&OsStr],
        rel: &str,
        f: impl FnOnce(&[u8]) -> Result<Vec<u8>, AppError>,
    ) -> Result<(), AppError> {
        let (dir, name) = open_parent(repo, comps, rel)?;
        let mut file = open_file(&dir, &name, true, rel)?;
        let existing = read_all(&mut file)?;
        let out = f(&existing)?;
        let mode = file.metadata().map_err(AppError::from)?.mode() & 0o7777;

        // Temporário na mesma pasta (já aberta), depois `renameat` nela: nunca
        // aparece um arquivo pela metade e o nome final não é seguido.
        let tmp = OsString::from(format!(
            ".arauto-save-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let fd = openat(
            &dir,
            &tmp,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )
        .map_err(|e| err(format!("Não foi possível gravar {rel}: {e}")))?;
        let mut tmp_file = File::from(fd);
        let written = (|| -> Result<(), AppError> {
            rustix::fs::fchmod(&tmp_file, Mode::from_raw_mode(mode as _))
                .map_err(|e| err(format!("Não foi possível gravar {rel}: {e}")))?;
            tmp_file.write_all(&out).map_err(AppError::from)?;
            tmp_file.sync_all().map_err(AppError::from)?;
            renameat(&dir, &tmp, &dir, &name)
                .map_err(|e| err(format!("Não foi possível gravar {rel}: {e}")))
        })();
        if written.is_err() {
            let _ = unlinkat(&dir, &tmp, AtFlags::empty());
        }
        written
    }
}

#[cfg(not(unix))]
mod platform {
    use std::ffi::OsStr;
    use std::path::{Component, Path, PathBuf};

    use arauto_core::AppError;

    use super::{MAX_FILE_BYTES, err, not_found, too_big};

    /// Caminho real de `rel`, conferido contra a raiz (melhor esforço).
    fn resolve(repo: &Path, comps: &[&OsStr], rel: &str) -> Result<PathBuf, AppError> {
        let root = repo.canonicalize().map_err(AppError::from)?;
        let full = comps
            .iter()
            .fold(root.clone(), |p, c| p.join(c))
            .canonicalize()
            .map_err(|_| not_found(rel))?;
        let inside = full
            .strip_prefix(&root)
            .map_err(|_| err("O caminho precisa ficar dentro do repositório"))?;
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

    pub fn read(repo: &Path, comps: &[&OsStr], rel: &str) -> Result<Vec<u8>, AppError> {
        let full = resolve(repo, comps, rel)?;
        if std::fs::metadata(&full).map_err(AppError::from)?.len() > MAX_FILE_BYTES {
            return Err(too_big());
        }
        std::fs::read(&full).map_err(AppError::from)
    }

    pub fn replace(
        repo: &Path,
        comps: &[&OsStr],
        rel: &str,
        f: impl FnOnce(&[u8]) -> Result<Vec<u8>, AppError>,
    ) -> Result<(), AppError> {
        let full = resolve(repo, comps, rel)?;
        let existing = read(repo, comps, rel)?;
        let out = f(&existing)?;
        std::fs::write(&full, out).map_err(AppError::from)
    }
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

        // Links simbólicos nunca são seguidos, nem os que apontam para dentro.
        assert!(read_worktree_file(&r, "ok").is_err());
        assert!(write_worktree_file(&r, "ok", "novo").is_err());
        assert_eq!(disk(&r, "src/real.txt"), b"dentro");
        symlink(r.join("src"), r.join("pasta-dentro")).unwrap();
        assert!(read_worktree_file(&r, "pasta-dentro/real.txt").is_err());
    }

    /// Corrida: enquanto lê e grava, outra thread troca a pasta `d` por um
    /// link para fora do repositório e volta. Nada de fora pode ser lido nem mudar.
    #[cfg(unix)]
    #[test]
    fn swapping_directory_for_symlink_never_escapes() {
        use std::os::unix::fs::symlink;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        let (d, r) = repo();
        let outside = d.path().join("fora");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("f"), "SEGREDO").unwrap();
        std::fs::create_dir_all(r.join("d")).unwrap();
        put(&r, "d/f", b"dentro");

        let stop = AtomicBool::new(false);
        let (mut leaked, mut changed) = (false, false);
        std::thread::scope(|s| {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let _ = std::fs::rename(r.join("d"), r.join("d_bak"));
                    let _ = symlink(&outside, r.join("d"));
                    let _ = std::fs::remove_file(r.join("d"));
                    let _ = std::fs::rename(r.join("d_bak"), r.join("d"));
                }
            });
            let end = Instant::now() + Duration::from_millis(2500);
            while Instant::now() < end && !leaked && !changed {
                if read_worktree_file(&r, "d/f").is_ok_and(|t| t == "SEGREDO") {
                    leaked = true;
                }
                let _ = write_worktree_file(&r, "d/f", "invasor");
                if std::fs::read(outside.join("f")).unwrap() != b"SEGREDO" {
                    changed = true;
                }
            }
            stop.store(true, Ordering::Relaxed);
        });
        assert!(!leaked, "leu um arquivo de fora do repositório");
        assert!(!changed, "gravou num arquivo de fora do repositório");
    }

    #[test]
    fn write_leaves_no_temporary_file() {
        let (_d, r) = repo();
        put(&r, "src/a.txt", b"um\n");
        write_worktree_file(&r, "src/a.txt", "dois\n").unwrap();
        assert!(write_worktree_file(&r, "src/a.txt", &"a".repeat(6 << 20)).is_err());
        let names: Vec<_> = std::fs::read_dir(r.join("src"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["a.txt"]);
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
