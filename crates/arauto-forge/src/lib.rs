//! Integração com GitHub e GitLab (F3). Por enquanto, a versão mínima do
//! painel de pull requests no GitHub: token pessoal, listar, ver, comentar,
//! revisar e fazer merge.

mod github;
mod remote;
mod types;

pub use github::GitHub;
pub use remote::{RemoteRef, parse_remote};
pub use types::*;
