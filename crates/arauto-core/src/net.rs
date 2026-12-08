//! Proxy, tempo limite e certificados extras, valendo para o cliente HTTP do
//! app e para os comandos de rede do `git`. Fica num global porque o cliente
//! HTTP é criado em muitos lugares e a configuração muda em tempo de execução
//! (tela de configurações).

use std::path::PathBuf;
use std::sync::RwLock;

/// De onde vem o proxy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Proxy {
    /// Variáveis de ambiente e configuração do sistema/git (padrão).
    #[default]
    System,
    /// URL escolhida, com a lista de hosts que não passam por ela.
    Manual { url: String, no_proxy: String },
    /// Conexão direta, mesmo que o ambiente tenha proxy.
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetConfig {
    pub proxy: Proxy,
    pub timeout_secs: u64,
    /// Certificados extras em PEM, para o cliente HTTP.
    pub extra_certs_pem: Vec<Vec<u8>>,
    /// Arquivo com os certificados do sistema mais os extras, para o git
    /// (`http.sslCAInfo` substitui a lista do sistema, por isso os dois juntos).
    pub git_ca_bundle: Option<PathBuf>,
}

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            proxy: Proxy::System,
            timeout_secs: 30,
            extra_certs_pem: Vec::new(),
            git_ca_bundle: None,
        }
    }
}

static NET: RwLock<Option<NetConfig>> = RwLock::new(None);

/// Configuração de rede em uso.
pub fn net() -> NetConfig {
    NET.read()
        .map(|g| g.clone().unwrap_or_default())
        .unwrap_or_default()
}

pub fn set_net(config: NetConfig) {
    if let Ok(mut g) = NET.write() {
        *g = Some(config);
    }
}

/// Variáveis de proxy que o git e o curl leem do ambiente.
pub const PROXY_ENV: &[&str] = &[
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
];

impl NetConfig {
    /// Configurações `-c chave=valor` para os comandos de rede do git.
    pub fn git_overrides(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        match &self.proxy {
            Proxy::System => {}
            // As exceções vão por NO_PROXY (ver `git_env`), que o curl lê.
            Proxy::Manual { url, .. } => out.push(("http.proxy".into(), url.clone())),
            // Vazio desliga o proxy mesmo com variável de ambiente.
            Proxy::Off => out.push(("http.proxy".into(), String::new())),
        }
        if let Some(bundle) = &self.git_ca_bundle {
            out.push(("http.sslCAInfo".into(), bundle.display().to_string()));
        }
        // Conexão que não transfere nada por esse tempo é abandonada.
        out.push(("http.lowSpeedLimit".into(), "1".into()));
        out.push(("http.lowSpeedTime".into(), self.timeout_secs.to_string()));
        out
    }

    /// Variáveis de ambiente a acrescentar (`Some`) ou tirar (`None`) dos
    /// comandos de rede do git.
    pub fn git_env(&self) -> Vec<(&'static str, Option<String>)> {
        match &self.proxy {
            Proxy::System => Vec::new(),
            Proxy::Manual { no_proxy, .. } if !no_proxy.trim().is_empty() => vec![
                ("NO_PROXY", Some(no_proxy.clone())),
                ("no_proxy", Some(no_proxy.clone())),
            ],
            Proxy::Manual { .. } => Vec::new(),
            Proxy::Off => PROXY_ENV.iter().map(|k| (*k, None)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_settings_per_mode() {
        let mut c = NetConfig::default();
        assert_eq!(
            c.git_overrides(),
            vec![
                ("http.lowSpeedLimit".into(), "1".into()),
                ("http.lowSpeedTime".into(), "30".into())
            ]
        );
        assert!(c.git_env().is_empty());

        c.proxy = Proxy::Manual {
            url: "http://proxy:3128".into(),
            no_proxy: "localhost,.empresa.dev".into(),
        };
        c.git_ca_bundle = Some("/tmp/ca.pem".into());
        let o = c.git_overrides();
        assert!(o.contains(&("http.proxy".into(), "http://proxy:3128".into())));
        assert!(o.contains(&("http.sslCAInfo".into(), "/tmp/ca.pem".into())));
        assert!(
            c.git_env()
                .contains(&("NO_PROXY", Some("localhost,.empresa.dev".into())))
        );

        c.proxy = Proxy::Off;
        assert!(
            c.git_overrides()
                .contains(&("http.proxy".into(), String::new()))
        );
        assert!(c.git_env().contains(&("HTTPS_PROXY", None)));
    }

    #[test]
    fn global_starts_with_default() {
        assert_eq!(net().timeout_secs, 30);
    }
}
