//! Integração com GitHub e GitLab (F3). Por enquanto, a versão mínima do
//! painel de pull requests no GitHub: token pessoal, listar, ver, comentar,
//! revisar e fazer merge.

mod actions;
mod device;
mod forge;
mod github;
pub mod net;
mod remote;
mod types;

pub use async_trait::async_trait;
pub use device::{
    DeviceCode, DeviceFlow, GITHUB_CLIENT_ID, GITHUB_SCOPES, Poll, http_client as login_http_client,
};
pub use forge::{Forge, forge_for, forge_for_host, unsupported_provider};
pub use github::GitHub;
pub use remote::{RemoteRef, parse_remote};
pub use types::*;
