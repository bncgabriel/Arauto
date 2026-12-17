//! Cliente HTTP com o proxy, o tempo limite e os certificados das
//! configurações (`arauto_core::net`), e o teste de conexão.

use std::time::{Duration, Instant};

use arauto_core::net::{Proxy, net};
use arauto_core::{AppError, ErrorCode};
use serde::Serialize;
use ts_rs::TS;

fn client_error(e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::Network, format!("Cliente HTTP: {e}"))
}

/// Cliente HTTP do app, com a configuração de rede em uso.
pub fn http_client() -> Result<reqwest::Client, AppError> {
    let cfg = net();
    let mut b = reqwest::Client::builder()
        .user_agent(concat!("Arauto/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(cfg.timeout_secs.min(10)))
        .timeout(Duration::from_secs(cfg.timeout_secs));
    match &cfg.proxy {
        Proxy::System => {}
        Proxy::Manual { url, no_proxy } => {
            let proxy = reqwest::Proxy::all(url)
                .map_err(client_error)?
                .no_proxy(reqwest::NoProxy::from_string(no_proxy));
            b = b.proxy(proxy);
        }
        Proxy::Off => b = b.no_proxy(),
    }
    for pem in &cfg.extra_certs_pem {
        for cert in reqwest::Certificate::from_pem_bundle(pem).map_err(client_error)? {
            b = b.add_root_certificate(cert);
        }
    }
    b.build().map_err(client_error)
}

/// Resultado do teste de conexão com um host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct NetProbe {
    pub host: String,
    pub ok: bool,
    #[ts(type = "number")]
    pub ms: u64,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Nome de host aceitável no teste (sem esquema, caminho ou espaço).
pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split(':').next().is_some_and(|h| {
            !h.is_empty()
                && h.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        })
        && host.matches(':').count() <= 1
        && host
            .split_once(':')
            .is_none_or(|(_, p)| p.parse::<u16>().is_ok())
}

/// Abre `https://<host>/` e mede o tempo até a resposta (qualquer status HTTP
/// conta como conexão funcionando).
pub async fn probe(host: &str) -> NetProbe {
    let start = Instant::now();
    let result = if valid_host(host) {
        match http_client() {
            Ok(c) => c
                .head(format!("https://{host}/"))
                .send()
                .await
                .map(drop)
                .map_err(|e| describe(&e)),
            Err(e) => Err(e.message),
        }
    } else {
        Err("endereço inválido".to_owned())
    };
    NetProbe {
        host: host.to_owned(),
        ok: result.is_ok(),
        ms: start.elapsed().as_millis() as u64,
        error: result.err(),
    }
}

pub(crate) fn describe(e: &reqwest::Error) -> String {
    use std::error::Error;
    // A causa mais interna costuma ser a mais útil (certificado, DNS…).
    let mut cause: &dyn Error = e;
    while let Some(next) = cause.source() {
        cause = next;
    }
    if e.is_timeout() {
        "tempo esgotado".to_owned()
    } else {
        cause.to_string()
    }
}

/// Quantos certificados válidos há no PEM. Montar um cliente com eles faz o
/// TLS analisar cada um; conteúdo que só parece PEM é recusado.
pub fn count_certs(pem: &[u8]) -> Result<usize, AppError> {
    let certs = reqwest::Certificate::from_pem_bundle(pem).map_err(client_error)?;
    let n = certs.len();
    let mut b = reqwest::Client::builder();
    for c in certs {
        b = b.add_root_certificate(c);
    }
    b.build().map_err(client_error)?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_validation() {
        assert!(valid_host("github.com"));
        assert!(valid_host("git.empresa.dev:8443"));
        assert!(!valid_host("https://github.com"));
        assert!(!valid_host("a b"));
        assert!(!valid_host("host:99999"));
        assert!(!valid_host("host/caminho"));
        assert!(!valid_host(""));
    }

    #[tokio::test]
    async fn probe_reports_bad_host_without_network() {
        let p = probe("não válido").await;
        assert!(!p.ok);
        assert_eq!(p.error.as_deref(), Some("endereço inválido"));
    }
}
