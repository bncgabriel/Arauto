//! Sessão de um repositório aberto: histórico, checkpoints do grafo e refs,
//! montados numa passada só, e janelas de linhas prontas para a interface.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arauto_core::{AppError, ErrorCode};
use arauto_git::read::{History, RefTip, open_repo, ref_tips, walk_history};
use arauto_graph::{Checkpoints, LaneState, Row};
use gix::ObjectId;

mod filter;
pub mod wire;

pub use filter::GraphFilter;
use filter::Selection;

/// Linhas entre checkpoints: janela visível recalculada com no máximo isso de sobra.
const CHECKPOINT_EVERY: usize = 256;

/// Um commit pronto para uma linha da lista.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowRow {
    pub id: ObjectId,
    pub row: Row,
    pub summary: String,
    pub author_name: String,
    /// Usado para a foto do autor.
    pub author_email: String,
    pub author_time: i64,
    /// Nomes curtos das refs que apontam para o commit (`main`, `origin/main`, `v1.0`, `HEAD`).
    pub refs: Vec<String>,
}

/// Resultado de busca no histórico.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub index: usize,
    pub id: String,
    pub summary: String,
    pub author_name: String,
    pub author_time: i64,
}

/// Minúsculas e sem acentos (latinos), para comparar textos.
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

pub struct RepoSession {
    path: PathBuf,
    repo: gix::ThreadSafeRepository,
    history: History,
    checkpoints: Checkpoints<ObjectId>,
    refs_by_commit: HashMap<ObjectId, Vec<String>>,
    head: Option<ObjectId>,
    /// Nome curto da branch atual (`None` com HEAD solto).
    head_branch: Option<String>,
    filter: GraphFilter,
    max_width: usize,
}

fn short_ref(name: &str) -> &str {
    ["refs/heads/", "refs/remotes/", "refs/tags/"]
        .iter()
        .find_map(|p| name.strip_prefix(p))
        .unwrap_or(name)
}

/// Nome curto da branch atual, ou `None` com HEAD solto.
fn current_branch(repo: &gix::Repository) -> Option<String> {
    let name = repo.head_name().ok()??;
    Some(short_ref(&name.as_bstr().to_string()).to_owned())
}

impl RepoSession {
    /// Abre o repositório e calcula o grafo inteiro. `on_progress` recebe o
    /// número de commits lidos de tempos em tempos.
    pub fn open(path: &Path, on_progress: impl FnMut(usize)) -> Result<Arc<Self>, AppError> {
        Self::open_filtered(path, &GraphFilter::default(), on_progress)
    }

    /// Como [`open`](Self::open), mas o walk parte só das branches que o
    /// filtro deixa visíveis. Nomes que não existem mais são ignorados.
    pub fn open_filtered(
        path: &Path,
        filter: &GraphFilter,
        mut on_progress: impl FnMut(usize),
    ) -> Result<Arc<Self>, AppError> {
        let repo = open_repo(path)?;
        let path = repo
            .workdir()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| repo.git_dir().to_path_buf());
        let tips = ref_tips(&repo)?;
        let head_branch = current_branch(&repo);
        let selection = Selection::new(filter, &tips, head_branch.as_deref());

        let mut refs_by_commit: HashMap<ObjectId, Vec<String>> = HashMap::new();
        let mut head = None;
        for t in &tips {
            if t.name == "HEAD" {
                head = Some(t.commit);
            }
            if selection.labels(t) {
                refs_by_commit
                    .entry(t.commit)
                    .or_default()
                    .push(short_ref(&t.name).to_owned());
            }
        }

        let mut checkpoints = Checkpoints::new(CHECKPOINT_EVERY);
        let mut lanes = LaneState::new();
        let mut max_width = 0;
        let roots = tips.iter().filter(|t| selection.walks(t));
        let history = walk_history(&repo, roots.map(|t: &RefTip| t.commit), |h, i| {
            checkpoints.observe(&lanes);
            lanes.push(h.id(i), h.parents(i));
            max_width = max_width.max(lanes.width());
            if i % 10_000 == 0 {
                on_progress(i);
            }
        })?;
        on_progress(history.len());

        Ok(Arc::new(Self {
            path,
            repo: repo.into_sync(),
            history,
            checkpoints,
            refs_by_commit,
            head,
            head_branch,
            filter: filter.clone(),
            max_width,
        }))
    }

    /// Filtro pedido na abertura (o que a interface mandou, sem normalizar).
    pub fn filter(&self) -> &GraphFilter {
        &self.filter
    }

    /// Recusa o filtro que esconde a branch atual: o HEAD nunca some do grafo.
    pub fn check_filter(&self, filter: &GraphFilter) -> Result<(), AppError> {
        match &self.head_branch {
            Some(current) if filter.hidden.contains(current) => Err(AppError::new(
                ErrorCode::Internal,
                format!("Não dá para ocultar a branch atual ({current})"),
            )),
            _ => Ok(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn len(&self) -> usize {
        self.history.len()
    }

    pub fn is_empty(&self) -> bool {
        self.history.is_empty()
    }

    pub fn head(&self) -> Option<ObjectId> {
        self.head
    }

    /// Maior largura (em lanes) do grafo inteiro.
    pub fn max_width(&self) -> usize {
        self.max_width
    }

    /// Posição de um commit no grafo.
    pub fn index_of(&self, id: &str) -> Option<usize> {
        let id = ObjectId::from_hex(id.as_bytes()).ok()?;
        (0..self.history.len()).find(|&i| self.history.id(i) == id)
    }

    /// Busca do mais recente para o mais antigo: prefixo de SHA (4+ dígitos),
    /// ou texto na mensagem e no autor, sem diferenciar maiúsculas e acentos.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>, AppError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let sha = (query.len() >= 4 && query.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| query.to_ascii_lowercase());
        let words: Vec<String> = fold(query).split_whitespace().map(str::to_owned).collect();
        let repo = self.repo.to_thread_local();
        let mut hits = Vec::new();
        for i in 0..self.history.len() {
            let id = self.history.id(i);
            let hex = id.to_string();
            let by_sha = sha.as_ref().is_some_and(|s| hex.starts_with(s.as_str()));
            let commit = repo
                .find_commit(id)
                .map_err(|e| AppError::new(ErrorCode::RepoRead, e.to_string()))?;
            let read = |e: gix::Error| AppError::new(ErrorCode::RepoRead, e.to_string());
            let message = commit.message_raw().map_err(read)?.to_string();
            let author = commit.author().map_err(read)?;
            let author_name = author.name.to_string();
            let haystack = fold(&format!("{message}\n{author_name}\n{}", author.email));
            if by_sha || (!words.is_empty() && words.iter().all(|w| haystack.contains(w.as_str())))
            {
                hits.push(SearchHit {
                    index: i,
                    id: hex,
                    summary: message.lines().next().unwrap_or("").to_owned(),
                    author_name,
                    author_time: author.time().map(|t| t.seconds).unwrap_or(0),
                });
                if hits.len() >= limit {
                    break;
                }
            }
        }
        Ok(hits)
    }

    /// Linhas `start..start + count`, com os dados de cada commit.
    pub fn window(&self, start: usize, count: usize) -> Result<Vec<WindowRow>, AppError> {
        let rows = self.checkpoints.rows(start, count, |i| {
            (self.history.id(i), self.history.parents(i))
        });
        let repo = self.repo.to_thread_local();
        rows.into_iter()
            .enumerate()
            .map(|(k, row)| {
                let id = self.history.id(start + k);
                let commit = repo
                    .find_commit(id)
                    .map_err(|e| AppError::new(ErrorCode::RepoRead, e.to_string()))?;
                let read = |e: gix::Error| AppError::new(ErrorCode::RepoRead, e.to_string());
                let summary = commit.message().map_err(read)?.summary().to_string();
                let author = commit.author().map_err(read)?;
                Ok(WindowRow {
                    id,
                    row,
                    summary,
                    author_name: author.name.to_string(),
                    author_email: author.email.to_string(),
                    author_time: author.time().map(|t| t.seconds).unwrap_or(0),
                    refs: self.refs_by_commit.get(&id).cloned().unwrap_or_default(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod filter_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn repo_with_branch() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            let ok = Command::new("git")
                .current_dir(dir.path())
                .args([
                    "-c",
                    "user.name=Ana",
                    "-c",
                    "user.email=a@e",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        run(&["init", "-q", "-b", "main"]);
        run(&["commit", "-q", "--allow-empty", "-m", "base"]);
        run(&["checkout", "-q", "-b", "feature"]);
        run(&["commit", "-q", "--allow-empty", "-m", "na feature"]);
        run(&["checkout", "-q", "main"]);
        run(&["commit", "-q", "--allow-empty", "-m", "na main"]);
        run(&["tag", "v1"]);
        dir
    }

    #[test]
    fn window_has_metadata_refs_and_matching_layout() {
        let dir = repo_with_branch();
        let s = RepoSession::open(dir.path(), |_| {}).unwrap();
        assert_eq!(s.len(), 3);
        let rows = s.window(0, 10).unwrap();
        assert_eq!(rows.len(), 3);

        let main = rows.iter().find(|r| r.summary == "na main").unwrap();
        assert!(main.refs.contains(&"main".to_owned()));
        assert!(main.refs.contains(&"v1".to_owned()));
        assert!(main.refs.contains(&"HEAD".to_owned()));
        assert_eq!(main.author_name, "Ana");
        assert!(main.author_time > 0);
        assert_eq!(Some(main.id), s.head());

        let base = rows.last().unwrap();
        assert_eq!(base.summary, "base");
        assert_eq!(
            base.row
                .segments
                .iter()
                .filter(|seg| matches!(seg, arauto_graph::Segment::In { .. }))
                .count(),
            2
        );
        assert_eq!(s.max_width(), 2);

        assert_eq!(
            s.window(1, 1).unwrap()[0],
            rows[1],
            "janela isolada igual à completa"
        );
        assert!(s.window(3, 5).unwrap().is_empty());
    }

    #[test]
    fn search_by_text_author_and_sha() {
        let dir = repo_with_branch();
        let s = RepoSession::open(dir.path(), |_| {}).unwrap();
        let hits = s.search("NA MAIN", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].summary, "na main");
        assert_eq!(s.index_of(&hits[0].id), Some(hits[0].index));
        assert_eq!(s.search("ana", 10).unwrap().len(), 3, "autor");
        assert_eq!(s.search("ana", 2).unwrap().len(), 2, "limite");
        let prefix = &hits[0].id[..6];
        assert_eq!(s.search(prefix, 10).unwrap()[0].id, hits[0].id);
        assert!(s.search("   ", 10).unwrap().is_empty());
        assert_eq!(fold("Correção ÁGIL"), "correcao agil");
    }

    #[test]
    fn opening_a_non_repository_fails_with_repo_read() {
        let dir = tempfile::tempdir().unwrap();
        let err = RepoSession::open(dir.path(), |_| {}).err().unwrap();
        assert_eq!(err.code, ErrorCode::RepoRead);
    }
}
