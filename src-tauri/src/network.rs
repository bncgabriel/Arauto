//! Comandos da seção "Rede e certificados": proxy, tempo limite, certificados
//! extras e teste de conexão. Os certificados ficam copiados na pasta de dados
//! do app; o resto vem da interface ao iniciar e a cada mudança.

use std::path::{Path, PathBuf};

use arauto_core::net::{NetConfig, PROXY_ENV, Proxy, net, set_net};
use arauto_core::{AppError, ErrorCode};
use arauto_forge::net::{NetProbe, probe};
use base64::Engine;
use serde::Serialize;
use tauri::{AppHandle, Manager};
use ts_rs::TS;

type Result<T> = std::result::Result<T, AppError>;

/// Onde costuma estar a lista de certificados do sistema.
const SYSTEM_BUNDLES: &[&str] = &[
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/ca-bundle.pem",
    "/etc/ssl/cert.pem",
];

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CertFile {
    pub name: String,
    /// Quantos certificados há no arquivo.
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct NetInfo {
    /// Proxy das variáveis de ambiente, para "Usar o do sistema".
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_proxy: Option<String>,
    /// Certificados confiáveis do sistema (0 se a lista não foi achada).
    pub system_certs: u32,
    pub custom: Vec<CertFile>,
    /// Os certificados extras valem também para o git (Linux e macOS).
    pub git_uses_custom: bool,
}

fn invalid(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::Internal, msg)
}

fn certs_dir(app: &AppHandle) -> Result<PathBuf> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| invalid(format!("pasta de dados: {e}")))?
        .join("certs");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn system_bundle() -> Option<PathBuf> {
    SYSTEM_BUNDLES
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

fn count_pem(bytes: &[u8]) -> u32 {
    String::from_utf8_lossy(bytes)
        .matches("-----BEGIN CERTIFICATE-----")
        .count() as u32
}

/// PEM do arquivo escolhido; DER (binário) é convertido. Recusa o que não
/// tiver certificado válido.
fn to_pem(bytes: &[u8]) -> Result<Vec<u8>> {
    let pem = if count_pem(bytes) > 0 {
        bytes.to_vec()
    } else {
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        let mut out = String::from("-----BEGIN CERTIFICATE-----\n");
        for chunk in b64.as_bytes().chunks(64) {
            out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
            out.push('\n');
        }
        out.push_str("-----END CERTIFICATE-----\n");
        out.into_bytes()
    };
    match reqwest_certs(&pem) {
        Ok(0) | Err(_) => Err(invalid(
            "O arquivo não tem um certificado válido (.pem ou .crt, em PEM ou DER)",
        )),
        Ok(_) => Ok(pem),
    }
}

/// Quantos certificados o cliente HTTP aceita do PEM.
fn reqwest_certs(pem: &[u8]) -> std::result::Result<usize, ()> {
    arauto_forge::net::count_certs(pem).map_err(drop)
}

fn custom_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, Vec<u8>)> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "pem"))
        .filter_map(|e| {
            let bytes = std::fs::read(e.path()).ok()?;
            Some((e.file_name().to_string_lossy().into_owned(), bytes))
        })
        .collect();
    out.sort();
    out
}

/// Recalcula os certificados extras (e o arquivo combinado para o git) e
/// aplica junto com o proxy dado.
fn apply(app: &AppHandle, proxy: Proxy, timeout_secs: u64) -> Result<NetInfo> {
    let dir = certs_dir(app)?;
    let files = custom_files(&dir);
    let system = system_bundle();
    let system_pem = system.as_ref().and_then(|p| std::fs::read(p).ok());

    let bundle = dir.join("..").join("git-ca-bundle.pem");
    let git_ca_bundle = match (&system_pem, files.is_empty()) {
        (Some(sys), false) => {
            let mut all = sys.clone();
            for (_, pem) in &files {
                all.push(b'\n');
                all.extend_from_slice(pem);
            }
            std::fs::write(&bundle, all)?;
            Some(bundle)
        }
        _ => {
            let _ = std::fs::remove_file(&bundle);
            None
        }
    };
    set_net(NetConfig {
        proxy,
        timeout_secs: timeout_secs.clamp(5, 300),
        extra_certs_pem: files.iter().map(|(_, pem)| pem.clone()).collect(),
        git_ca_bundle: git_ca_bundle.clone(),
    });
    Ok(NetInfo {
        system_proxy: PROXY_ENV
            .iter()
            .rev()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty())),
        system_certs: system_pem.as_deref().map_or(0, count_pem),
        custom: files
            .iter()
            .map(|(name, pem)| CertFile {
                name: name.clone(),
                count: count_pem(pem),
            })
            .collect(),
        git_uses_custom: git_ca_bundle.is_some(),
    })
}

fn parse_proxy(mode: &str, url: Option<String>, no_proxy: Option<String>) -> Result<Proxy> {
    Ok(match mode {
        "system" => Proxy::System,
        "off" => Proxy::Off,
        "manual" => {
            let url = url.unwrap_or_default().trim().to_owned();
            let ok_scheme = ["http://", "https://", "socks5://", "socks5h://"]
                .iter()
                .any(|s| url.starts_with(s));
            if !ok_scheme || url.contains(char::is_whitespace) || url.len() < 10 {
                return Err(invalid(
                    "Endereço do proxy inválido (ex.: http://proxy.empresa.dev:3128)",
                ));
            }
            let no_proxy = no_proxy.unwrap_or_default();
            if no_proxy.contains(['\n', '\0']) {
                return Err(invalid("Lista de exceções inválida"));
            }
            Proxy::Manual { url, no_proxy }
        }
        _ => return Err(invalid("modo de proxy desconhecido")),
    })
}

#[tauri::command]
pub fn network_configure(
    app: AppHandle,
    mode: String,
    url: Option<String>,
    no_proxy: Option<String>,
    timeout_secs: u64,
) -> Result<NetInfo> {
    let proxy = parse_proxy(&mode, url, no_proxy)?;
    apply(&app, proxy, timeout_secs)
}

#[tauri::command]
pub fn cert_add(app: AppHandle, path: String) -> Result<NetInfo> {
    let src = PathBuf::from(&path);
    let meta = std::fs::metadata(&src)?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return Err(invalid("Escolha um arquivo de certificado (.pem ou .crt)"));
    }
    let pem = to_pem(&std::fs::read(&src)?)?;
    let stem: String = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let stem = if stem.is_empty() {
        "certificado".to_owned()
    } else {
        stem
    };
    std::fs::write(certs_dir(&app)?.join(format!("{stem}.pem")), pem)?;
    let cfg = net();
    apply(&app, cfg.proxy, cfg.timeout_secs)
}

#[tauri::command]
pub fn cert_remove(app: AppHandle, name: String) -> Result<NetInfo> {
    let dir = certs_dir(&app)?;
    let target = dir.join(&name);
    // Só arquivos da própria pasta, pelo nome que a lista mostrou.
    if name.contains(['/', '\\']) || name.starts_with('.') || !name.ends_with(".pem") {
        return Err(invalid("nome de certificado inválido"));
    }
    if target.is_file() {
        std::fs::remove_file(target)?;
    }
    let cfg = net();
    apply(&app, cfg.proxy, cfg.timeout_secs)
}

#[tauri::command]
pub async fn network_test(hosts: Vec<String>) -> Vec<NetProbe> {
    let mut set = tokio::task::JoinSet::new();
    for (i, h) in hosts.into_iter().take(10).enumerate() {
        set.spawn(async move { (i, probe(h.trim()).await) });
    }
    let mut out: Vec<(usize, NetProbe)> = set.join_all().await;
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_modes() {
        assert_eq!(parse_proxy("system", None, None).unwrap(), Proxy::System);
        assert_eq!(parse_proxy("off", None, None).unwrap(), Proxy::Off);
        assert!(parse_proxy("manual", Some("proxy:3128".into()), None).is_err());
        assert!(parse_proxy("manual", Some("http://a b:1".into()), None).is_err());
        assert_eq!(
            parse_proxy(
                "manual",
                Some(" http://proxy:3128 ".into()),
                Some("localhost".into())
            )
            .unwrap(),
            Proxy::Manual {
                url: "http://proxy:3128".into(),
                no_proxy: "localhost".into()
            }
        );
        assert!(parse_proxy("x", None, None).is_err());
    }

    #[test]
    fn rejects_files_without_certificates() {
        assert!(to_pem(b"isto nao e certificado").is_err());
        assert!(to_pem(b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n").is_err());
    }

    #[test]
    fn accepts_pem_and_der() {
        // Usa um certificado real da lista do sistema, quando houver.
        let Some(bundle) = system_bundle().and_then(|p| std::fs::read_to_string(p).ok()) else {
            return;
        };
        let end = "-----END CERTIFICATE-----";
        let Some(stop) = bundle.find(end) else { return };
        let start = bundle.find("-----BEGIN CERTIFICATE-----").unwrap();
        let pem = &bundle[start..stop + end.len()];
        assert_eq!(count_pem(&to_pem(pem.as_bytes()).unwrap()), 1);

        let b64: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
        let der = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        let converted = to_pem(&der).unwrap();
        assert_eq!(count_pem(&converted), 1);
    }
}
