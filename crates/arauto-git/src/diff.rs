//! Diffs (árvore de trabalho, stage e commits) e aplicação de hunks.

use std::path::Path;

use arauto_core::{AppError, ErrorCode};
use serde::Serialize;
use ts_rs::TS;

use crate::{GitCli, RunOpts};

/// Acima disso o diff de um arquivo não é mostrado linha a linha.
const MAX_LINES_PER_FILE: usize = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LineKind {
    Context,
    Add,
    Del,
    /// `\ No newline at end of file`
    NoNewline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_no: Option<u32>,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_no: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Hunk {
    /// Linha `@@ -a,b +c,d @@ ...` completa; identifica o hunk ao aplicar.
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct FileDiff {
    pub path: String,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub binary: bool,
    /// Diff grande demais para exibir; `hunks` vem vazio.
    pub too_large: bool,
    pub hunks: Vec<Hunk>,
    /// Linhas de cabeçalho (`diff --git`, `---`, `+++`, modos), para remontar patches.
    #[serde(skip)]
    header: Vec<String>,
}

fn strip_path(p: &str, prefix: &str) -> Option<String> {
    let p = p.trim_end_matches('\t');
    if p == "/dev/null" {
        return None;
    }
    Some(p.strip_prefix(prefix).unwrap_or(p).to_owned())
}

fn hunk_start(header: &str) -> (u32, u32) {
    // @@ -12,3 +14,5 @@
    let mut old = 0;
    let mut new = 0;
    for part in header.split(' ').skip(1).take(2) {
        let num = part[1..]
            .split(',')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        if part.starts_with('-') {
            old = num;
        } else {
            new = num;
        }
    }
    (old, new)
}

/// Interpreta a saída unificada do `git diff`/`git diff-tree -p`.
pub fn parse(out: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let (mut old_no, mut new_no) = (0u32, 0u32);
    let mut lines_in_file = 0usize;
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            // Caminho provisório; `---`/`+++` ou rename/Binary o corrigem.
            let path = rest
                .rsplit_once(" b/")
                .map(|(_, b)| b)
                .unwrap_or(rest)
                .to_owned();
            files.push(FileDiff {
                path,
                old_path: None,
                binary: false,
                too_large: false,
                hunks: Vec::new(),
                header: vec![line.to_owned()],
            });
            lines_in_file = 0;
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if file.hunks.is_empty() && !line.starts_with("@@") {
            file.header.push(line.to_owned());
            if let Some(p) = line.strip_prefix("--- ") {
                file.old_path = strip_path(p, "a/");
            } else if let Some(p) = line.strip_prefix("+++ ") {
                if let Some(p) = strip_path(p, "b/") {
                    file.path = p;
                }
            } else if let Some(p) = line.strip_prefix("rename from ") {
                file.old_path = Some(p.to_owned());
            } else if let Some(p) = line.strip_prefix("rename to ") {
                file.path = p.to_owned();
            } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
                file.binary = true;
            }
            continue;
        }
        if file.too_large {
            continue;
        }
        if line.starts_with("@@") {
            (old_no, new_no) = hunk_start(line);
            file.hunks.push(Hunk {
                header: line.to_owned(),
                lines: Vec::new(),
            });
            continue;
        }
        lines_in_file += 1;
        if lines_in_file > MAX_LINES_PER_FILE {
            file.too_large = true;
            file.hunks.clear();
            continue;
        }
        let Some(hunk) = file.hunks.last_mut() else {
            continue;
        };
        let (kind, text) = match line.as_bytes().first() {
            Some(b'+') => (LineKind::Add, &line[1..]),
            Some(b'-') => (LineKind::Del, &line[1..]),
            Some(b'\\') => (LineKind::NoNewline, line),
            Some(b' ') => (LineKind::Context, &line[1..]),
            None => (LineKind::Context, ""),
            _ => continue,
        };
        let (o, n) = match kind {
            LineKind::Context => (Some(old_no), Some(new_no)),
            LineKind::Del => (Some(old_no), None),
            LineKind::Add => (None, Some(new_no)),
            LineKind::NoNewline => (None, None),
        };
        if o.is_some() {
            old_no += 1;
        }
        if n.is_some() {
            new_no += 1;
        }
        hunk.lines.push(DiffLine {
            kind,
            text: text.to_owned(),
            old_no: o,
            new_no: n,
        });
    }
    // Arquivo sem mudança de conteúdo (só modo, por exemplo) também aparece.
    for f in &mut files {
        if f.path.is_empty() {
            f.path = f.old_path.clone().unwrap_or_default();
        }
    }
    files
}

impl FileDiff {
    /// Patch com só o hunk `index`, pronto para `git apply`.
    fn hunk_patch(&self, index: usize) -> Option<String> {
        let hunk = self.hunks.get(index)?;
        let mut patch = String::new();
        for h in &self.header {
            patch.push_str(h);
            patch.push('\n');
        }
        patch.push_str(&hunk.header);
        patch.push('\n');
        for l in &hunk.lines {
            match l.kind {
                LineKind::Context => patch.push(' '),
                LineKind::Add => patch.push('+'),
                LineKind::Del => patch.push('-'),
                LineKind::NoNewline => {}
            }
            patch.push_str(&l.text);
            patch.push('\n');
        }
        Some(patch)
    }

    /// Patch com só as linhas `selected` (índices em `hunk.lines`) do hunk
    /// `index`. As outras mudanças ficam como estão no lado que o patch
    /// precisa encontrar: aplicando para frente (stage), remoção não marcada
    /// vira contexto e adição não marcada sai; ao contrário (unstage,
    /// descartar), adição não marcada vira contexto e remoção não marcada sai.
    /// `None` se nenhuma linha marcada for uma mudança.
    fn lines_patch(&self, index: usize, selected: &[usize], reverse: bool) -> Option<String> {
        let hunk = self.hunks.get(index)?;
        let picked = |i: usize| selected.contains(&i);
        if !hunk
            .lines
            .iter()
            .enumerate()
            .any(|(i, l)| picked(i) && matches!(l.kind, LineKind::Add | LineKind::Del))
        {
            return None;
        }
        let mut body = String::new();
        let (mut old_len, mut new_len) = (0u32, 0u32);
        let mut kept_previous = false;
        for (i, l) in hunk.lines.iter().enumerate() {
            let prefix = match (l.kind, picked(i), reverse) {
                (LineKind::Context, ..) => Some(' '),
                (LineKind::Add, true, _) => Some('+'),
                (LineKind::Del, true, _) => Some('-'),
                (LineKind::Del, false, false) | (LineKind::Add, false, true) => Some(' '),
                (LineKind::Add, false, false) | (LineKind::Del, false, true) => None,
                (LineKind::NoNewline, ..) => {
                    if kept_previous {
                        body.push_str(&l.text);
                        body.push('\n');
                    }
                    continue;
                }
            };
            kept_previous = prefix.is_some();
            let Some(prefix) = prefix else { continue };
            match prefix {
                ' ' => {
                    old_len += 1;
                    new_len += 1;
                }
                '-' => old_len += 1,
                _ => new_len += 1,
            }
            body.push(prefix);
            body.push_str(&l.text);
            body.push('\n');
        }
        // Os inícios continuam os do hunk original; o `--recount` do apply
        // confere as contagens.
        let (old_start, new_start) = hunk_start(&hunk.header);
        let mut patch = String::new();
        for h in &self.header {
            patch.push_str(h);
            patch.push('\n');
        }
        patch.push_str(&format!(
            "@@ -{old_start},{old_len} +{new_start},{new_len} @@\n"
        ));
        patch.push_str(&body);
        Some(patch)
    }
}

/// `--no-ext-diff` e `--no-textconv`: não executar programas definidos na
/// configuração do repositório só para mostrar um diff.
/// `--ignore-submodules=dirty`: não entra na árvore de trabalho dos submódulos
/// (onde rodariam filtros da configuração deles); mudança do commit apontado
/// pelo submódulo continua aparecendo. Na linha de comando, vence o
/// `submodule.<nome>.ignore` do `.gitmodules`.
const DIFF_FLAGS: &[&str] = &[
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--ignore-submodules=dirty",
    "-U3",
    "-M",
];

fn diff_args<'a>(head: &[&'a str], tail: &[&'a str]) -> Vec<&'a str> {
    let mut v = vec!["--literal-pathspecs", "-c", "core.quotePath=false"];
    v.extend_from_slice(head);
    v.extend_from_slice(DIFF_FLAGS);
    v.extend_from_slice(tail);
    v
}

/// Diff de um arquivo: do index para a árvore (`staged = false`) ou do HEAD
/// para o index (`staged = true`). Arquivo não rastreado aparece todo como novo.
pub async fn file_diff(
    git: &GitCli,
    repo: &Path,
    path: &str,
    staged: bool,
    untracked: bool,
) -> Result<FileDiff, AppError> {
    let out = if untracked {
        let args = diff_args(&["diff", "--no-index"], &["--", "/dev/null", path]);
        git.run(
            repo,
            &args,
            RunOpts {
                ok_codes: &[1],
                read_only: true,
                ..Default::default()
            },
        )
        .await?
    } else {
        let head: &[&str] = if staged {
            &["diff", "--cached"]
        } else {
            &["diff"]
        };
        let args = diff_args(head, &["--", path]);
        git.run(
            repo,
            &args,
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?
    };
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(parse(&text).into_iter().next().unwrap_or(FileDiff {
        path: path.to_owned(),
        old_path: None,
        binary: false,
        too_large: false,
        hunks: Vec::new(),
        header: Vec::new(),
    }))
}

/// Tamanho de um commit em relação ao primeiro pai, para a coluna de alterações.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct CommitStat {
    pub id: String,
    pub files: u32,
    /// Linhas; arquivos binários contam só em `files`.
    pub additions: u32,
    pub deletions: u32,
}

/// Estatísticas de vários commits num processo só (`diff-tree --stdin`).
pub async fn commit_stats(
    git: &GitCli,
    repo: &Path,
    ids: &[String],
) -> Result<Vec<CommitStat>, AppError> {
    let mut input = String::new();
    for id in ids {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::new(ErrorCode::Internal, "id de commit inválido"));
        }
        input.push_str(id);
        input.push('\n');
    }
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let out = git
        .run(
            repo,
            &[
                "diff-tree",
                "--stdin",
                "-r",
                "--root",
                "-m",
                "--first-parent",
                "--numstat",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=dirty",
            ],
            RunOpts {
                stdin: Some(input.as_bytes()),
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(parse_stats(&out.stdout_str()))
}

/// Saída do `diff-tree --stdin --numstat`: uma linha com o id do commit e,
/// abaixo, `adições<TAB>remoções<TAB>caminho` (`-` para binário).
fn parse_stats(out: &str) -> Vec<CommitStat> {
    let mut stats: Vec<CommitStat> = Vec::new();
    // Com `-m`, um merge sai uma vez por pai; vale só a primeira (primeiro pai).
    let mut skipping = false;
    for line in out.lines() {
        // `<id>` ou, em merge, `<id> (from <pai>)`.
        let first = line.split(' ').next().unwrap_or("");
        let is_id = !line.contains('\t')
            && (first.len() == 40 || first.len() == 64)
            && first.bytes().all(|b| b.is_ascii_hexdigit());
        if is_id {
            skipping = stats.iter().any(|s| s.id == first);
            if skipping {
                continue;
            }
            stats.push(CommitStat {
                id: first.to_owned(),
                files: 0,
                additions: 0,
                deletions: 0,
            });
            continue;
        }
        if skipping {
            continue;
        }
        let (Some(cur), Some((add, rest))) = (stats.last_mut(), line.split_once('\t')) else {
            continue;
        };
        let Some((del, _path)) = rest.split_once('\t') else {
            continue;
        };
        cur.files += 1;
        cur.additions += add.parse().unwrap_or(0);
        cur.deletions += del.parse().unwrap_or(0);
    }
    stats
}

/// Mudanças de um commit em relação ao primeiro pai (ou à árvore vazia, na raiz).
pub async fn commit_diff(
    git: &GitCli,
    repo: &Path,
    commit: &str,
) -> Result<Vec<FileDiff>, AppError> {
    if !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AppError::new(ErrorCode::Internal, "id de commit inválido"));
    }
    let args = diff_args(
        &[
            "diff-tree",
            "-r",
            "-p",
            "--root",
            "-m",
            "--first-parent",
            "--no-commit-id",
        ],
        &[commit],
    );
    let out = git
        .run(
            repo,
            &args,
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(parse(&String::from_utf8_lossy(&out.stdout)))
}

/// Maior imagem (por lado) que a interface carrega.
pub const MAX_BLOB_BYTES: u64 = 20 * 1024 * 1024;

/// Bytes de `path` na revisão `rev` (ver o contrato em `docs/specs/S10-diff-imagens.md`).
pub async fn file_blob(
    git: &GitCli,
    repo: &Path,
    rev: &str,
    path: &str,
) -> Result<Vec<u8>, AppError> {
    file_blob_limited(git, repo, rev, path, MAX_BLOB_BYTES).await
}

async fn file_blob_limited(
    git: &GitCli,
    repo: &Path,
    rev: &str,
    path: &str,
    max: u64,
) -> Result<Vec<u8>, AppError> {
    let bad_path = || AppError::new(ErrorCode::Internal, "caminho inválido");
    let bad_rev = || AppError::new(ErrorCode::Internal, "revisão inválida");
    let too_big = || {
        AppError::new(
            ErrorCode::Io,
            "arquivo maior que 20 MB: não é exibido como imagem",
        )
    };
    if path.is_empty()
        || path.contains(['\0', '\n'])
        || !Path::new(path)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(bad_path());
    }
    if rev.is_empty() {
        return work_tree_blob(repo, path, max).await;
    }
    let base = rev.strip_suffix('^').unwrap_or(rev);
    let valid = rev == ":0"
        || base == "HEAD"
        || ((4..=64).contains(&base.len()) && base.bytes().all(|b| b.is_ascii_hexdigit()));
    if !valid {
        return Err(bad_rev());
    }
    let spec = if rev == ":0" {
        format!(":0:{path}")
    } else {
        format!("{rev}:{path}")
    };
    let line = git
        .run(
            repo,
            &["cat-file", "--batch-check"],
            RunOpts {
                stdin: Some(format!("{spec}\n").as_bytes()),
                read_only: true,
                ..Default::default()
            },
        )
        .await?
        .stdout_str();
    let mut parts = line.split_whitespace();
    let (Some(oid), Some("blob"), Some(size)) = (parts.next(), parts.next(), parts.next()) else {
        return Ok(Vec::new());
    };
    if size.parse::<u64>().map_err(|_| bad_rev())? > max {
        return Err(too_big());
    }
    let out = git
        .run(
            repo,
            &["cat-file", "blob", oid],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(out.stdout)
}

async fn work_tree_blob(repo: &Path, path: &str, max: u64) -> Result<Vec<u8>, AppError> {
    let (repo, path) = (repo.to_owned(), path.to_owned());
    tokio::task::spawn_blocking(move || work_tree_blob_sync(&repo, &path, max))
        .await
        .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?
}

fn work_tree_blob_sync(repo: &Path, path: &str, max: u64) -> Result<Vec<u8>, AppError> {
    let symlink = || AppError::new(ErrorCode::Io, "link simbólico não é exibido como imagem");
    let file = repo.join(path);
    let meta = match std::fs::symlink_metadata(&file) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    if meta.file_type().is_symlink() {
        return Err(symlink());
    }
    if !meta.is_file() {
        return Ok(Vec::new());
    }
    let (real, root) = (std::fs::canonicalize(&file)?, std::fs::canonicalize(repo)?);
    if !real.starts_with(&root) {
        return Err(symlink());
    }
    if meta.len() > max {
        return Err(AppError::new(
            ErrorCode::Io,
            "arquivo maior que 20 MB: não é exibido como imagem",
        ));
    }
    Ok(std::fs::read(real)?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum HunkAction {
    /// Do diff não staged para o index.
    Stage,
    /// Do diff staged de volta para a árvore.
    Unstage,
    /// Descarta da árvore de trabalho (não dá para desfazer pelo git).
    Discard,
}

/// Aplica um hunk. `expected_header` garante que o diff não mudou desde que a
/// interface o mostrou.
pub async fn apply_hunk(
    git: &GitCli,
    repo: &Path,
    path: &str,
    index: usize,
    expected_header: &str,
    action: HunkAction,
) -> Result<(), AppError> {
    apply(git, repo, path, index, expected_header, None, action).await
}

/// Aplica só algumas linhas (índices em `hunk.lines`) de um hunk.
pub async fn apply_lines(
    git: &GitCli,
    repo: &Path,
    path: &str,
    index: usize,
    expected_header: &str,
    lines: &[usize],
    action: HunkAction,
) -> Result<(), AppError> {
    apply(git, repo, path, index, expected_header, Some(lines), action).await
}

async fn apply(
    git: &GitCli,
    repo: &Path,
    path: &str,
    index: usize,
    expected_header: &str,
    lines: Option<&[usize]>,
    action: HunkAction,
) -> Result<(), AppError> {
    let staged = action == HunkAction::Unstage;
    let diff = file_diff(git, repo, path, staged, false).await?;
    let stale = || {
        AppError::new(
            ErrorCode::GitFailed,
            "O arquivo mudou desde que o diff foi exibido",
        )
        .with_action("Atualize o diff e tente de novo")
    };
    // O patch só pode tocar o arquivo pedido, e o hunk tem que ser o que foi exibido.
    if diff.path != path
        || diff.hunks.get(index).map(|h| h.header.as_str()) != Some(expected_header)
    {
        return Err(stale());
    }
    let patch = match lines {
        None => diff.hunk_patch(index).ok_or_else(stale)?,
        Some(lines) => diff
            .lines_patch(index, lines, action != HunkAction::Stage)
            .ok_or_else(|| {
                AppError::new(ErrorCode::GitFailed, "Nenhuma linha alterada foi marcada")
            })?,
    };
    let args: &[&str] = match action {
        HunkAction::Stage => &["apply", "--cached", "--recount", "--whitespace=nowarn", "-"],
        HunkAction::Unstage => &[
            "apply",
            "--cached",
            "-R",
            "--recount",
            "--whitespace=nowarn",
            "-",
        ],
        HunkAction::Discard => &["apply", "-R", "--recount", "--whitespace=nowarn", "-"],
    };
    git.run(
        repo,
        args,
        RunOpts {
            stdin: Some(patch.as_bytes()),
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_numstat_per_commit() {
        let a = "a".repeat(40);
        let b = "b".repeat(64);
        let out = format!("{a}\n3\t1\tsrc/x.rs\n-\t-\timg.png\n{b} (from {a})\n10\t0\tnovo.txt\n");
        let s = parse_stats(&out);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].files, s[0].additions, s[0].deletions), (2, 3, 1));
        assert_eq!((s[1].id.len(), s[1].files, s[1].additions), (64, 1, 10));
    }

    const SAMPLE: &str = "\
diff --git a/src/a.rs b/src/a.rs
index 111..222 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,3 @@ fn main
 um
-dois
+DOIS
 tres
@@ -10,2 +10,3 @@
 dez
+onze
 doze
\\ No newline at end of file
diff --git a/velho.txt b/novo.txt
similarity index 90%
rename from velho.txt
rename to novo.txt
diff --git a/img.png b/img.png
index 1..2 100644
Binary files a/img.png and b/img.png differ
";

    #[test]
    fn parses_files_hunks_and_line_numbers() {
        let files = parse(SAMPLE);
        assert_eq!(files.len(), 3);
        let a = &files[0];
        assert_eq!(
            (a.path.as_str(), a.old_path.as_deref()),
            ("src/a.rs", Some("src/a.rs"))
        );
        assert_eq!(a.hunks.len(), 2);
        assert_eq!(a.hunks[0].header, "@@ -1,3 +1,3 @@ fn main");
        let l = &a.hunks[0].lines;
        assert_eq!(
            (l[1].kind, l[1].old_no, l[1].new_no),
            (LineKind::Del, Some(2), None)
        );
        assert_eq!(
            (l[2].kind, l[2].old_no, l[2].new_no),
            (LineKind::Add, None, Some(2))
        );
        assert_eq!((l[3].old_no, l[3].new_no), (Some(3), Some(3)));
        let h2 = &a.hunks[1].lines;
        assert_eq!((h2[1].kind, h2[1].new_no), (LineKind::Add, Some(11)));
        assert_eq!(h2[3].kind, LineKind::NoNewline);

        assert_eq!(
            (files[1].path.as_str(), files[1].old_path.as_deref()),
            ("novo.txt", Some("velho.txt"))
        );
        assert!(files[1].hunks.is_empty());
        assert!(files[2].binary);
    }

    #[test]
    fn hunk_patch_reproduces_the_hunk() {
        let files = parse(SAMPLE);
        let p = files[0].hunk_patch(1).unwrap();
        assert!(p.starts_with("diff --git a/src/a.rs b/src/a.rs\nindex 111..222 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -10,2 +10,3 @@\n"));
        assert!(p.ends_with(" dez\n+onze\n doze\n\\ No newline at end of file\n"));
    }

    async fn repo_with_two_hunks() -> (tempfile::TempDir, GitCli) {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path();
        git.write(p, &["init", "-q", "-b", "main"]).await.unwrap();
        let original: String = (1..=20).map(|i| format!("linha {i}\n")).collect();
        std::fs::write(p.join("f.txt"), &original).unwrap();
        git.write(p, &["add", "."]).await.unwrap();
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
                "base",
            ],
        )
        .await
        .unwrap();
        let changed = original
            .replace("linha 2\n", "linha DOIS\n")
            .replace("linha 19\n", "linha DEZENOVE\n");
        std::fs::write(p.join("f.txt"), changed).unwrap();
        (dir, git)
    }

    #[tokio::test]
    async fn stage_unstage_and_discard_a_single_hunk() {
        let (dir, git) = repo_with_two_hunks().await;
        let p = dir.path();
        let d = file_diff(&git, p, "f.txt", false, false).await.unwrap();
        assert_eq!(d.hunks.len(), 2);

        // Stage só do segundo hunk.
        apply_hunk(&git, p, "f.txt", 1, &d.hunks[1].header, HunkAction::Stage)
            .await
            .unwrap();
        let staged = file_diff(&git, p, "f.txt", true, false).await.unwrap();
        assert_eq!(staged.hunks.len(), 1);
        assert!(
            staged.hunks[0]
                .lines
                .iter()
                .any(|l| l.text == "linha DEZENOVE")
        );
        let unstaged = file_diff(&git, p, "f.txt", false, false).await.unwrap();
        assert_eq!(unstaged.hunks.len(), 1);
        assert!(
            unstaged.hunks[0]
                .lines
                .iter()
                .any(|l| l.text == "linha DOIS")
        );

        // Unstage de volta.
        apply_hunk(
            &git,
            p,
            "f.txt",
            0,
            &staged.hunks[0].header,
            HunkAction::Unstage,
        )
        .await
        .unwrap();
        assert!(
            file_diff(&git, p, "f.txt", true, false)
                .await
                .unwrap()
                .hunks
                .is_empty()
        );

        // Descarta o primeiro hunk da árvore de trabalho.
        let d = file_diff(&git, p, "f.txt", false, false).await.unwrap();
        apply_hunk(&git, p, "f.txt", 0, &d.hunks[0].header, HunkAction::Discard)
            .await
            .unwrap();
        let content = std::fs::read_to_string(p.join("f.txt")).unwrap();
        assert!(content.contains("linha 2\n") && content.contains("linha DEZENOVE\n"));
    }

    /// Repositório com um hunk que troca duas linhas e acrescenta uma.
    async fn repo_with_block_change() -> (tempfile::TempDir, GitCli) {
        let (dir, git) = repo_with_two_hunks().await;
        let p = dir.path();
        let original: String = (1..=20).map(|i| format!("linha {i}\n")).collect();
        let changed = original
            .replace("linha 5\n", "linha CINCO\n")
            .replace("linha 6\n", "linha SEIS\nlinha NOVA\n");
        std::fs::write(p.join("f.txt"), changed).unwrap();
        (dir, git)
    }

    fn line_index(d: &FileDiff, kind: LineKind, text: &str) -> usize {
        d.hunks[0]
            .lines
            .iter()
            .position(|l| l.kind == kind && l.text == text)
            .unwrap()
    }

    #[tokio::test]
    async fn stage_unstage_and_discard_single_lines() {
        let (dir, git) = repo_with_block_change().await;
        let p = dir.path();
        let d = file_diff(&git, p, "f.txt", false, false).await.unwrap();
        assert_eq!(d.hunks.len(), 1);

        // Stage só da troca da linha 5 (a remoção e a adição dela).
        let picked = [
            line_index(&d, LineKind::Del, "linha 5"),
            line_index(&d, LineKind::Add, "linha CINCO"),
        ];
        apply_lines(
            &git,
            p,
            "f.txt",
            0,
            &d.hunks[0].header,
            &picked,
            HunkAction::Stage,
        )
        .await
        .unwrap();
        let index = git
            .run(p, &["show", ":f.txt"], RunOpts::default())
            .await
            .unwrap();
        let index = String::from_utf8_lossy(&index.stdout).into_owned();
        // A remoção não marcada (linha 6) vira contexto antes das adições,
        // como no `git add -p`.
        assert!(index.contains("linha 4\nlinha 6\nlinha CINCO\nlinha 7\n"));
        assert!(!index.contains("linha 5\n") && !index.contains("NOVA"));

        // Ainda falta a linha 6 e a nova fora do stage.
        let rest = file_diff(&git, p, "f.txt", false, false).await.unwrap();
        assert!(rest.hunks[0].lines.iter().any(|l| l.text == "linha NOVA"));
        assert!(
            rest.hunks[0]
                .lines
                .iter()
                .any(|l| l.kind == LineKind::Add && l.text == "linha SEIS")
        );

        // Unstage da mesma troca, linha a linha.
        let staged = file_diff(&git, p, "f.txt", true, false).await.unwrap();
        let picked = [
            line_index(&staged, LineKind::Del, "linha 5"),
            line_index(&staged, LineKind::Add, "linha CINCO"),
        ];
        apply_lines(
            &git,
            p,
            "f.txt",
            0,
            &staged.hunks[0].header,
            &picked,
            HunkAction::Unstage,
        )
        .await
        .unwrap();
        assert!(
            file_diff(&git, p, "f.txt", true, false)
                .await
                .unwrap()
                .hunks
                .is_empty()
        );

        // Descarta só a linha nova da árvore de trabalho.
        let d = file_diff(&git, p, "f.txt", false, false).await.unwrap();
        let picked = [line_index(&d, LineKind::Add, "linha NOVA")];
        apply_lines(
            &git,
            p,
            "f.txt",
            0,
            &d.hunks[0].header,
            &picked,
            HunkAction::Discard,
        )
        .await
        .unwrap();
        let content = std::fs::read_to_string(p.join("f.txt")).unwrap();
        assert!(content.contains("linha CINCO\nlinha SEIS\nlinha 7\n"));

        // Nenhuma mudança marcada: erro, nada muda.
        let d = file_diff(&git, p, "f.txt", false, false).await.unwrap();
        let ctx = d.hunks[0]
            .lines
            .iter()
            .position(|l| l.kind == LineKind::Context)
            .unwrap();
        assert!(
            apply_lines(
                &git,
                p,
                "f.txt",
                0,
                &d.hunks[0].header,
                &[ctx],
                HunkAction::Stage
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn stale_header_is_rejected() {
        let (dir, git) = repo_with_two_hunks().await;
        let err = apply_hunk(
            &git,
            dir.path(),
            "f.txt",
            0,
            "@@ -1,1 +1,1 @@",
            HunkAction::Stage,
        )
        .await
        .unwrap_err();
        assert!(err.message.contains("mudou"));
    }

    #[tokio::test]
    async fn untracked_and_commit_diffs() {
        let (dir, git) = repo_with_two_hunks().await;
        let p = dir.path();
        std::fs::write(p.join("novo arquivo.txt"), "a\nb\n").unwrap();
        let d = file_diff(&git, p, "novo arquivo.txt", false, true)
            .await
            .unwrap();
        assert_eq!(d.path, "novo arquivo.txt");
        assert_eq!(d.hunks[0].lines.len(), 2);

        let head = git
            .read(p, &["rev-parse", "HEAD"])
            .await
            .unwrap()
            .stdout_str();
        let files = commit_diff(&git, p, head.trim()).await.unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "f.txt");
        assert_eq!(files[0].hunks[0].lines.len(), 20);
        assert!(commit_diff(&git, p, "HEAD; rm -rf /").await.is_err());
    }

    // --- file_blob ---

    /// PNG falso, mas binário de verdade (assinatura + NUL), distinto por `tag`.
    fn png(tag: &str) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        v.extend_from_slice(tag.as_bytes());
        v.extend_from_slice(&[0, 1, 2, 255]);
        v
    }

    const IMG: &str = "img/foto antiga ç.png";

    /// Repositório com `IMG` em quatro versões: A (commit 1), B (commit 2, HEAD),
    /// C no índice e D na árvore de trabalho.
    async fn image_repo(format: &str) -> (tempfile::TempDir, GitCli) {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path();
        git.write(
            p,
            &[
                "init",
                "-q",
                "-b",
                "main",
                &format!("--object-format={format}"),
            ],
        )
        .await
        .unwrap();
        for (k, v) in [
            ("user.name", "T"),
            ("user.email", "t@e"),
            ("commit.gpgsign", "false"),
        ] {
            git.write(p, &["config", k, v]).await.unwrap();
        }
        std::fs::create_dir_all(p.join("img")).unwrap();
        for (tag, msg) in [("A", "um"), ("B", "dois")] {
            std::fs::write(p.join(IMG), png(tag)).unwrap();
            git.write(p, &["add", "."]).await.unwrap();
            git.write(p, &["commit", "-q", "-m", msg]).await.unwrap();
        }
        std::fs::write(p.join(IMG), png("C")).unwrap();
        git.write(p, &["add", "."]).await.unwrap();
        std::fs::write(p.join(IMG), png("D")).unwrap();
        (dir, git)
    }

    async fn rev_of(git: &GitCli, p: &Path, r: &str) -> String {
        git.read(p, &["rev-parse", r])
            .await
            .unwrap()
            .stdout_str()
            .trim()
            .to_owned()
    }

    #[tokio::test]
    async fn file_blob_reads_commit_index_and_worktree() {
        for format in ["sha1", "sha256"] {
            let (dir, git) = image_repo(format).await;
            let p = dir.path();
            let head = rev_of(&git, p, "HEAD").await;
            let first = rev_of(&git, p, "HEAD~1").await;
            let read = |r: String| {
                let git = git.clone();
                async move { file_blob(&git, p, &r, IMG).await.unwrap() }
            };
            assert_eq!(read(head.clone()).await, png("B"), "{format}: commit");
            assert_eq!(read("HEAD".into()).await, png("B"), "{format}: HEAD");
            assert_eq!(read(format!("{head}^")).await, png("A"), "{format}: pai");
            assert_eq!(read(first).await, png("A"), "{format}: primeiro commit");
            assert_eq!(read(":0".into()).await, png("C"), "{format}: índice");
            assert_eq!(read(String::new()).await, png("D"), "{format}: árvore");
        }
    }

    #[tokio::test]
    async fn file_blob_is_empty_when_the_side_does_not_exist() {
        let (dir, git) = image_repo("sha1").await;
        let p = dir.path();
        let first = rev_of(&git, p, "HEAD~1").await;
        // Commit raiz não tem pai.
        let root_parent = format!("{first}^");
        assert!(
            file_blob(&git, p, &root_parent, IMG)
                .await
                .unwrap()
                .is_empty()
        );
        // Caminho que não existe nessa revisão, no índice e na árvore.
        for r in ["HEAD", ":0", ""] {
            let blob = file_blob(&git, p, r, "img/nao-existe.png").await.unwrap();
            assert!(blob.is_empty(), "{r:?}");
        }
        // Pasta não é blob.
        assert!(file_blob(&git, p, "HEAD", "img").await.unwrap().is_empty());
        assert!(file_blob(&git, p, "", "img").await.unwrap().is_empty());
        // Arquivo removido da árvore de trabalho.
        std::fs::remove_file(p.join(IMG)).unwrap();
        assert!(file_blob(&git, p, "", IMG).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn file_blob_refuses_odd_revs_and_paths() {
        let (dir, git) = image_repo("sha1").await;
        let p = dir.path();
        for r in [
            "HEAD; rm -rf /",
            "--help",
            "main",
            "-x",
            "HEAD:",
            "zzzz",
            "abc",
            ":1",
        ] {
            let err = file_blob(&git, p, r, IMG).await.unwrap_err();
            assert!(
                err.message.contains("revisão inválida"),
                "rev {r:?}: {}",
                err.message
            );
        }
        for path in [
            "",
            ".",
            "../x.png",
            "img/../../x.png",
            "/etc/passwd",
            "./img/a.png",
            "a\nb",
            "a\0b",
        ] {
            for r in ["HEAD", ""] {
                let err = file_blob(&git, p, r, path).await.unwrap_err();
                assert!(
                    err.message.contains("caminho inválido"),
                    "{path:?}: {}",
                    err.message
                );
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn file_blob_refuses_symlinks_out_of_the_worktree() {
        let (dir, git) = image_repo("sha1").await;
        let p = dir.path();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("segredo.png"), png("S")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("segredo.png"), p.join("link.png")).unwrap();
        std::os::unix::fs::symlink(outside.path(), p.join("pasta-link")).unwrap();
        for path in ["link.png", "pasta-link/segredo.png"] {
            let err = file_blob(&git, p, "", path).await.unwrap_err();
            assert!(
                err.message.contains("link simbólico"),
                "{path}: {}",
                err.message
            );
        }
    }

    #[tokio::test]
    async fn file_blob_enforces_the_size_limit_before_reading() {
        let (dir, git) = image_repo("sha1").await;
        let p = dir.path();
        // Commit, índice e árvore: no limite passa, 1 byte abaixo não.
        let size = png("B").len() as u64;
        for r in ["HEAD", ":0", ""] {
            assert!(
                file_blob_limited(&git, p, r, IMG, size).await.is_ok(),
                "{r:?} no limite"
            );
            let err = file_blob_limited(&git, p, r, IMG, size - 1)
                .await
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::Io, "{r:?}");
            assert!(err.message.contains("20 MB"), "{}", err.message);
        }
        // Limite real, com 20 MiB e depois 20 MiB + 1 byte na árvore de trabalho.
        let big = std::fs::File::create(p.join("grande.png")).unwrap();
        big.set_len(MAX_BLOB_BYTES).unwrap();
        let ok = file_blob(&git, p, "", "grande.png").await.unwrap();
        assert_eq!(ok.len() as u64, MAX_BLOB_BYTES);
        big.set_len(MAX_BLOB_BYTES + 1).unwrap();
        let err = file_blob(&git, p, "", "grande.png").await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
    }

    #[tokio::test]
    async fn commit_diff_path_of_a_binary_image_is_the_real_path() {
        let (dir, git) = image_repo("sha1").await;
        let p = dir.path();
        let head = rev_of(&git, p, "HEAD").await;
        let files = commit_diff(&git, p, &head).await.unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].binary);
        assert_eq!(files[0].path, IMG);
        let blob = file_blob(&git, p, &head, &files[0].path).await.unwrap();
        assert_eq!(blob, png("B"));
    }

    #[tokio::test]
    async fn file_blob_with_unborn_head() {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let p = dir.path();
        git.write(p, &["init", "-q", "-b", "main"]).await.unwrap();
        std::fs::write(p.join("a.png"), png("N")).unwrap();
        git.write(p, &["add", "."]).await.unwrap();
        assert!(
            file_blob(&git, p, "HEAD", "a.png")
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(file_blob(&git, p, ":0", "a.png").await.unwrap(), png("N"));
    }
}
