//! Tipos de domínio compartilhados por todos os crates do Arauto: o erro
//! serializável que chega à interface e a fila de operações.

pub mod error;
pub mod jobs;
pub mod net;

pub use error::{AppError, ErrorCode};
pub use jobs::{JobContext, JobEvent, JobId, JobKind, JobQueue};
