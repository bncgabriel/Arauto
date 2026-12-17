//! Cache das respostas da API do provedor (GitHub etc.), por conta e URL, num
//! arquivo SQLite só. Guarda o validador (`ETag`/`Last-Modified`) e o corpo,
//! para a próxima leitura ser condicional. Só dados e SQL: quem fala HTTP é o
//! `arauto-forge`.
//!
//! A chave é `(conta, url)`. A conta é um texto como `github.com/ana`; o token
//! nunca entra aqui, nem como hash.

use std::path::Path;

use arauto_core::{AppError, ErrorCode};
use rusqlite::{Connection, OptionalExtension, params};

type Result<T> = std::result::Result<T, AppError>;

/// Entradas guardadas por conta; ao passar disso as mais antigas saem.
pub const MAX_ENTRIES_PER_ACCOUNT: usize = 500;

/// Corpo maior que isto não entra no cache.
pub const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

fn cache_err(e: rusqlite::Error) -> AppError {
    AppError::new(ErrorCode::Cache, format!("cache http: {e}"))
}

/// Cada item é a migração da versão `i` para `i + 1`.
const MIGRATIONS: &[&str] = &["CREATE TABLE http_cache (
        account       TEXT NOT NULL,
        url           TEXT NOT NULL,
        etag          TEXT,
        last_modified TEXT,
        body          BLOB NOT NULL,
        stored_at     INTEGER NOT NULL,
        PRIMARY KEY (account, url)
    ) WITHOUT ROWID;
    CREATE INDEX http_cache_age ON http_cache (account, stored_at);"];

/// Uma resposta `200` guardada com o validador que o servidor deu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedResponse {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub body: Vec<u8>,
}

pub struct HttpCacheDb {
    conn: Connection,
    max_entries: usize,
}

impl HttpCacheDb {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path).map_err(cache_err)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory().map_err(cache_err)?)
    }

    /// Troca o teto de entradas por conta (os testes usam um número pequeno).
    #[must_use]
    pub fn with_max_entries(mut self, max: usize) -> Self {
        self.max_entries = max;
        self
    }

    fn init(conn: Connection) -> Result<Self> {
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(cache_err)?;
        let version = usize::try_from(version).unwrap_or(usize::MAX);
        if version > MIGRATIONS.len() {
            return Err(AppError::new(
                ErrorCode::Cache,
                "cache http criado por uma versão mais nova do Arauto",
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
        Ok(Self {
            conn,
            max_entries: MAX_ENTRIES_PER_ACCOUNT,
        })
    }

    pub fn get(&self, account: &str, url: &str) -> Result<Option<CachedResponse>> {
        self.conn
            .query_row(
                "SELECT etag, last_modified, body FROM http_cache
                 WHERE account = ?1 AND url = ?2",
                params![account, url],
                |r| {
                    Ok(CachedResponse {
                        etag: r.get(0)?,
                        last_modified: r.get(1)?,
                        body: r.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(cache_err)
    }

    /// Grava (ou troca) a resposta da URL. Corpo grande demais não entra; passou
    /// do teto da conta, as mais antigas por `stored_at` saem.
    pub fn put(&self, account: &str, url: &str, resp: &CachedResponse, now: i64) -> Result<()> {
        if resp.body.len() > MAX_BODY_BYTES {
            return Ok(());
        }
        self.conn
            .execute(
                "INSERT INTO http_cache (account, url, etag, last_modified, body, stored_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(account, url) DO UPDATE SET
                     etag = excluded.etag, last_modified = excluded.last_modified,
                     body = excluded.body, stored_at = excluded.stored_at",
                params![account, url, resp.etag, resp.last_modified, resp.body, now],
            )
            .map_err(cache_err)?;
        let keep = i64::try_from(self.max_entries).unwrap_or(i64::MAX);
        self.conn
            .execute(
                "DELETE FROM http_cache WHERE account = ?1 AND url IN (
                     SELECT url FROM http_cache WHERE account = ?1
                     ORDER BY stored_at DESC, url LIMIT -1 OFFSET ?2)",
                params![account, keep],
            )
            .map(drop)
            .map_err(cache_err)
    }

    /// O servidor confirmou a entrada (304): renova `stored_at` e, se veio um
    /// ETag novo, troca-o.
    pub fn touch(&self, account: &str, url: &str, etag: Option<&str>, now: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE http_cache SET stored_at = ?3, etag = COALESCE(?4, etag)
                 WHERE account = ?1 AND url = ?2",
                params![account, url, now, etag],
            )
            .map(drop)
            .map_err(cache_err)
    }

    pub fn remove(&self, account: &str, url: &str) -> Result<()> {
        self.conn
            .execute(
                "DELETE FROM http_cache WHERE account = ?1 AND url = ?2",
                params![account, url],
            )
            .map(drop)
            .map_err(cache_err)
    }

    /// Apaga tudo o que a conta tem guardado (ao desconectar).
    pub fn clear_account(&self, account: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM http_cache WHERE account = ?1", [account])
            .map(drop)
            .map_err(cache_err)
    }

    /// Quantas entradas a conta tem.
    pub fn len(&self, account: &str) -> Result<usize> {
        let n: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM http_cache WHERE account = ?1",
                [account],
                |r| r.get(0),
            )
            .map_err(cache_err)?;
        Ok(usize::try_from(n).unwrap_or(0))
    }

    pub fn is_empty(&self, account: &str) -> Result<bool> {
        self.len(account).map(|n| n == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resp(etag: &str, body: &str) -> CachedResponse {
        CachedResponse {
            etag: Some(etag.into()),
            last_modified: None,
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn put_get_roundtrip_overwrite_and_remove() {
        let c = HttpCacheDb::open_in_memory().unwrap();
        assert_eq!(c.get("github.com/ana", "u").unwrap(), None);
        let r = CachedResponse {
            etag: Some("W/\"a\"".into()),
            last_modified: Some("Wed, 21 Oct 2026 07:28:00 GMT".into()),
            body: b"[1,2]".to_vec(),
        };
        c.put("github.com/ana", "u", &r, 10).unwrap();
        assert_eq!(c.get("github.com/ana", "u").unwrap(), Some(r));
        c.put("github.com/ana", "u", &resp("\"b\"", "[3]"), 11)
            .unwrap();
        assert_eq!(c.len("github.com/ana").unwrap(), 1);
        assert_eq!(
            c.get("github.com/ana", "u").unwrap().unwrap().body,
            b"[3]".to_vec()
        );
        c.remove("github.com/ana", "u").unwrap();
        assert!(c.is_empty("github.com/ana").unwrap());
        c.remove("github.com/ana", "u").unwrap();
    }

    #[test]
    fn reopening_keeps_data_and_does_not_rerun_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("http-cache.sqlite");
        HttpCacheDb::open(&path)
            .unwrap()
            .put("a/ana", "u", &resp("\"x\"", "corpo"), 1)
            .unwrap();
        let c = HttpCacheDb::open(&path).unwrap();
        assert_eq!(
            c.get("a/ana", "u").unwrap().unwrap().body,
            b"corpo".to_vec()
        );
    }

    #[test]
    fn same_url_in_two_accounts_does_not_cross() {
        let c = HttpCacheDb::open_in_memory().unwrap();
        c.put("a/ana", "u", &resp("\"ana\"", "da ana"), 1).unwrap();
        c.put("a/bia", "u", &resp("\"bia\"", "da bia"), 1).unwrap();
        assert_eq!(
            c.get("a/ana", "u").unwrap().unwrap().etag.as_deref(),
            Some("\"ana\"")
        );
        assert_eq!(
            c.get("a/bia", "u").unwrap().unwrap().etag.as_deref(),
            Some("\"bia\"")
        );
        assert_eq!(c.get("a/", "u").unwrap(), None);
    }

    #[test]
    fn clear_account_only_clears_that_account_and_touch_renews() {
        let c = HttpCacheDb::open_in_memory().unwrap();
        c.put("a/ana", "u1", &resp("\"1\"", "x"), 1).unwrap();
        c.put("a/ana", "u2", &resp("\"2\"", "y"), 2).unwrap();
        c.put("a/bia", "u1", &resp("\"3\"", "z"), 3).unwrap();
        c.touch("a/ana", "u1", Some("\"novo\""), 99).unwrap();
        assert_eq!(
            c.get("a/ana", "u1").unwrap().unwrap().etag.as_deref(),
            Some("\"novo\"")
        );
        // Sem ETag novo, o antigo fica.
        c.touch("a/ana", "u2", None, 100).unwrap();
        assert_eq!(
            c.get("a/ana", "u2").unwrap().unwrap().etag.as_deref(),
            Some("\"2\"")
        );
        // Tocar o que não existe não cria nada.
        c.touch("a/ana", "nada", None, 100).unwrap();
        assert_eq!(c.len("a/ana").unwrap(), 2);
        c.clear_account("a/ana").unwrap();
        assert!(c.is_empty("a/ana").unwrap());
        assert_eq!(c.len("a/bia").unwrap(), 1);
    }

    #[test]
    fn the_per_account_cap_drops_the_oldest() {
        let c = HttpCacheDb::open_in_memory().unwrap().with_max_entries(3);
        for (i, url) in ["u1", "u2", "u3", "u4"].iter().enumerate() {
            c.put("a/ana", url, &resp("\"e\"", "x"), i as i64).unwrap();
        }
        assert_eq!(c.len("a/ana").unwrap(), 3);
        assert_eq!(c.get("a/ana", "u1").unwrap(), None);
        assert!(c.get("a/ana", "u4").unwrap().is_some());
        // Renovar uma entrada a poupa: a mais antiga agora é a u2.
        c.touch("a/ana", "u2", None, 10).unwrap();
        c.put("a/ana", "u5", &resp("\"e\"", "x"), 11).unwrap();
        assert!(c.get("a/ana", "u2").unwrap().is_some());
        assert_eq!(c.get("a/ana", "u3").unwrap(), None);
        // O teto é por conta.
        c.put("a/bia", "u1", &resp("\"e\"", "x"), 12).unwrap();
        assert_eq!(c.len("a/bia").unwrap(), 1);
    }

    #[test]
    fn oversized_bodies_are_not_stored() {
        let c = HttpCacheDb::open_in_memory().unwrap();
        let big = CachedResponse {
            etag: Some("\"e\"".into()),
            last_modified: None,
            body: vec![0; MAX_BODY_BYTES + 1],
        };
        c.put("a/ana", "u", &big, 1).unwrap();
        assert!(c.is_empty("a/ana").unwrap());
    }

    #[test]
    fn newer_files_are_refused_with_the_cache_code() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("http-cache.sqlite");
        HttpCacheDb::open(&path).unwrap();
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", 99)
            .unwrap();
        let err = HttpCacheDb::open(&path).err().unwrap();
        assert_eq!(err.code, ErrorCode::Cache);
    }
}
