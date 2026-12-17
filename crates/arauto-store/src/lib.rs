//! Cache local em SQLite, um arquivo por repositório.
//!
//! - **Grafo:** o último layout completo, em blocos de [`CHUNK_ROWS`] linhas,
//!   associado a uma impressão digital das refs. Reabrir lê só o primeiro bloco.
//! - **Commits:** metadados para exibição e busca (FTS5 em mensagem e autor;
//!   prefixo de SHA por intervalo de bytes no índice).
//!
//! Ids são bytes de tamanho variável: 20 (SHA-1) ou 32 (SHA-256).

use std::path::Path;

use arauto_core::{AppError, ErrorCode};
use rusqlite::{Connection, OptionalExtension, params};

pub mod hosts;
pub mod http_cache;
pub mod trust;
pub use hosts::HostCache;
pub use http_cache::{CachedResponse, HttpCacheDb};
pub use trust::TrustStore;

/// Linhas do grafo por bloco gravado.
pub const CHUNK_ROWS: usize = 4096;

fn cache_err(e: rusqlite::Error) -> AppError {
    AppError::new(ErrorCode::Cache, format!("cache local: {e}"))
}

type Result<T> = std::result::Result<T, AppError>;

/// Cada item é a migração da versão `i` para `i + 1`.
const MIGRATIONS: &[&str] = &[r#"
    CREATE TABLE meta (key TEXT PRIMARY KEY, value BLOB NOT NULL) WITHOUT ROWID;

    CREATE TABLE graph_chunk (
        chunk INTEGER PRIMARY KEY,
        ids   BLOB NOT NULL,   -- ids concatenados, todos com o mesmo tamanho
        rows  BLOB NOT NULL    -- linhas no formato de arauto_graph::encoding
    );

    CREATE TABLE commits (
        rowid        INTEGER PRIMARY KEY,
        id           BLOB NOT NULL UNIQUE,
        author_name  TEXT NOT NULL,
        author_email TEXT NOT NULL,
        author_time  INTEGER NOT NULL,
        summary      TEXT NOT NULL
    );

    CREATE VIRTUAL TABLE commits_fts USING fts5(
        summary, author_name, author_email,
        content = 'commits', content_rowid = 'rowid',
        tokenize = 'unicode61 remove_diacritics 2'
    );

    CREATE TRIGGER commits_ai AFTER INSERT ON commits BEGIN
        INSERT INTO commits_fts(rowid, summary, author_name, author_email)
        VALUES (new.rowid, new.summary, new.author_name, new.author_email);
    END;
    CREATE TRIGGER commits_ad AFTER DELETE ON commits BEGIN
        INSERT INTO commits_fts(commits_fts, rowid, summary, author_name, author_email)
        VALUES ('delete', old.rowid, old.summary, old.author_name, old.author_email);
    END;
"#];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitMeta {
    pub id: Vec<u8>,
    pub author_name: String,
    pub author_email: String,
    /// Segundos desde a época Unix.
    pub author_time: i64,
    pub summary: String,
}

/// Um bloco do grafo salvo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphChunk {
    pub ids: Vec<Vec<u8>>,
    /// Linhas codificadas com `arauto_graph::encoding`.
    pub rows: Vec<u8>,
}

/// Resumo do grafo salvo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphInfo {
    pub refs_fingerprint: Vec<u8>,
    pub total_rows: u64,
    pub id_len: usize,
}

pub struct RepoCache {
    conn: Connection,
}

impl RepoCache {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path).map_err(cache_err)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory().map_err(cache_err)?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
            .map_err(cache_err)?;
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(cache_err)?;
        let version = usize::try_from(version).unwrap_or(usize::MAX);
        if version > MIGRATIONS.len() {
            return Err(AppError::new(
                ErrorCode::Cache,
                "cache criado por uma versão mais nova do Arauto",
            )
            .with_action("Atualize o Arauto ou apague o cache nas configurações"));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = conn.unchecked_transaction().map_err(cache_err)?;
            tx.execute_batch(sql).map_err(cache_err)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)
                .map_err(cache_err)?;
            tx.commit().map_err(cache_err)?;
        }
        Ok(Self { conn })
    }

    /// Substitui o grafo salvo. `rows_per_id` é a codificação de cada linha,
    /// na mesma ordem de `ids`.
    pub fn save_graph<'a>(
        &mut self,
        refs_fingerprint: &[u8],
        id_len: usize,
        rows: impl IntoIterator<Item = (&'a [u8], &'a [u8])>,
    ) -> Result<()> {
        let tx = self.conn.transaction().map_err(cache_err)?;
        tx.execute("DELETE FROM graph_chunk", [])
            .map_err(cache_err)?;
        let (mut ids, mut encoded, mut n, mut chunk, mut total) =
            (Vec::new(), Vec::new(), 0usize, 0i64, 0u64);
        {
            let mut insert = tx
                .prepare("INSERT INTO graph_chunk (chunk, ids, rows) VALUES (?1, ?2, ?3)")
                .map_err(cache_err)?;
            for (id, row) in rows {
                if id.len() != id_len {
                    return Err(AppError::new(
                        ErrorCode::Internal,
                        "id com tamanho inesperado",
                    ));
                }
                ids.extend_from_slice(id);
                encoded.extend_from_slice(row);
                n += 1;
                total += 1;
                if n == CHUNK_ROWS {
                    insert
                        .execute(params![chunk, ids, encoded])
                        .map_err(cache_err)?;
                    (ids, encoded, n) = (Vec::new(), Vec::new(), 0);
                    chunk += 1;
                }
            }
            if n > 0 {
                insert
                    .execute(params![chunk, ids, encoded])
                    .map_err(cache_err)?;
            }
        }
        for (key, value) in [
            ("refs_fingerprint", refs_fingerprint.to_vec()),
            ("graph_rows", total.to_le_bytes().to_vec()),
            ("id_len", (id_len as u64).to_le_bytes().to_vec()),
        ] {
            tx.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(cache_err)?;
        }
        tx.commit().map_err(cache_err)
    }

    pub fn graph_info(&self) -> Result<Option<GraphInfo>> {
        let get = |key: &str| -> Result<Option<Vec<u8>>> {
            self.conn
                .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
                .optional()
                .map_err(cache_err)
        };
        let as_u64 = |v: Vec<u8>| u64::from_le_bytes(v.try_into().unwrap_or_default());
        let (Some(fp), Some(rows), Some(id_len)) =
            (get("refs_fingerprint")?, get("graph_rows")?, get("id_len")?)
        else {
            return Ok(None);
        };
        Ok(Some(GraphInfo {
            refs_fingerprint: fp,
            total_rows: as_u64(rows),
            id_len: as_u64(id_len) as usize,
        }))
    }

    /// Bloco `chunk` do grafo (linhas `chunk * CHUNK_ROWS ..`).
    pub fn graph_chunk(&self, chunk: u64) -> Result<Option<GraphChunk>> {
        let Some(info) = self.graph_info()? else {
            return Ok(None);
        };
        let row: Option<(Vec<u8>, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT ids, rows FROM graph_chunk WHERE chunk = ?1",
                [chunk as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(cache_err)?;
        Ok(row.map(|(ids, rows)| GraphChunk {
            ids: ids
                .chunks_exact(info.id_len.max(1))
                .map(<[u8]>::to_vec)
                .collect(),
            rows,
        }))
    }

    /// Insere ou ignora (o commit é imutável) os metadados.
    pub fn insert_commits<'a>(
        &mut self,
        commits: impl IntoIterator<Item = &'a CommitMeta>,
    ) -> Result<()> {
        let tx = self.conn.transaction().map_err(cache_err)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR IGNORE INTO commits (id, author_name, author_email, author_time, summary)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(cache_err)?;
            for c in commits {
                stmt.execute(params![
                    c.id,
                    c.author_name,
                    c.author_email,
                    c.author_time,
                    c.summary
                ])
                .map_err(cache_err)?;
            }
        }
        tx.commit().map_err(cache_err)
    }

    pub fn commit(&self, id: &[u8]) -> Result<Option<CommitMeta>> {
        self.conn
            .query_row(
                "SELECT id, author_name, author_email, author_time, summary FROM commits WHERE id = ?1",
                [id],
                row_to_meta,
            )
            .optional()
            .map_err(cache_err)
    }

    /// Busca por SHA (prefixo hexadecimal, 4 dígitos ou mais) e por texto em
    /// mensagem, nome e e-mail do autor. Mais recentes primeiro.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<CommitMeta>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        if let Some((low, high)) = hex_prefix_range(query) {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT id, author_name, author_email, author_time, summary FROM commits
                     WHERE id >= ?1 AND (?2 IS NULL OR id < ?2) ORDER BY id LIMIT ?3",
                )
                .map_err(cache_err)?;
            let rows = stmt
                .query_map(params![low, high, limit as i64], row_to_meta)
                .map_err(cache_err)?;
            for r in rows {
                found.push(r.map_err(cache_err)?);
            }
        }
        let remaining = limit.saturating_sub(found.len());
        if remaining > 0 {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT c.id, c.author_name, c.author_email, c.author_time, c.summary
                     FROM commits_fts f JOIN commits c ON c.rowid = f.rowid
                     WHERE commits_fts MATCH ?1 ORDER BY c.author_time DESC LIMIT ?2",
                )
                .map_err(cache_err)?;
            let rows = stmt
                .query_map(params![fts_query(query), remaining as i64], row_to_meta)
                .map_err(cache_err)?;
            for r in rows {
                let meta = r.map_err(cache_err)?;
                if !found.iter().any(|f: &CommitMeta| f.id == meta.id) {
                    found.push(meta);
                }
            }
        }
        Ok(found)
    }
}

fn row_to_meta(r: &rusqlite::Row<'_>) -> rusqlite::Result<CommitMeta> {
    Ok(CommitMeta {
        id: r.get(0)?,
        author_name: r.get(1)?,
        author_email: r.get(2)?,
        author_time: r.get(3)?,
        summary: r.get(4)?,
    })
}

/// Cada palavra vira um prefixo entre aspas (`"pal"*`), combinados com E.
/// Aspas no texto são escapadas, então nenhuma sintaxe do FTS5 vaza.
fn fts_query(text: &str) -> String {
    text.split_whitespace()
        .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Intervalo de bytes `[low, high)` dos ids que começam com o prefixo hex.
/// `high = None` quando o prefixo é todo `f` (sem limite superior).
fn hex_prefix_range(prefix: &str) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    if prefix.len() < 4 || prefix.len() > 64 || !prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let nibbles: Vec<u8> = prefix
        .bytes()
        .map(|b| (b as char).to_digit(16).unwrap() as u8)
        .collect();
    let mut low: Vec<u8> = nibbles
        .chunks(2)
        .map(|p| (p[0] << 4) | p.get(1).copied().unwrap_or(0))
        .collect();
    // Limite superior: soma 1 na última posição significativa (nibble ou byte).
    let mut high = low.clone();
    let step: u16 = if nibbles.len() % 2 == 1 { 0x10 } else { 0x01 };
    let mut i = high.len();
    let mut carry = step;
    while carry > 0 && i > 0 {
        i -= 1;
        let v = high[i] as u16 + carry;
        high[i] = v as u8;
        carry = v >> 8;
    }
    let high = if carry > 0 { None } else { Some(high) };
    low.shrink_to_fit();
    Some((low, high))
}

#[cfg(test)]
mod tests;
