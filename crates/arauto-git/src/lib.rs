//! Acesso ao Git. Leitura via gitoxide (a partir da F1); escrita sempre pelo
//! `git` do sistema, para que hooks, credenciais, LFS, SSH e assinatura se
//! comportem como no terminal.

pub mod cli;
pub mod read;
pub mod version;

pub use cli::{GitCli, GitOutput};
pub use read::{History, RefTip, open_repo};
pub use version::{GitVersion, MIN_GIT_VERSION};
