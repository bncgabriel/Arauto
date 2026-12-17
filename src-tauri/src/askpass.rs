//! Perguntas de credencial e SSH na interface.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arauto_git::AskpassRuns;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::oneshot;
use ts_rs::TS;

pub const REQUEST_EVENT: &str = "askpass://request";
pub const CLOSE_EVENT: &str = "askpass://close";

const MAX_LINE_BYTES: usize = 64 * 1024;
const HELPER_WAIT: Duration = Duration::from_secs(130);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct AskpassRequest {
    pub id: u32,
    pub prompt: String,
    pub secret: bool,
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hello {
    pub token: String,
    pub run: u64,
    pub prompt: String,
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Reply {
    answer: Option<String>,
}

pub struct Kind {
    pub secret: bool,
    pub confirm: bool,
}

pub fn classify(prompt: &str, confirm_hint: bool) -> Kind {
    let lower = prompt.to_ascii_lowercase();
    let confirm = confirm_hint || lower.contains("(yes/no");
    let secret = !confirm && !lower.trim_start().starts_with("username");
    Kind { secret, confirm }
}

pub struct Broker {
    next_id: AtomicU32,
    pending: Mutex<HashMap<u32, oneshot::Sender<Option<String>>>>,
    emit_request: Arc<dyn Fn(AskpassRequest) + Send + Sync>,
    emit_close: Arc<dyn Fn(u32) + Send + Sync>,
    timeout: Duration,
    runs: Arc<AskpassRuns>,
}

impl Broker {
    pub fn new(
        emit_request: impl Fn(AskpassRequest) + Send + Sync + 'static,
        emit_close: impl Fn(u32) + Send + Sync + 'static,
        timeout: Duration,
        runs: Arc<AskpassRuns>,
    ) -> Self {
        Self {
            next_id: AtomicU32::new(0),
            pending: Mutex::new(HashMap::new()),
            emit_request: Arc::new(emit_request),
            emit_close: Arc::new(emit_close),
            timeout,
            runs,
        }
    }

    pub fn reply(&self, id: u32, answer: Option<String>) -> bool {
        let tx = self.pending.lock().unwrap().remove(&id);
        match tx {
            Some(tx) => {
                let cleaned = answer.map(|s| s.trim_end_matches(['\r', '\n']).to_owned());
                let _ = tx.send(cleaned);
                true
            }
            None => false,
        }
    }

    fn insert_pending(&self) -> (u32, oneshot::Receiver<Option<String>>) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        (id, rx)
    }

    fn drop_pending(&self, id: u32) {
        if self.pending.lock().unwrap().remove(&id).is_some() {
            (self.emit_close)(id);
        }
    }
}

pub struct Server {
    endpoint: String,
    token: String,
    #[cfg(unix)]
    dir: Option<PathBuf>,
}

impl Server {
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub fn token(&self) -> &str {
        &self.token
    }
}

#[cfg(unix)]
impl Drop for Server {
    fn drop(&mut self) {
        if let Some(dir) = self.dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("getrandom");
    let mut out = String::with_capacity(bytes * 2);
    for b in buf {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[cfg(unix)]
pub fn start(broker: Arc<Broker>) -> std::io::Result<Server> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::net::UnixListener;

    let token = random_hex(16);
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!(
        "arauto-askpass-{}-{}",
        std::process::id(),
        random_hex(4)
    ));
    std::fs::create_dir_all(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    let sock_path = dir.join("s.sock");
    let listener = UnixListener::bind(&sock_path)?;
    let endpoint = sock_path.to_string_lossy().into_owned();
    let expected_token = token.clone();

    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let broker = broker.clone();
            let expected = expected_token.clone();
            tokio::spawn(async move {
                handle_conn(stream, broker, expected).await;
            });
        }
    });

    Ok(Server {
        endpoint,
        token,
        dir: Some(dir),
    })
}

#[cfg(windows)]
pub fn start(broker: Arc<Broker>) -> std::io::Result<Server> {
    use tokio::net::windows::named_pipe::ServerOptions;

    let token = random_hex(16);
    let endpoint = format!(
        r"\\.\pipe\arauto-askpass-{}-{}",
        std::process::id(),
        random_hex(4)
    );
    let first = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&endpoint)?;
    let ep = endpoint.clone();
    let expected_token = token.clone();

    tokio::spawn(async move {
        let mut server = first;
        loop {
            if server.connect().await.is_err() {
                break;
            }
            let connected = server;
            server = match ServerOptions::new().reject_remote_clients(true).create(&ep) {
                Ok(s) => s,
                Err(_) => break,
            };
            let broker = broker.clone();
            let expected = expected_token.clone();
            tokio::spawn(async move {
                handle_conn(connected, broker, expected).await;
            });
        }
    });

    Ok(Server { endpoint, token })
}

async fn handle_conn<S>(stream: S, broker: Arc<Broker>, expected_token: String)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let mut limited = tokio::io::BufReader::new(reader.take(MAX_LINE_BYTES as u64));
    let mut line = String::new();
    match limited.read_line(&mut line).await {
        Ok(0) | Err(_) => return,
        Ok(_) => {}
    }
    let hello: Hello = match serde_json::from_str(line.trim_end()) {
        Ok(h) => h,
        Err(_) => return,
    };
    if hello.token != expected_token {
        return;
    }

    let kind = classify(&hello.prompt, hello.confirm);
    let (id, rx) = broker.insert_pending();
    (broker.emit_request)(AskpassRequest {
        id,
        prompt: hello.prompt,
        secret: kind.secret,
        confirm: kind.confirm,
    });

    let mut inner_reader = limited.into_inner().into_inner();
    let mut eof_buf = [0u8; 1];

    let reply = tokio::select! {
        res = rx => match res {
            Ok(Some(ans)) => Some(ans),
            Ok(None) => {
                broker.runs.mark_cancelled(hello.run);
                None
            }
            Err(_) => {
                broker.drop_pending(id);
                return;
            }
        },
        _ = tokio::time::sleep(broker.timeout) => {
            broker.drop_pending(id);
            None
        }
        _ = inner_reader.read(&mut eof_buf) => {
            broker.drop_pending(id);
            return;
        }
    };

    if let Ok(mut json) = serde_json::to_string(&Reply { answer: reply }) {
        json.push('\n');
        let _ = writer.write_all(json.as_bytes()).await;
        let _ = writer.flush().await;
    }
}

pub fn ask_via(endpoint: &str, hello: &Hello, wait: Duration) -> Option<String> {
    #[cfg(unix)]
    let mut stream = {
        let s = std::os::unix::net::UnixStream::connect(endpoint).ok()?;
        let _ = s.set_read_timeout(Some(wait));
        let _ = s.set_write_timeout(Some(wait));
        s
    };
    #[cfg(windows)]
    let mut stream = {
        let _ = wait;
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(endpoint)
            .ok()?
    };

    let mut msg = serde_json::to_string(hello).ok()?;
    msg.push('\n');
    stream.write_all(msg.as_bytes()).ok()?;
    stream.flush().ok()?;

    let mut reader = BufReader::new(stream.take(MAX_LINE_BYTES as u64));
    let mut line = String::new();
    let n = reader.read_line(&mut line).ok()?;
    if n == 0 {
        return None;
    }
    let reply: Reply = serde_json::from_str(line.trim_end()).ok()?;
    reply.answer
}

/// Se o processo foi chamado pelo git/ssh como `GIT_ASKPASS`/`SSH_ASKPASS`
/// (ou com `--askpass`), responde pela saída padrão e devolve o código de saída.
pub fn run_helper() -> Option<i32> {
    let has_endpoint = std::env::var_os("ARAUTO_ASKPASS_ENDPOINT").is_some();
    let has_flag = std::env::args_os().nth(1).as_deref() == Some(OsStr::new("--askpass"));
    if !has_endpoint && !has_flag {
        return None;
    }

    let ssh_prompt = std::env::var("SSH_ASKPASS_PROMPT").ok();
    if ssh_prompt.as_deref() == Some("none") {
        return Some(0);
    }
    let confirm = ssh_prompt.as_deref() == Some("confirm");

    let endpoint = match std::env::var("ARAUTO_ASKPASS_ENDPOINT") {
        Ok(v) if !v.is_empty() => v,
        _ => return Some(1),
    };
    let token = match std::env::var("ARAUTO_ASKPASS_TOKEN") {
        Ok(v) if !v.is_empty() => v,
        _ => return Some(1),
    };
    let run = std::env::var("ARAUTO_ASKPASS_RUN")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let prompt = std::env::args().skip(1).last().unwrap_or_default();

    let hello = Hello {
        token,
        run,
        prompt,
        confirm,
    };
    match ask_via(&endpoint, &hello, HELPER_WAIT) {
        Some(ans) => {
            if confirm {
                if ans == "yes" { Some(0) } else { Some(1) }
            } else {
                println!("{ans}");
                Some(0)
            }
        }
        None => Some(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// Servidor de teste: cada pedido novo vai para o canal; os fechamentos também.
    struct Harness {
        server: Server,
        broker: Arc<Broker>,
        runs: Arc<AskpassRuns>,
        requests: mpsc::Receiver<AskpassRequest>,
        closes: mpsc::Receiver<u32>,
    }

    fn harness(timeout: Duration) -> Harness {
        let (req_tx, requests) = mpsc::channel();
        let (close_tx, closes) = mpsc::channel();
        let runs = Arc::new(AskpassRuns::default());
        let broker = Arc::new(Broker::new(
            move |r| {
                let _ = req_tx.send(r);
            },
            move |id| {
                let _ = close_tx.send(id);
            },
            timeout,
            runs.clone(),
        ));
        let server = start(broker.clone()).expect("servidor local");
        Harness {
            server,
            broker,
            runs,
            requests,
            closes,
        }
    }

    fn hello(h: &Harness, prompt: &str) -> Hello {
        Hello {
            token: h.server.token().to_owned(),
            run: 7,
            prompt: prompt.to_owned(),
            confirm: false,
        }
    }

    /// Faz a pergunta de uma thread (o cliente é síncrono, como o helper).
    fn ask_in_thread(endpoint: String, hello: Hello) -> std::thread::JoinHandle<Option<String>> {
        std::thread::spawn(move || ask_via(&endpoint, &hello, Duration::from_secs(10)))
    }

    const WAIT: Duration = Duration::from_secs(5);

    impl Harness {
        fn runs_cancelled(&self, run: u64) -> bool {
            self.runs.was_cancelled(run)
        }
    }

    #[test]
    fn classifies_prompts() {
        let user = classify("Username for 'https://github.com': ", false);
        assert_eq!((user.secret, user.confirm), (false, false));
        for pw in [
            "Password for 'https://octo@github.com': ",
            "Enter passphrase for key '/home/x/.ssh/id_ed25519': ",
            "octo@host's password: ",
            "Verification code: ",
        ] {
            let k = classify(pw, false);
            assert_eq!((k.secret, k.confirm), (true, false), "{pw}");
        }
        let yn = classify(
            "The authenticity of host 'h' can't be established.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ",
            false,
        );
        assert_eq!((yn.secret, yn.confirm), (false, true));
        assert!(classify("Aceitar a chave?", true).confirm);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn answer_reaches_the_client() {
        let h = harness(WAIT);
        let client = ask_in_thread(
            h.server.endpoint().to_owned(),
            hello(&h, "Password for 'https://x': "),
        );
        let req = h.requests.recv_timeout(WAIT).expect("evento de pedido");
        assert_eq!(req.prompt, "Password for 'https://x': ");
        assert!(req.secret && !req.confirm);
        assert!(h.broker.reply(req.id, Some("s3nha".into())));
        assert_eq!(client.join().unwrap().as_deref(), Some("s3nha"));
        // Respondido: não há `close` e o pedido não existe mais.
        assert!(h.closes.try_recv().is_err());
        assert!(!h.broker.reply(req.id, Some("outra".into())));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_returns_none_and_marks_the_run() {
        let h = harness(WAIT);
        let client = ask_in_thread(h.server.endpoint().to_owned(), hello(&h, "Password: "));
        let req = h.requests.recv_timeout(WAIT).unwrap();
        assert!(h.broker.reply(req.id, None));
        assert_eq!(client.join().unwrap(), None);
        assert!(h.runs_cancelled(7));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn wrong_token_is_refused_without_event() {
        let h = harness(WAIT);
        let mut bad = hello(&h, "Password: ");
        bad.token = "errado".into();
        let endpoint = h.server.endpoint().to_owned();
        let got =
            tokio::task::spawn_blocking(move || ask_via(&endpoint, &bad, Duration::from_secs(10)))
                .await
                .unwrap();
        assert_eq!(got, None);
        assert!(h.requests.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn timeout_answers_none_and_closes_the_request() {
        let h = harness(Duration::from_millis(150));
        let endpoint = h.server.endpoint().to_owned();
        let hello = hello(&h, "Password: ");
        let got = tokio::task::spawn_blocking(move || {
            ask_via(&endpoint, &hello, Duration::from_secs(10))
        })
        .await
        .unwrap();
        assert_eq!(got, None);
        let req = h.requests.recv_timeout(WAIT).unwrap();
        assert_eq!(h.closes.recv_timeout(WAIT).unwrap(), req.id);
        // Tempo limite não é Cancelar.
        assert!(!h.runs_cancelled(7));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn dropped_connection_releases_the_request() {
        let h = harness(WAIT);
        // O cliente desiste logo (como o git morto por um job cancelado).
        let endpoint = h.server.endpoint().to_owned();
        let hello = hello(&h, "Password: ");
        let client =
            std::thread::spawn(move || ask_via(&endpoint, &hello, Duration::from_millis(200)));
        let req = h.requests.recv_timeout(WAIT).unwrap();
        assert_eq!(client.join().unwrap(), None);
        assert_eq!(h.closes.recv_timeout(WAIT).unwrap(), req.id);
        assert!(!h.broker.reply(req.id, Some("tarde".into())));
    }

    #[test]
    fn missing_server_means_exit_code_one() {
        let dir = tempfile::tempdir().unwrap();
        let hello = Hello {
            token: "t".into(),
            run: 1,
            prompt: "x".into(),
            confirm: false,
        };
        let endpoint = dir
            .path()
            .join("nao-existe.sock")
            .to_string_lossy()
            .into_owned();
        assert_eq!(ask_via(&endpoint, &hello, Duration::from_secs(2)), None);
    }

    #[test]
    fn tokens_are_random_and_long() {
        let a = random_hex(16);
        assert_eq!(a.len(), 32);
        assert_ne!(a, random_hex(16));
    }
}
