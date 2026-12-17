//! Cache condicional (ETag / Last-Modified) das leituras da API e tratamento
//! do limite de requisições.
//!
//! - O cache é por conta (`host/login`) e URL, num SQLite próprio
//!   (`arauto_store::HttpCacheDb`). O token nunca entra na chave nem no arquivo.
//! - Falha do cache nunca derruba a chamada: vira aviso no log e a requisição
//!   segue sem ele.
//! - O limite (429, ou 403 com sinal de limite) repete só leituras, até
//!   `RetryPolicy::attempts` tentativas; escritas nunca repetem. Em qualquer
//!   caso que acaba em erro, o `RateLimitSink` recebe o instante em que volta.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use arauto_store::{CachedResponse, HttpCacheDb};
use reqwest::StatusCode;
use reqwest::header::HeaderMap;
use serde::Serialize;
use ts_rs::TS;

/// Evento `forge://rate-limit`: o limite da API foi atingido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct RateLimit {
    /// Segundos desde a época Unix em que o limite volta.
    #[ts(type = "number")]
    pub reset_at: i64,
}

/// Quem recebe o aviso de limite (no app, vira o evento do Tauri).
pub type RateLimitSink = Arc<dyn Fn(RateLimit) + Send + Sync>;

/// Quantas vezes e por quanto tempo uma leitura espera pelo limite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Tentativas no total (a original e as repetições).
    pub attempts: u32,
    /// Espera mínima antes da primeira repetição; dobra a cada repetição.
    pub base: Duration,
    /// Espera maior que isto não é feita: o erro volta na hora.
    pub max_wait: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: 3,
            base: Duration::from_secs(1),
            max_wait: Duration::from_secs(30),
        }
    }
}

impl RetryPolicy {
    /// Espera antes da repetição depois da tentativa `attempt` (1, 2, …).
    pub(crate) fn backoff(&self, attempt: u32) -> Duration {
        self.base
            .saturating_mul(1u32 << attempt.saturating_sub(1).min(16))
    }
}

/// Banco do cache, compartilhável entre clientes.
#[derive(Clone)]
pub struct HttpCache {
    db: Arc<Mutex<HttpCacheDb>>,
}

impl HttpCache {
    pub fn new(db: HttpCacheDb) -> Self {
        Self {
            db: Arc::new(Mutex::new(db)),
        }
    }

    /// Roda `f` no banco fora da thread assíncrona. Erro vira `None` + aviso.
    async fn with_db<T: Send + 'static>(
        &self,
        f: impl FnOnce(&HttpCacheDb) -> Result<T, arauto_core::AppError> + Send + 'static,
    ) -> Option<T> {
        let db = self.db.clone();
        let out = tokio::task::spawn_blocking(move || {
            let guard = db.lock().ok()?;
            match f(&guard) {
                Ok(v) => Some(v),
                Err(e) => {
                    tracing::warn!(error = %e, "cache http: falhou; seguindo sem ele");
                    None
                }
            }
        })
        .await;
        out.unwrap_or(None)
    }

    pub(crate) async fn get(&self, account: &str, url: &str) -> Option<CachedResponse> {
        let (a, u) = (account.to_owned(), url.to_owned());
        self.with_db(move |db| db.get(&a, &u)).await.flatten()
    }

    pub(crate) async fn put(&self, account: &str, url: &str, resp: CachedResponse) {
        let (a, u) = (account.to_owned(), url.to_owned());
        self.with_db(move |db| db.put(&a, &u, &resp, now_secs()))
            .await;
    }

    pub(crate) async fn touch(&self, account: &str, url: &str, etag: Option<String>) {
        let (a, u) = (account.to_owned(), url.to_owned());
        self.with_db(move |db| db.touch(&a, &u, etag.as_deref(), now_secs()))
            .await;
    }

    pub(crate) async fn remove(&self, account: &str, url: &str) {
        let (a, u) = (account.to_owned(), url.to_owned());
        self.with_db(move |db| db.remove(&a, &u)).await;
    }

    /// Apaga o que a conta tem guardado (ao desconectar).
    pub async fn clear_account(&self, account: &str) {
        let a = account.to_owned();
        self.with_db(move |db| db.clear_account(&a)).await;
    }

    #[cfg(test)]
    pub(crate) fn db(&self) -> std::sync::MutexGuard<'_, HttpCacheDb> {
        self.db.lock().unwrap()
    }
}

/// Cache e aviso de limite que os clientes criados por `GitHub::new` usam.
/// Definidos uma vez na abertura do app (como a configuração de rede).
#[derive(Clone, Default)]
pub(crate) struct Shared {
    pub cache: Option<HttpCache>,
    pub sink: Option<RateLimitSink>,
    pub policy: RetryPolicy,
}

static GLOBAL: OnceLock<Shared> = OnceLock::new();

/// Liga o cache e o aviso de limite para todos os clientes criados depois.
/// Só a primeira chamada vale. Os testes não chamam isto: injetam por cliente
/// com `GitHub::with_http_cache`.
pub fn install(cache: Option<HttpCache>, sink: Option<RateLimitSink>) {
    let _ = GLOBAL.set(Shared {
        cache,
        sink,
        policy: RetryPolicy::default(),
    });
}

pub(crate) fn shared() -> Shared {
    GLOBAL.get().cloned().unwrap_or_default()
}

/// Apaga o cache da conta no cache global, se houver.
pub async fn clear_account(account: &str) {
    if let Some(cache) = GLOBAL.get().and_then(|s| s.cache.as_ref()) {
        cache.clear_account(account).await;
    }
}

/// Id da conta na chave do cache: `host/login`, em minúsculas.
pub fn account_id(host: &str, login: &str) -> String {
    format!("{host}/{login}").to_lowercase()
}

pub(crate) fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Limite atingido, como a resposta o descreve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LimitHit {
    /// Quando a API volta, em segundos Unix.
    pub reset_at: i64,
    /// Quanto falta (a dica do servidor, ou 60 s sem dica).
    pub wait: Duration,
}

/// A resposta é de limite de requisições? 429; ou 403 com
/// `x-ratelimit-remaining: 0` ou `Retry-After`. Um 403 sem esses sinais é
/// falta de permissão, não limite.
pub(crate) fn limit_hit(status: StatusCode, headers: &HeaderMap, now: i64) -> Option<LimitHit> {
    let num = |name: &str| -> Option<i64> {
        headers.get(name)?.to_str().ok()?.trim().parse::<i64>().ok()
    };
    let retry_after = num("retry-after");
    let exhausted = headers
        .get("x-ratelimit-remaining")
        .is_some_and(|v| v == "0");
    let limited = status == StatusCode::TOO_MANY_REQUESTS
        || (status == StatusCode::FORBIDDEN && (exhausted || retry_after.is_some()));
    if !limited {
        return None;
    }
    let secs = match (retry_after, num("x-ratelimit-reset")) {
        (Some(s), _) => s.max(0),
        (None, Some(reset)) => (reset - now).max(0),
        (None, None) => 60,
    };
    Some(LimitHit {
        reset_at: now + secs,
        wait: Duration::from_secs(secs as u64),
    })
}

#[cfg(test)]
mod tests;
