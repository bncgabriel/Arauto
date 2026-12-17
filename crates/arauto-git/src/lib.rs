//! Acesso ao Git. Leitura via gitoxide (a partir da F1); escrita sempre pelo
//! `git` do sistema, para que hooks, credenciais, LFS, SSH e assinatura se
//! comportem como no terminal.

pub mod cli;
pub mod config;
pub mod diff;
pub mod history;
pub mod lfs;
pub mod ops;
pub mod purge;
pub mod purge_filter;
pub mod read;
pub mod refs;
pub mod status;
pub mod submodule;
pub mod undo;
pub mod version;
pub mod worktree;
pub mod worktree_file;

pub use cli::{Askpass, AskpassRuns, GitCli, GitOutput, RunOpts};
pub use read::{History, RefTip, open_repo};
pub use version::{GitVersion, MIN_GIT_VERSION};
