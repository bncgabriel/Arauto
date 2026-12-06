//! Login pelo navegador com o fluxo de dispositivo do OAuth (RFC 8628), como
//! no GitHub CLI: o app mostra um código, a pessoa confirma na página do
//! provedor e o app recebe o token. Não usa segredo de cliente.

use std::time::Duration;

use arauto_core::{AppError, ErrorCode};
use reqwest::header;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Identificador público do OAuth App "Arauto" no GitHub (Device Flow ligado,
/// sem segredo de cliente). Builds próprios podem usar o seu app com
/// `ARAUTO_GITHUB_CLIENT_ID` na compilação; vazio desliga o login pelo
/// navegador e só o token pessoal funciona.
pub const GITHUB_CLIENT_ID: &str = match option_env!("ARAUTO_GITHUB_CLIENT_ID") {
    Some(id) => id,
    None => "Ov23liSocRe8d8c1H4Nr",
};

/// Permissões pedidas: repositórios (clonar, push, PRs) e leitura das
/// organizações (repositórios e times delas).
pub const GITHUB_SCOPES: &str = "repo read:org";

/// Código para a pessoa digitar no navegador.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct DeviceCode {
    pub user_code: String,
    pub verification_uri: String,
    /// Segundos até o código expirar.
    pub expires_in: u32,
}

/// Fluxo em andamento; o `device_code` fica só no núcleo.
#[derive(Debug, Clone)]
pub struct DeviceFlow {
    pub code: DeviceCode,
    device_code: String,
    interval: u64,
    base: String,
    client_id: String,
}

#[derive(Deserialize)]
struct CodeResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u32,
    interval: Option<u64>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    error: Option<String>,
    interval: Option<u64>,
}

/// Resultado de uma consulta ao provedor.
#[derive(Debug, PartialEq, Eq)]
pub enum Poll {
    /// A pessoa ainda não confirmou; esperar `interval` segundos.
    Pending,
    Token(String),
}

impl DeviceFlow {
    /// Pede o código ao provedor. `base` é `https://github.com` (ou o servidor
    /// de teste).
    pub async fn start(
        http: &reqwest::Client,
        base: &str,
        client_id: &str,
        scopes: &str,
    ) -> Result<Self, AppError> {
        if client_id.is_empty() {
            return Err(AppError::new(
                ErrorCode::Forge,
                "Login pelo navegador ainda não configurado nesta versão",
            )
            .with_action("Use um token de acesso pessoal"));
        }
        let base = base.trim_end_matches('/').to_owned();
        let r: CodeResponse = http
            .post(format!("{base}/login/device/code"))
            .header(header::ACCEPT, "application/json")
            .form(&[("client_id", client_id), ("scope", scopes)])
            .send()
            .await
            .map_err(network)?
            .error_for_status()
            .map_err(|e| {
                AppError::new(
                    ErrorCode::Forge,
                    format!("O GitHub recusou o pedido de login: {}", e.without_url()),
                )
            })?
            .json()
            .await
            .map_err(network)?;
        Ok(Self {
            code: DeviceCode {
                user_code: r.user_code,
                verification_uri: r.verification_uri,
                expires_in: r.expires_in,
            },
            device_code: r.device_code,
            interval: r.interval.unwrap_or(5).max(1),
            base,
            client_id: client_id.to_owned(),
        })
    }

    /// Intervalo atual entre consultas.
    pub fn interval(&self) -> Duration {
        Duration::from_secs(self.interval)
    }

    /// Uma consulta: token, ainda esperando ou erro (negado, expirado).
    pub async fn poll(&mut self, http: &reqwest::Client) -> Result<Poll, AppError> {
        let r: TokenResponse = http
            .post(format!("{}/login/oauth/access_token", self.base))
            .header(header::ACCEPT, "application/json")
            .form(&[
                ("client_id", self.client_id.as_str()),
                ("device_code", self.device_code.as_str()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])
            .send()
            .await
            .map_err(network)?
            .json()
            .await
            .map_err(network)?;
        if let Some(token) = r.access_token.filter(|t| !t.is_empty()) {
            return Ok(Poll::Token(token));
        }
        match r.error.as_deref() {
            Some("authorization_pending") => Ok(Poll::Pending),
            Some("slow_down") => {
                // O provedor pede para espaçar: usa o novo intervalo ou soma 5 s.
                self.interval = r.interval.unwrap_or(self.interval + 5);
                Ok(Poll::Pending)
            }
            Some("expired_token") => Err(AppError::new(ErrorCode::Auth, "O código expirou")
                .with_action("Comece o login de novo")),
            Some("access_denied") => Err(AppError::new(
                ErrorCode::Auth,
                "O acesso foi negado na página do GitHub",
            )),
            Some(other) => Err(AppError::new(
                ErrorCode::Forge,
                format!("O GitHub recusou o login: {other}"),
            )),
            None => Err(AppError::new(
                ErrorCode::Forge,
                "Resposta inesperada do GitHub no login",
            )),
        }
    }
}

/// Cliente HTTP para o login.
pub fn http_client() -> Result<reqwest::Client, AppError> {
    reqwest::Client::builder()
        .user_agent(concat!("Arauto/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| AppError::new(ErrorCode::Network, format!("Cliente HTTP: {e}")))
}

fn network(e: reqwest::Error) -> AppError {
    AppError::new(
        ErrorCode::Network,
        format!("Não foi possível falar com o GitHub: {}", e.without_url()),
    )
    .with_action("Verifique a conexão e o proxy e tente de novo")
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn server_with_code() -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/login/device/code"))
            .and(body_string_contains("client_id=abc"))
            .and(body_string_contains("scope=repo+read%3Aorg"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "device_code": "dev123", "user_code": "WDJB-MJHT",
                "verification_uri": "https://github.com/login/device",
                "expires_in": 899, "interval": 5
            })))
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn without_client_id_points_to_token() {
        let http = http_client().unwrap();
        let err = DeviceFlow::start(&http, "http://x", "", GITHUB_SCOPES)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Forge);
    }

    #[tokio::test]
    async fn start_then_pending_slow_down_and_token() {
        let server = server_with_code().await;
        let http = http_client().unwrap();
        let mut flow = DeviceFlow::start(&http, &server.uri(), "abc", GITHUB_SCOPES)
            .await
            .unwrap();
        assert_eq!(flow.code.user_code, "WDJB-MJHT");
        assert_eq!(flow.interval(), Duration::from_secs(5));

        let token_path = || {
            Mock::given(method("POST"))
                .and(path("/login/oauth/access_token"))
                .and(body_string_contains("device_code=dev123"))
        };
        token_path()
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"error": "authorization_pending"})),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;
        assert_eq!(flow.poll(&http).await.unwrap(), Poll::Pending);

        token_path()
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"error": "slow_down", "interval": 10})),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;
        assert_eq!(flow.poll(&http).await.unwrap(), Poll::Pending);
        assert_eq!(flow.interval(), Duration::from_secs(10));

        token_path()
            .respond_with(ResponseTemplate::new(200).set_body_json(
                serde_json::json!({"access_token": "gho_x", "token_type": "bearer"}),
            ))
            .mount(&server)
            .await;
        assert_eq!(flow.poll(&http).await.unwrap(), Poll::Token("gho_x".into()));
    }

    #[tokio::test]
    async fn denied_and_expired_are_errors() {
        let server = server_with_code().await;
        let http = http_client().unwrap();
        let mut flow = DeviceFlow::start(&http, &server.uri(), "abc", GITHUB_SCOPES)
            .await
            .unwrap();
        Mock::given(path("/login/oauth/access_token"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"error": "access_denied"})),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;
        assert_eq!(flow.poll(&http).await.unwrap_err().code, ErrorCode::Auth);
        Mock::given(path("/login/oauth/access_token"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({"error": "expired_token"})),
            )
            .mount(&server)
            .await;
        assert_eq!(flow.poll(&http).await.unwrap_err().code, ErrorCode::Auth);
    }
}
