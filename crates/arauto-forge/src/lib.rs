//! Integração com GitHub e GitLab (F3). Por enquanto, a versão mínima do
//! painel de pull requests no GitHub: token pessoal, listar, ver, comentar,
//! revisar e fazer merge.

mod actions;
mod detect;
mod device;
mod forge;
mod github;
mod http_cache;
pub mod net;
mod pr_heads;
mod remote;
mod types;

pub use async_trait::async_trait;
pub use detect::{
    Detector, Instance, InstanceKind, Version, api_base_for_host, capabilities_for, guess_kind,
};
pub use device::{
    DeviceCode, DeviceFlow, GITHUB_CLIENT_ID, GITHUB_SCOPES, Poll, http_client as login_http_client,
};
pub use forge::{
    Forge, forge_for, forge_for_account, forge_for_host, forge_for_host_account,
    unsupported_provider,
};
pub use github::GitHub;
pub use http_cache::{
    HttpCache, RateLimit, RateLimitSink, RetryPolicy, account_id, clear_account, install,
};
pub use remote::{InstanceHost, RemoteRef, parse_instance_input, parse_remote};
pub use types::*;
