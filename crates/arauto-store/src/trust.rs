//! Lista de repositórios em que a pessoa confia.
//!
//! Global do app (um arquivo SQLite só), por caminho canônico. Repositório que
//! não está aqui roda em modo restrito: sem hooks e sem filtros do repositório.

use std::path::{Path, PathBuf};

use arauto_core::{AppError, ErrorCode};
use rusqlite::{Connection, params};

type Result<T> = std::result::Result<T, AppError>;

fn trust_err(e: rusqlite::Error) -> AppError {
    AppError::new(ErrorCode::Cache, format!("lista de confiança: {e}"))
}

/// Cada item é a migração da versão `i` para `i + 1`.
const MIGRATIONS: &[&str] = &["CREATE TABLE trusted (path TEXT PRIMARY KEY) WITHOUT ROWID;"];

pub struct TrustStore {
    conn: Connection,
}

impl TrustStore {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path).map_err(trust_err)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory().map_err(trust_err)?)
    }

    fn init(conn: Connection) -> Result<Self> {
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(trust_err)?;
        let version = usize::try_from(version).unwrap_or(usize::MAX);
        if version > MIGRATIONS.len() {
            return Err(AppError::new(
                ErrorCode::Cache,
                "lista de confiança criada por uma versão mais nova do Arauto",
            )
            .with_action("Atualize o Arauto"));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = conn.unchecked_transaction().map_err(trust_err)?;
            tx.execute_batch(sql).map_err(trust_err)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)
                .map_err(trust_err)?;
            tx.commit().map_err(trust_err)?;
        }
        Ok(Self { conn })
    }

    /// Passa a confiar no repositório (de novo não faz nada).
    pub fn trust(&self, path: &Path) -> Result<()> {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO trusted (path) VALUES (?1)",
                [canonical_key(path)],
            )
            .map_err(trust_err)?;
        Ok(())
    }

    /// Deixa de confiar. Apaga a forma canônica e também o texto exato dado,
    /// para o "Remover" da lista funcionar com o que a própria lista mostrou.
    pub fn untrust(&self, path: &Path) -> Result<()> {
        let literal = path.to_string_lossy().into_owned();
        self.conn
            .execute(
                "DELETE FROM trusted WHERE path = ?1 OR path = ?2",
                params![canonical_key(path), literal],
            )
            .map_err(trust_err)?;
        Ok(())
    }

    pub fn is_trusted(&self, path: &Path) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM trusted WHERE path = ?1)",
                [canonical_key(path)],
                |r| r.get(0),
            )
            .map_err(trust_err)
    }

    /// Caminhos confiáveis, em ordem alfabética.
    pub fn list(&self) -> Result<Vec<PathBuf>> {
        let mut stmt = self
            .conn
            .prepare("SELECT path FROM trusted ORDER BY path")
            .map_err(trust_err)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(trust_err)?;
        rows.map(|r| r.map(PathBuf::from).map_err(trust_err))
            .collect()
    }
}

/// Chave da lista: caminho absoluto, com symlinks e `..` resolvidos. Se a pasta
/// não existe mais, resolve o ancestral que existe e junta o resto, para a
/// chave de um repositório apagado ser a mesma de quando ele existia.
fn canonical_key(path: &Path) -> String {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut tail = PathBuf::new();
    let mut cur = abs.as_path();
    loop {
        if let Ok(real) = std::fs::canonicalize(cur) {
            return strip_verbatim(&real.join(tail).to_string_lossy());
        }
        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                tail = Path::new(name).join(tail);
                cur = parent;
            }
            _ => return strip_verbatim(&abs.to_string_lossy()),
        }
    }
}

/// No Windows, `canonicalize` devolve `\\?\C:\pasta`; a lista guarda `C:\pasta`.
fn strip_verbatim(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        path.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_is_by_canonical_path() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        let store = TrustStore::open_in_memory().unwrap();
        // Entra por um caminho com `..`.
        store.trust(&repo.join("sub").join("..")).unwrap();
        assert!(store.is_trusted(&repo).unwrap());
        assert_eq!(store.list().unwrap().len(), 1);
        #[cfg(unix)]
        {
            let link = dir.path().join("atalho");
            std::os::unix::fs::symlink(&repo, &link).unwrap();
            assert!(store.is_trusted(&link).unwrap(), "symlink resolve igual");
            store.trust(&link).unwrap();
            assert_eq!(store.list().unwrap().len(), 1, "mesma entrada");
        }
        // Caminho relativo.
        let cwd = std::env::current_dir().unwrap();
        let rel = Path::new(".");
        assert!(!store.is_trusted(rel).unwrap());
        store.trust(rel).unwrap();
        assert!(store.is_trusted(&cwd).unwrap(), "relativo resolve pelo cwd");
        assert!(
            !store.is_trusted(dir.path()).unwrap(),
            "a pasta pai não herda"
        );
    }

    #[test]
    fn trust_roundtrip_and_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        let file = dir.path().join("trust.sqlite");
        {
            let store = TrustStore::open(&file).unwrap();
            assert!(!store.is_trusted(&repo).unwrap(), "começa sem confiança");
            store.trust(&repo).unwrap();
            store.trust(&repo).unwrap();
        }
        let store = TrustStore::open(&file).unwrap();
        assert!(store.is_trusted(&repo).unwrap(), "sobrevive a reabrir");
        assert_eq!(store.list().unwrap().len(), 1, "sem duplicar");
        store.untrust(&repo).unwrap();
        assert!(!store.is_trusted(&repo).unwrap());
        store.untrust(&repo).unwrap();
    }

    #[test]
    fn untrust_works_for_deleted_folder() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("sumiu");
        std::fs::create_dir(&repo).unwrap();
        let store = TrustStore::open_in_memory().unwrap();
        store.trust(&repo).unwrap();
        std::fs::remove_dir(&repo).unwrap();
        assert_eq!(store.list().unwrap().len(), 1);
        store.untrust(&repo).unwrap();
        assert!(store.list().unwrap().is_empty(), "entrada removida");
    }

    #[test]
    fn list_is_sorted() {
        let dir = tempfile::tempdir().unwrap();
        let store = TrustStore::open_in_memory().unwrap();
        for name in ["c", "a", "b"] {
            let p = dir.path().join(name);
            std::fs::create_dir(&p).unwrap();
            store.trust(&p).unwrap();
        }
        let names: Vec<_> = store
            .list()
            .unwrap()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a", "b", "c"]);
    }

    #[test]
    fn verbatim_prefix_is_removed() {
        assert_eq!(
            strip_verbatim(r"\\?\C:\Users\ana\repo"),
            r"C:\Users\ana\repo"
        );
        assert_eq!(strip_verbatim(r"\\?\UNC\srv\share\r"), r"\\srv\share\r");
        assert_eq!(strip_verbatim("/home/ana/repo"), "/home/ana/repo");
    }

    #[test]
    fn untrust_accepts_the_exact_text_the_list_showed() {
        let store = TrustStore::open_in_memory().unwrap();
        store
            .conn
            .execute("INSERT INTO trusted (path) VALUES ('/nao/existe/mais')", [])
            .unwrap();
        let shown = store.list().unwrap().remove(0);
        store.untrust(&shown).unwrap();
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn rejects_list_from_newer_version() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("trust.sqlite");
        drop(TrustStore::open(&file).unwrap());
        Connection::open(&file)
            .unwrap()
            .pragma_update(None, "user_version", 99)
            .unwrap();
        assert_eq!(
            TrustStore::open(&file).err().unwrap().code,
            ErrorCode::Cache
        );
    }
}
