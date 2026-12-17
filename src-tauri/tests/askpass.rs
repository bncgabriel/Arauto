//! O git de verdade pergunta, o binário do Arauto repassa a pergunta para o
//! servidor local e a resposta volta para o git.

use std::process::{Command, Output, Stdio};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use arauto_git::AskpassRuns;
use arauto_lib::askpass::{AskpassRequest, Broker, Server, start};

struct Rig {
    server: Server,
    broker: Arc<Broker>,
    runs: Arc<AskpassRuns>,
    requests: mpsc::Receiver<AskpassRequest>,
}

fn rig() -> Rig {
    rig_with_timeout(Duration::from_secs(20))
}

fn rig_with_timeout(timeout: Duration) -> Rig {
    let (tx, requests) = mpsc::channel();
    let runs = Arc::new(AskpassRuns::default());
    let broker = Arc::new(Broker::new(
        move |r| {
            let _ = tx.send(r);
        },
        |_| {},
        timeout,
        runs.clone(),
    ));
    let server = start(broker.clone()).expect("servidor local");
    Rig {
        server,
        broker,
        runs,
        requests,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn git_reads_the_answers_given_in_the_app() {
    let rig = rig();
    let home = tempfile::tempdir().unwrap();
    let broker = rig.broker.clone();
    let requests = rig.requests;
    let responder = std::thread::spawn(move || {
        let mut seen = Vec::new();
        while let Ok(req) = requests.recv_timeout(Duration::from_secs(10)) {
            let answer = if req.prompt.starts_with("Username") {
                assert!(!req.secret, "usuário aparece em claro");
                "octo"
            } else {
                assert!(req.secret, "senha tem de ser mascarada");
                "s3nha"
            };
            seen.push(req.prompt.clone());
            broker.reply(req.id, Some(answer.to_owned()));
            if seen.len() == 2 {
                break;
            }
        }
        seen
    });
    let endpoint = rig.server.endpoint().to_owned();
    let token = rig.server.token().to_owned();
    let home_path = home.path().to_owned();
    let out =
        tokio::task::spawn_blocking(move || credential_fill(&endpoint, &token, &home_path, 3))
            .await
            .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("username=octo"), "{text}");
    assert!(text.contains("password=s3nha"), "{text}");
    let seen = responder.join().unwrap();
    assert!(seen[0].starts_with("Username for"), "{seen:?}");
    assert!(seen[1].starts_with("Password for"), "{seen:?}");
    assert!(!rig.runs.was_cancelled(3));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_makes_git_fail_and_marks_the_run() {
    let rig = rig();
    let home = tempfile::tempdir().unwrap();
    let broker = rig.broker.clone();
    let requests = rig.requests;
    let responder = std::thread::spawn(move || {
        let req = requests.recv_timeout(Duration::from_secs(10)).unwrap();
        broker.reply(req.id, None);
    });
    let endpoint = rig.server.endpoint().to_owned();
    let token = rig.server.token().to_owned();
    let home_path = home.path().to_owned();
    let out =
        tokio::task::spawn_blocking(move || credential_fill(&endpoint, &token, &home_path, 9))
            .await
            .unwrap();
    responder.join().unwrap();
    assert!(!out.status.success());
    assert!(!String::from_utf8_lossy(&out.stdout).contains("password="));
    assert!(rig.runs.was_cancelled(9));
}

/// `git credential fill` para um host qualquer: precisa de usuário e senha,
/// então pergunta pelo `GIT_ASKPASS`. Sem ajudantes nem configuração do usuário.
fn credential_fill(endpoint: &str, token: &str, home: &std::path::Path, run: u64) -> Output {
    let mut child = Command::new("git")
        .args(["-c", "credential.helper=", "credential", "fill"])
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", env!("CARGO_BIN_EXE_arauto"))
        .env("ARAUTO_ASKPASS_ENDPOINT", endpoint)
        .env("ARAUTO_ASKPASS_TOKEN", token)
        .env("ARAUTO_ASKPASS_RUN", run.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("git");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(b"protocol=https\nhost=example.com\n\n")
            .unwrap();
    }
    child.wait_with_output().unwrap()
}

/// O helper sozinho: nada no stdout e saída 1.
fn run_helper(endpoint: &str, token: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arauto"))
        .arg("Password for 'https://example.com': ")
        .env("ARAUTO_ASKPASS_ENDPOINT", endpoint)
        .env("ARAUTO_ASKPASS_TOKEN", token)
        .env("ARAUTO_ASKPASS_RUN", "1")
        .output()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn helper_exits_one_on_timeout() {
    let rig = rig_with_timeout(Duration::from_millis(200));
    let (endpoint, token) = (
        rig.server.endpoint().to_owned(),
        rig.server.token().to_owned(),
    );
    let out = tokio::task::spawn_blocking(move || run_helper(&endpoint, &token))
        .await
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn helper_exits_one_on_wrong_token() {
    let rig = rig();
    let endpoint = rig.server.endpoint().to_owned();
    let out = tokio::task::spawn_blocking(move || run_helper(&endpoint, "errado"))
        .await
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(
        rig.requests.try_recv().is_err(),
        "token errado gerou pedido"
    );
}
