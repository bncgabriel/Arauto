//! Fila de operações.
//!
//! Por repositório, operações de escrita rodam uma de cada vez, na ordem em que
//! chegaram; leituras rodam em paralelo e não esperam escritas. Toda operação
//! tem id, pode ser cancelada e emite eventos de progresso que a interface
//! mostra num painel único.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tokio::sync::{broadcast, oneshot};
use tokio_util::sync::CancellationToken;
use ts_rs::TS;

use crate::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[ts(export, type = "number")]
pub struct JobId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum JobKind {
    Read,
    Write,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum JobEvent {
    Queued {
        id: JobId,
        repo: String,
        label: String,
        kind: JobKind,
    },
    Started {
        id: JobId,
    },
    Progress {
        id: JobId,
        message: String,
        percent: Option<u8>,
    },
    Done {
        id: JobId,
    },
    Failed {
        id: JobId,
        error: AppError,
    },
    Cancelled {
        id: JobId,
    },
}

/// O que a operação recebe para relatar progresso e saber se foi cancelada.
#[derive(Clone)]
pub struct JobContext {
    pub id: JobId,
    pub cancel: CancellationToken,
    events: broadcast::Sender<JobEvent>,
}

impl JobContext {
    pub fn progress(&self, message: impl Into<String>, percent: Option<u8>) {
        let _ = self.events.send(JobEvent::Progress {
            id: self.id,
            message: message.into(),
            percent: percent.map(|p| p.min(100)),
        });
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

#[derive(Clone)]
pub struct JobQueue {
    inner: Arc<Inner>,
}

struct Inner {
    next_id: AtomicU64,
    events: broadcast::Sender<JobEvent>,
    /// Por repositório, o sinal de término da última escrita enfileirada.
    write_tail: Mutex<HashMap<String, oneshot::Receiver<()>>>,
    tokens: Mutex<HashMap<JobId, CancellationToken>>,
}

impl Default for JobQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl JobQueue {
    pub fn new() -> Self {
        let (events, _) = broadcast::channel(1024);
        Self {
            inner: Arc::new(Inner {
                next_id: AtomicU64::new(1),
                events,
                write_tail: Mutex::new(HashMap::new()),
                tokens: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<JobEvent> {
        self.inner.events.subscribe()
    }

    /// Pede o cancelamento. A operação vê o token e encerra; se ainda estava na
    /// fila, nem começa. Devolve `false` se o id não existe (já terminou).
    pub fn cancel(&self, id: JobId) -> bool {
        match self.inner.tokens.lock().unwrap().get(&id) {
            Some(t) => {
                t.cancel();
                true
            }
            None => false,
        }
    }

    /// Enfileira a operação e devolve o id na hora. O resultado chega pelos eventos
    /// e pelo `JoinHandle`.
    pub fn submit<F, Fut, T>(
        &self,
        repo: impl Into<String>,
        kind: JobKind,
        label: impl Into<String>,
        work: F,
    ) -> (JobId, tokio::task::JoinHandle<Result<T, AppError>>)
    where
        F: FnOnce(JobContext) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, AppError>> + Send + 'static,
        T: Send + 'static,
    {
        let repo = repo.into();
        let id = JobId(self.inner.next_id.fetch_add(1, Ordering::Relaxed));
        let cancel = CancellationToken::new();
        self.inner.tokens.lock().unwrap().insert(id, cancel.clone());

        let ctx = JobContext {
            id,
            cancel,
            events: self.inner.events.clone(),
        };
        let _ = self.inner.events.send(JobEvent::Queued {
            id,
            repo: repo.clone(),
            label: label.into(),
            kind,
        });

        // Escritas formam uma corrente por repositório: cada uma espera o sinal da
        // anterior e libera o seu ao terminar. O elo é criado aqui, de forma síncrona,
        // então a ordem de execução é a ordem de chamada de `submit`.
        let chain = match kind {
            JobKind::Write => {
                let (done_tx, done_rx) = oneshot::channel::<()>();
                let prev = self.inner.write_tail.lock().unwrap().insert(repo, done_rx);
                Some((prev, done_tx))
            }
            JobKind::Read => None,
        };

        let inner = self.inner.clone();
        let handle = tokio::spawn(async move {
            let mut release = None;
            let mut waiting_prev = None;
            if let Some((prev, done_tx)) = chain {
                release = Some(done_tx);
                if let Some(mut prev) = prev {
                    tokio::select! {
                        _ = &mut prev => {}
                        _ = ctx.cancel.cancelled() => waiting_prev = Some(prev),
                    }
                }
            }

            let result = if ctx.is_cancelled() {
                Err(AppError::cancelled())
            } else {
                let _ = inner.events.send(JobEvent::Started { id });
                work(ctx.clone()).await
            };
            let event = match &result {
                Ok(_) => JobEvent::Done { id },
                Err(_) if ctx.is_cancelled() => JobEvent::Cancelled { id },
                Err(e) => JobEvent::Failed {
                    id,
                    error: e.clone(),
                },
            };
            inner.tokens.lock().unwrap().remove(&id);
            let _ = inner.events.send(event);

            // Cancelada enquanto esperava: a próxima escrita ainda não pode começar
            // antes da anterior terminar, então o elo só é liberado depois dela.
            match (waiting_prev, release) {
                (Some(prev), Some(done_tx)) => {
                    tokio::spawn(async move {
                        let _ = prev.await;
                        drop(done_tx);
                    });
                }
                (_, release) => drop(release),
            }
            result
        });
        (id, handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn writes_on_same_repo_run_in_order() {
        let q = JobQueue::new();
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for i in 0..5u64 {
            let log = log.clone();
            let (_, h) = q.submit("repo", JobKind::Write, "w", move |_| async move {
                tokio::time::sleep(Duration::from_millis(10 * (5 - i))).await;
                log.lock().unwrap().push(i);
                Ok(())
            });
            handles.push(h);
        }
        for h in handles {
            h.await.unwrap().unwrap();
        }
        assert_eq!(*log.lock().unwrap(), vec![0, 1, 2, 3, 4]);
    }

    #[tokio::test]
    async fn reads_do_not_wait_for_writes() {
        let q = JobQueue::new();
        let gate = CancellationToken::new();
        let g = gate.clone();
        let (_, write) = q.submit("repo", JobKind::Write, "slow", move |_| async move {
            g.cancelled().await;
            Ok(())
        });
        let (_, read) = q.submit("repo", JobKind::Read, "fast", |_| async { Ok(42) });
        let value = tokio::time::timeout(Duration::from_secs(1), read).await;
        assert_eq!(value.unwrap().unwrap().unwrap(), 42);
        gate.cancel();
        write.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn writes_on_different_repos_run_in_parallel() {
        let q = JobQueue::new();
        let gate = CancellationToken::new();
        let g = gate.clone();
        let (_, a) = q.submit("a", JobKind::Write, "a", move |_| async move {
            g.cancelled().await;
            Ok(())
        });
        let (_, b) = q.submit("b", JobKind::Write, "b", |_| async { Ok(()) });
        tokio::time::timeout(Duration::from_secs(1), b)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        gate.cancel();
        a.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn cancel_queued_job_never_starts() {
        let q = JobQueue::new();
        let mut rx = q.subscribe();
        let gate = CancellationToken::new();
        let g = gate.clone();
        let (_, first) = q.submit("repo", JobKind::Write, "1", move |_| async move {
            g.cancelled().await;
            Ok(())
        });
        let started = Arc::new(Mutex::new(false));
        let s = started.clone();
        let (second_id, second) = q.submit("repo", JobKind::Write, "2", move |_| async move {
            *s.lock().unwrap() = true;
            Ok(())
        });
        assert!(q.cancel(second_id));
        gate.cancel();
        first.await.unwrap().unwrap();
        let err = second.await.unwrap().unwrap_err();
        assert_eq!(err.code, crate::ErrorCode::Cancelled);
        assert!(!*started.lock().unwrap());

        let mut saw_cancelled = false;
        while let Ok(ev) = rx.try_recv() {
            if ev == (JobEvent::Cancelled { id: second_id }) {
                saw_cancelled = true;
            }
        }
        assert!(saw_cancelled);
    }

    #[tokio::test]
    async fn progress_and_failure_are_reported() {
        let q = JobQueue::new();
        let mut rx = q.subscribe();
        let (id, h) = q.submit("repo", JobKind::Read, "x", |ctx| async move {
            ctx.progress("metade", Some(150));
            Err::<(), _>(AppError::new(crate::ErrorCode::GitFailed, "falhou"))
        });
        assert!(h.await.unwrap().is_err());
        let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.contains(&JobEvent::Progress {
            id,
            message: "metade".into(),
            percent: Some(100)
        }));
        assert!(matches!(events.last(), Some(JobEvent::Failed { .. })));
    }

    #[tokio::test]
    async fn cancelled_middle_write_keeps_order() {
        let q = JobQueue::new();
        let gate = CancellationToken::new();
        let first_done = Arc::new(Mutex::new(false));
        let (g, fd) = (gate.clone(), first_done.clone());
        let (_, first) = q.submit("repo", JobKind::Write, "1", move |_| async move {
            g.cancelled().await;
            *fd.lock().unwrap() = true;
            Ok(())
        });
        let (second_id, second) = q.submit("repo", JobKind::Write, "2", |_| async { Ok(()) });
        let fd = first_done.clone();
        let (_, third) = q.submit("repo", JobKind::Write, "3", move |_| async move {
            Ok(*fd.lock().unwrap())
        });
        q.cancel(second_id);
        assert!(second.await.unwrap().is_err());
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(
            !third.is_finished(),
            "a 3ª escrita começou antes da 1ª terminar"
        );
        gate.cancel();
        first.await.unwrap().unwrap();
        assert!(
            third.await.unwrap().unwrap(),
            "a 3ª rodou sem ver a 1ª concluída"
        );
    }
}
