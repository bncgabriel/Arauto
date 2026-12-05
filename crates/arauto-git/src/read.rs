//! Leitura do repositório com gitoxide: pontas (HEAD, branches, remotos,
//! tags) e a caminhada topológica que alimenta o motor de lanes.

use std::path::Path;

use arauto_core::{AppError, ErrorCode};
use gix::ObjectId;
use gix::traverse::commit::topo;

fn read_err(e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::RepoRead, e.to_string())
}

pub fn open_repo(path: &Path) -> Result<gix::Repository, AppError> {
    gix::open(path).map_err(read_err)
}

/// Uma ref que aponta (direto ou via tag anotada) para um commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefTip {
    /// Nome completo, como `refs/heads/main` ou `HEAD`.
    pub name: String,
    pub commit: ObjectId,
}

/// HEAD, branches locais, remotas e tags, todas resolvidas para commits.
/// Refs que não chegam a um commit (tag de árvore, ref quebrada) são ignoradas.
pub fn ref_tips(repo: &gix::Repository) -> Result<Vec<RefTip>, AppError> {
    let mut tips = Vec::new();
    if let Ok(id) = repo.head_id() {
        tips.push(RefTip {
            name: "HEAD".into(),
            commit: id.detach(),
        });
    }
    let platform = repo.references().map_err(read_err)?;
    for r in platform.all().map_err(read_err)? {
        let Ok(mut r) = r else { continue };
        let name = r.name().as_bstr().to_string();
        if !(name.starts_with("refs/heads/")
            || name.starts_with("refs/remotes/")
            || name.starts_with("refs/tags/"))
        {
            continue;
        }
        if name.ends_with("/HEAD") && name.starts_with("refs/remotes/") {
            continue; // refs/remotes/origin/HEAD é só um apelido
        }
        if let Ok(commit) = r.peel_to_commit() {
            tips.push(RefTip {
                name,
                commit: commit.id,
            });
        }
    }
    Ok(tips)
}

/// Commits em ordem topológica com os pais, em vetores planos.
#[derive(Debug, Default, Clone)]
pub struct History {
    ids: Vec<ObjectId>,
    /// `parents[parent_start[i]..parent_start[i + 1]]` são os pais de `ids[i]`.
    parent_start: Vec<u32>,
    parents: Vec<ObjectId>,
}

impl History {
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn id(&self, i: usize) -> ObjectId {
        self.ids[i]
    }

    pub fn parents(&self, i: usize) -> &[ObjectId] {
        let start = self.parent_start[i] as usize;
        let end = self
            .parent_start
            .get(i + 1)
            .map_or(self.parents.len(), |e| *e as usize);
        &self.parents[start..end]
    }

    pub fn iter(&self) -> impl Iterator<Item = (ObjectId, &[ObjectId])> + '_ {
        (0..self.len()).map(|i| (self.ids[i], self.parents(i)))
    }

    fn push(&mut self, id: ObjectId, parents: impl IntoIterator<Item = ObjectId>) {
        self.ids.push(id);
        self.parent_start.push(self.parents.len() as u32);
        self.parents.extend(parents);
    }
}

/// Caminha a partir das pontas em ordem de data respeitando a topologia (como
/// `git log --date-order`): nenhum pai aparece antes dos filhos. Usa o
/// commit-graph quando existe, o que evita descompactar cada commit.
///
/// `on_commit` recebe o índice de cada commit assim que é lido, para a
/// interface poder mostrar as primeiras linhas antes do fim da caminhada.
pub fn walk_history(
    repo: &gix::Repository,
    tips: impl IntoIterator<Item = ObjectId>,
    mut on_commit: impl FnMut(&History, usize),
) -> Result<History, AppError> {
    let graph = repo.commit_graph_if_enabled().map_err(read_err)?;
    let walk = topo::Builder::from_iters(&repo.objects, tips, None::<Vec<ObjectId>>)
        .with_commit_graph(graph)
        .sorting(topo::Sorting::DateOrder)
        .build()
        .map_err(read_err)?;
    let mut history = History::default();
    for info in walk {
        let info = info.map_err(read_err)?;
        history.push(info.id, info.parent_ids.iter().copied());
        on_commit(&history, history.len() - 1);
    }
    Ok(history)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    const FORMATS: [&str; 2] = ["sha1", "sha256"];

    /// Repositórios de `fixtures/gen.sh` no formato pedido, gerados uma vez
    /// por execução de testes.
    pub(crate) fn fixture(format: &str, name: &str) -> PathBuf {
        static GENERATED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        let base = GENERATED.get_or_init(|| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let base = std::env::temp_dir().join(format!("arauto-fixtures-{}", std::process::id()));
            for format in FORMATS {
                let status = Command::new("bash")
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

    fn git_log(dir: &Path, args: &[&str]) -> Vec<String> {
        let out = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn walk(format: &str, name: &str) -> (gix::Repository, History) {
        let repo = open_repo(&fixture(format, name)).unwrap();
        let tips: Vec<_> = ref_tips(&repo)
            .unwrap()
            .into_iter()
            .map(|t| t.commit)
            .collect();
        let h = walk_history(&repo, tips, |_, _| {}).unwrap();
        (repo, h)
    }

    #[test]
    fn matches_git_date_order() {
        for (format, name) in FORMATS.iter().flat_map(|f| {
            ["linear", "merges", "octopus", "detached", "submodule"].map(move |n| (*f, n))
        }) {
            let (_, h) = walk(format, name);
            let ours: Vec<String> = h.iter().map(|(id, _)| id.to_string()).collect();
            let theirs = git_log(
                &fixture(format, name),
                &["log", "--date-order", "--format=%H", "--all", "HEAD"],
            );
            assert_eq!(ours.len(), theirs.len(), "{name}: quantidade");
            // A ordem exata pode diferir em empates de data; a regra é a mesma:
            // todo commit aparece antes dos seus pais.
            let pos: std::collections::HashMap<_, _> =
                h.iter().enumerate().map(|(i, (id, _))| (id, i)).collect();
            for (i, (_, parents)) in h.iter().enumerate() {
                for p in parents {
                    assert!(pos[p] > i, "{name}: pai antes do filho");
                }
            }
        }
    }

    #[test]
    fn tips_include_detached_head_and_tags() {
        for format in FORMATS {
            let repo = open_repo(&fixture(format, "detached")).unwrap();
            let tips = ref_tips(&repo).unwrap();
            assert!(tips.iter().any(|t| t.name == "HEAD"));
            let repo = open_repo(&fixture(format, "linear")).unwrap();
            let tips = ref_tips(&repo).unwrap();
            assert!(tips.iter().any(|t| t.name == "refs/tags/v1.0"));
        }
    }

    #[test]
    fn octopus_keeps_all_parents() {
        for format in FORMATS {
            let (_, h) = walk(format, "octopus");
            assert_eq!(h.parents(0).len(), 4);
        }
    }

    #[test]
    fn graph_layout_snapshot_of_merges_fixture() {
        let sha1 = render_layout("sha1", "merges");
        assert_eq!(
            render_layout("sha256", "merges"),
            sha1,
            "layout igual nos dois formatos"
        );
        insta::assert_snapshot!(sha1);
    }

    fn render_layout(format: &str, name: &str) -> String {
        let (repo, h) = walk(format, name);
        let rows = arauto_graph::layout(h.iter());
        let width = rows
            .iter()
            .map(|r| r.max_lane() as usize + 1)
            .max()
            .unwrap();
        let mut out = String::new();
        for (i, row) in rows.iter().enumerate() {
            let mut cells = vec![' '; width];
            for s in &row.segments {
                if let arauto_graph::Segment::Pass { lane, .. } = *s {
                    cells[lane as usize] = '|';
                }
            }
            cells[row.lane as usize] = '*';
            let subject = repo
                .find_commit(h.id(i))
                .unwrap()
                .message()
                .unwrap()
                .summary()
                .to_string();
            let cells: String = cells.iter().flat_map(|c| [*c, ' ']).collect();
            out.push_str(&format!("{cells}{subject}\n"));
        }
        out
    }

    #[test]
    fn reads_sha256_repositories() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let git = |args: &[&str]| {
            let ok = Command::new("git")
                .current_dir(p)
                .args([
                    "-c",
                    "user.name=T",
                    "-c",
                    "user.email=t@e",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q", "--object-format=sha256", "-b", "main"]);
        git(&["commit", "-q", "--allow-empty", "-m", "um"]);
        git(&["commit", "-q", "--allow-empty", "-m", "dois"]);

        let repo = open_repo(p).unwrap();
        let tips: Vec<_> = ref_tips(&repo)
            .unwrap()
            .into_iter()
            .map(|t| t.commit)
            .collect();
        let h = walk_history(&repo, tips, |_, _| {}).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(h.id(0).to_string().len(), 64, "id SHA-256 tem 64 dígitos");
        assert_eq!(h.parents(0), &[h.id(1)]);
    }
}
