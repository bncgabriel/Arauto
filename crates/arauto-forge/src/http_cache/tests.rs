use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use arauto_core::ErrorCode;
use reqwest::Method;
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::github::GitHub;

fn fast() -> RetryPolicy {
    RetryPolicy {
        attempts: 3,
        base: Duration::from_millis(10),
        max_wait: Duration::from_secs(5),
    }
}

fn memory_cache() -> HttpCache {
    HttpCache::new(HttpCacheDb::open_in_memory().unwrap())
}

struct Events(Arc<Mutex<Vec<RateLimit>>>);

impl Events {
    fn new() -> (Self, RateLimitSink) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l = log.clone();
        (Self(log), Arc::new(move |e| l.lock().unwrap().push(e)))
    }
    fn all(&self) -> Vec<RateLimit> {
        self.0.lock().unwrap().clone()
    }
}

fn client(
    server: &MockServer,
    cache: Option<&HttpCache>,
    sink: Option<RateLimitSink>,
    login: Option<&str>,
) -> GitHub {
    let gh = GitHub::with_api("github.com", &server.uri(), "tok-segredo-123")
        .unwrap()
        .with_http_cache(cache.cloned(), sink, fast());
    match login {
        Some(l) => gh.with_account(l),
        None => gh,
    }
}

async fn get(gh: &GitHub, p: &str) -> Result<Value, arauto_core::AppError> {
    gh.request(Method::GET, p).await
}

// --- lógica pura ---

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut h = HeaderMap::new();
    for (k, v) in pairs {
        h.insert(
            reqwest::header::HeaderName::from_bytes(k.as_bytes()).unwrap(),
            v.parse().unwrap(),
        );
    }
    h
}

#[test]
fn limit_detection_reads_status_and_headers() {
    let now = 1_000;
    let none = HeaderMap::new();
    assert_eq!(limit_hit(StatusCode::OK, &none, now), None);
    assert_eq!(limit_hit(StatusCode::FORBIDDEN, &none, now), None);
    assert_eq!(limit_hit(StatusCode::NOT_FOUND, &none, now), None);
    let remaining0 = headers(&[
        ("x-ratelimit-remaining", "0"),
        ("x-ratelimit-reset", "1090"),
    ]);
    let hit = limit_hit(StatusCode::FORBIDDEN, &remaining0, now).unwrap();
    assert_eq!((hit.reset_at, hit.wait), (1_090, Duration::from_secs(90)));
    let retry = headers(&[("retry-after", "7"), ("x-ratelimit-reset", "5000")]);
    let hit = limit_hit(StatusCode::TOO_MANY_REQUESTS, &retry, now).unwrap();
    assert_eq!((hit.reset_at, hit.wait), (1_007, Duration::from_secs(7)));
    // 403 só com Retry-After também é limite secundário.
    assert!(limit_hit(StatusCode::FORBIDDEN, &retry, now).is_some());
    // Sem dica: um minuto. Reset no passado e Retry-After inválido não quebram.
    let hit = limit_hit(StatusCode::TOO_MANY_REQUESTS, &none, now).unwrap();
    assert_eq!(hit.reset_at, 1_060);
    let past = headers(&[("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "10")]);
    assert_eq!(
        limit_hit(StatusCode::FORBIDDEN, &past, now).unwrap().wait,
        Duration::ZERO
    );
    let date = headers(&[("retry-after", "Wed, 21 Oct 2026 07:28:00 GMT")]);
    assert_eq!(limit_hit(StatusCode::FORBIDDEN, &date, now), None);
}

#[test]
fn backoff_doubles() {
    let p = RetryPolicy::default();
    assert_eq!(p.backoff(1), Duration::from_secs(1));
    assert_eq!(p.backoff(2), Duration::from_secs(2));
    assert_eq!(p.backoff(3), Duration::from_secs(4));
}

#[test]
fn account_id_is_lowercase_and_has_no_token() {
    assert_eq!(account_id("GitHub.com", "Ana"), "github.com/ana");
}

// --- cache condicional ---

#[tokio::test]
async fn second_read_sends_if_none_match_and_reuses_the_body() {
    let server = MockServer::start().await;
    let list = json!([{"number": 1, "title": "a"}]);
    Mock::given(method("GET"))
        .and(path("/repos/o/r/pulls"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"abc\"")
                .set_body_json(&list),
        )
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/o/r/pulls"))
        .and(header("if-none-match", "\"abc\""))
        .respond_with(ResponseTemplate::new(304))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    let cache = memory_cache();
    let gh = client(&server, Some(&cache), None, Some("Ana"));
    let first = get(&gh, "/repos/o/r/pulls").await.unwrap();
    let second = get(&gh, "/repos/o/r/pulls").await.unwrap();
    assert_eq!(first, list);
    assert_eq!(second, first);
}

#[tokio::test]
async fn last_modified_is_used_when_there_is_no_etag() {
    let server = MockServer::start().await;
    let stamp = "Wed, 21 Oct 2026 07:28:00 GMT";
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("last-modified", stamp)
                .set_body_json(json!({"v": 1})),
        )
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/x"))
        // (o matcher `header` quebraria o valor nas vírgulas da data)
        .and(|req: &wiremock::Request| {
            req.headers
                .get("if-modified-since")
                .is_some_and(|v| v.as_bytes() == stamp.as_bytes())
        })
        .respond_with(ResponseTemplate::new(304))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    let cache = memory_cache();
    let gh = client(&server, Some(&cache), None, Some("ana"));
    assert_eq!(get(&gh, "/x").await.unwrap(), json!({"v": 1}));
    assert_eq!(get(&gh, "/x").await.unwrap(), json!({"v": 1}));
}

#[tokio::test]
async fn accounts_do_not_share_validators() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"a\"")
                .set_body_json(json!({"v": 1})),
        )
        .expect(2)
        .mount(&server)
        .await;
    // Nenhuma requisição pode levar o ETag de outra conta.
    Mock::given(method("GET"))
        .and(path("/x"))
        .and(header("if-none-match", "\"a\""))
        .respond_with(ResponseTemplate::new(304))
        .with_priority(1)
        .expect(0)
        .mount(&server)
        .await;
    let cache = memory_cache();
    get(&client(&server, Some(&cache), None, Some("ana")), "/x")
        .await
        .unwrap();
    get(&client(&server, Some(&cache), None, Some("bia")), "/x")
        .await
        .unwrap();
}

#[tokio::test]
async fn nothing_is_stored_without_an_account_or_validators() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/with"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"a\"")
                .set_body_json(json!([])),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/without"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    let cache = memory_cache();
    // Sem conta (ex.: validar o token ao conectar).
    get(&client(&server, Some(&cache), None, None), "/with")
        .await
        .unwrap();
    // Com conta, mas sem ETag nem Last-Modified.
    get(
        &client(&server, Some(&cache), None, Some("ana")),
        "/without",
    )
    .await
    .unwrap();
    assert!(cache.db().is_empty("github.com/ana").unwrap());
    assert_eq!(cache.db().len("github.com/").unwrap(), 0);
}

#[tokio::test]
async fn unreadable_stored_body_is_dropped_and_refetched() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/x"))
        .and(header("if-none-match", "\"old\""))
        .respond_with(ResponseTemplate::new(304))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"new\"")
                .set_body_json(json!({"v": 2})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let cache = memory_cache();
    let url = format!("{}/x", server.uri());
    cache
        .db()
        .put(
            "github.com/ana",
            &url,
            &CachedResponse {
                etag: Some("\"old\"".into()),
                last_modified: None,
                body: b"isto nao e json".to_vec(),
            },
            1,
        )
        .unwrap();
    let gh = client(&server, Some(&cache), None, Some("ana"));
    assert_eq!(get(&gh, "/x").await.unwrap(), json!({"v": 2}));
    let kept = cache.db().get("github.com/ana", &url).unwrap().unwrap();
    assert_eq!(kept.etag.as_deref(), Some("\"new\""));
}

// --- limite de requisições ---

#[tokio::test]
async fn read_waits_for_retry_after_and_succeeds() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "1"))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true})))
        .expect(1)
        .mount(&server)
        .await;
    let (events, sink) = Events::new();
    let gh = client(&server, None, Some(sink), Some("ana"));
    let start = Instant::now();
    assert_eq!(get(&gh, "/x").await.unwrap(), json!({"ok": true}));
    assert!(start.elapsed() >= Duration::from_millis(990));
    // Recuperou: nada a avisar.
    assert!(events.all().is_empty());
}

#[tokio::test]
async fn exhausted_primary_limit_with_a_near_reset_is_retried() {
    let server = MockServer::start().await;
    let reset = now_secs() + 2;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("x-ratelimit-remaining", "0")
                .insert_header("x-ratelimit-reset", reset.to_string().as_str())
                .set_body_json(json!({"message": "API rate limit exceeded"})),
        )
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!(1)))
        .expect(1)
        .mount(&server)
        .await;
    let gh = client(&server, None, None, None);
    assert_eq!(get(&gh, "/x").await.unwrap(), json!(1));
}

#[tokio::test]
async fn far_reset_fails_at_once_and_emits_the_event() {
    let server = MockServer::start().await;
    let reset = now_secs() + 3_600;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("x-ratelimit-remaining", "0")
                .insert_header("x-ratelimit-reset", reset.to_string().as_str())
                .set_body_json(json!({"message": "API rate limit exceeded"})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let (events, sink) = Events::new();
    // Sem conta (como no login): o aviso vale mesmo assim.
    let gh = client(&server, None, Some(sink), None);
    let start = Instant::now();
    let err = get(&gh, "/x").await.unwrap_err();
    assert!(start.elapsed() < Duration::from_secs(1));
    assert_eq!(err.code, ErrorCode::Forge);
    assert!(err.message.contains("Limite"));
    assert_eq!(events.all(), vec![RateLimit { reset_at: reset }]);
}

#[tokio::test]
async fn read_gives_up_after_three_attempts() {
    let server = MockServer::start().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(move |_: &wiremock::Request| {
            c.fetch_add(1, Ordering::SeqCst);
            ResponseTemplate::new(429).insert_header("retry-after", "0")
        })
        .expect(3)
        .mount(&server)
        .await;
    let (events, sink) = Events::new();
    let gh = client(&server, None, Some(sink), Some("ana"));
    let err = get(&gh, "/x").await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Forge);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(events.all().len(), 1);
}

#[tokio::test]
async fn writes_never_repeat() {
    let server = MockServer::start().await;
    for (m, p) in [
        ("POST", "/w"),
        ("DELETE", "/d"),
        ("POST", "/repos/o/r/actions/jobs/9/rerun"),
    ] {
        Mock::given(method(m))
            .and(path(p))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "0"))
            .expect(1)
            .mount(&server)
            .await;
    }
    let (events, sink) = Events::new();
    let gh = client(&server, None, Some(sink), Some("ana"));
    let post = gh
        .send::<Value, Value>(Method::POST, "/w", Some(&json!({"a": 1})))
        .await
        .unwrap_err();
    assert_eq!(post.code, ErrorCode::Forge);
    assert_eq!(gh.delete("/d").await.unwrap_err().code, ErrorCode::Forge);
    assert_eq!(
        gh.rerun_job("o", "r", 9).await.unwrap_err().code,
        ErrorCode::Forge
    );
    assert_eq!(events.all().len(), 3);
}

#[tokio::test]
async fn forbidden_without_limit_signs_is_still_no_access() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(
            ResponseTemplate::new(403).set_body_json(json!({"message": "Resource not accessible"})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let (events, sink) = Events::new();
    let gh = client(&server, None, Some(sink), Some("ana"));
    assert_eq!(get(&gh, "/x").await.unwrap_err().code, ErrorCode::Auth);
    assert!(events.all().is_empty());
}

#[tokio::test]
async fn job_log_is_a_read_that_waits_but_is_not_cached() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/o/r/actions/jobs/5/logs"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "0"))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/o/r/actions/jobs/5/logs"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"l\"")
                .set_body_string("linha 1\nlinha 2\n"),
        )
        .expect(1)
        .mount(&server)
        .await;
    let cache = memory_cache();
    let gh = client(&server, Some(&cache), None, Some("ana"));
    let log = gh.job_log("o", "r", 5).await.unwrap();
    assert!(log.available);
    assert!(cache.db().is_empty("github.com/ana").unwrap());
}

// --- segredo ---

#[tokio::test]
async fn the_sqlite_file_never_holds_the_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"a\"")
                .set_body_json(json!({"v": "texto"})),
        )
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    {
        let cache =
            HttpCache::new(HttpCacheDb::open(&dir.path().join("http-cache.sqlite")).unwrap());
        let gh = client(&server, Some(&cache), None, Some("ana"));
        get(&gh, "/x").await.unwrap();
        get(&gh, "/x").await.unwrap();
        assert_eq!(cache.db().len("github.com/ana").unwrap(), 1);
    }
    let mut seen = 0;
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        seen += 1;
        assert!(
            !bytes
                .windows(b"tok-segredo-123".len())
                .any(|w| w == b"tok-segredo-123")
        );
    }
    assert!(seen >= 1);
}

#[tokio::test]
async fn clearing_an_account_forgets_only_that_account() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/x"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"a\"")
                .set_body_json(json!([])),
        )
        .mount(&server)
        .await;
    let cache = memory_cache();
    for login in ["ana", "bia"] {
        get(&client(&server, Some(&cache), None, Some(login)), "/x")
            .await
            .unwrap();
    }
    assert_eq!(cache.db().len("github.com/ana").unwrap(), 1);
    cache.clear_account(&account_id("github.com", "Ana")).await;
    assert!(cache.db().is_empty("github.com/ana").unwrap());
    assert_eq!(cache.db().len("github.com/bia").unwrap(), 1);
}
