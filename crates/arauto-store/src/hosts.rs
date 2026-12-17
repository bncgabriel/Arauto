//! Cache por host: o que a sondagem de instância descobriu (GHES, GitLab...),
//! num arquivo SQLite só, separado do cache de cada repositório.

use std::path::Path;

use arauto_core::{AppError, ErrorCode};
use rusqlite::{Connection, OptionalExtension, params};

type Result<T> = std::result::Result<T, AppError>;

fn cache_err(e: rusqlite::Error) -> AppError {
    AppError::new(ErrorCode::Cache, format!("cache de hosts: {e}"))
}

/// Cada item é a migração da versão `i` para `i + 1`.
const MIGRATIONS: &[&str] = &["CREATE TABLE host_instance (
        host       TEXT PRIMARY KEY,
        payload    TEXT NOT NULL,
        fetched_at INTEGER NOT NULL
    ) WITHOUT ROWID;"];

pub struct HostCache {
    conn: Connection,
}

impl HostCache {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path).map_err(cache_err)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory().map_err(cache_err)?)
    }

    fn init(conn: Connection) -> Result<Self> {
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(cache_err)?;
        let version = usize::try_from(version).unwrap_or(usize::MAX);
        if version > MIGRATIONS.len() {
            return Err(AppError::new(
                ErrorCode::Cache,
                "cache de hosts criado por uma versão mais nova do Arauto",
            )
            .with_action("Atualize o Arauto"));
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

    /// Conteúdo gravado para o host, se tiver menos de `max_age_secs` em `now`.
    pub fn get(&self, host: &str, now: i64, max_age_secs: i64) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT payload FROM host_instance WHERE host = ?1 AND fetched_at > ?2",
                params![host, now.saturating_sub(max_age_secs)],
                |r| r.get(0),
            )
            .optional()
            .map_err(cache_err)
    }

    pub fn put(&self, host: &str, payload: &str, now: i64) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO host_instance (host, payload, fetched_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(host) DO UPDATE SET
                     payload = excluded.payload, fetched_at = excluded.fetched_at",
                params![host, payload, now],
            )
            .map(drop)
            .map_err(cache_err)
    }

    pub fn forget(&self, host: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM host_instance WHERE host = ?1", [host])
            .map(drop)
            .map_err(cache_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_ttl_overwrite_forget() {
        let c = HostCache::open_in_memory().unwrap();
        assert_eq!(c.get("a.dev", 100, 60).unwrap(), None);
        c.put("a.dev", "{\"v\":1}", 100).unwrap();
        assert_eq!(
            c.get("a.dev", 130, 60).unwrap().as_deref(),
            Some("{\"v\":1}")
        );
        assert_eq!(c.get("a.dev", 161, 60).unwrap(), None);
        assert_eq!(c.get("b.dev", 130, 60).unwrap(), None);
        c.put("a.dev", "{\"v\":2}", 200).unwrap();
        assert_eq!(
            c.get("a.dev", 210, 60).unwrap().as_deref(),
            Some("{\"v\":2}")
        );
        c.forget("a.dev").unwrap();
        assert_eq!(c.get("a.dev", 210, 60).unwrap(), None);
        c.forget("a.dev").unwrap();
    }

    #[test]
    fn reopening_keeps_data_and_rejects_newer_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hosts.sqlite");
        HostCache::open(&path)
            .unwrap()
            .put("a.dev", "x", 1)
            .unwrap();
        let c = HostCache::open(&path).unwrap();
        assert_eq!(c.get("a.dev", 2, 60).unwrap().as_deref(), Some("x"));
        drop(c);
        let raw = Connection::open(&path).unwrap();
        raw.pragma_update(None, "user_version", 99).unwrap();
        drop(raw);
        let err = HostCache::open(&path).err().unwrap();
        assert_eq!(err.code, ErrorCode::Cache);
    }

    #[test]
    fn file_holds_only_what_was_put() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hosts.sqlite");
        let c = HostCache::open(&path).unwrap();
        c.put("git.empresa.com", "{\"kind\":\"ghes\"}", 1).unwrap();
        drop(c);
        let bytes = std::fs::read(&path).unwrap();
        let has = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
        assert!(has(b"ghes"));
        assert!(!has(b"SEGREDO123"));
    }
}
