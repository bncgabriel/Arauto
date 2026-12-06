//! O próprio executável do Arauto faz o papel de ajudante de credencial do
//! git (`git credential-<x>`): `arauto --git-credential get` lê a pergunta no
//! stdin e responde com o token da conta conectada. Assim o token vai do cofre
//! direto para o git, sem passar por variável de ambiente nem arquivo.

use std::io::{BufRead, Write};

/// Valor de `credential.helper` que chama este executável.
pub fn helper_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.to_str()?;
    // O git roda o ajudante pelo shell; aspas simples protegem espaços.
    Some(format!(
        "!'{}' --git-credential",
        exe.replace('\'', r"'\''")
    ))
}

/// Pedido do git: pares `chave=valor` até uma linha vazia.
#[derive(Debug, Default, PartialEq, Eq)]
struct Request {
    protocol: String,
    host: String,
}

fn parse(input: impl BufRead) -> Request {
    let mut req = Request::default();
    for line in input.lines().map_while(Result::ok) {
        if line.is_empty() {
            break;
        }
        match line.split_once('=') {
            Some(("protocol", v)) => req.protocol = v.to_owned(),
            Some(("host", v)) => req.host = v.to_ascii_lowercase(),
            _ => {}
        }
    }
    req
}

/// Resposta para `get`: só HTTPS e só para host com conta conectada.
/// `None` deixa o git seguir para o próximo ajudante (ou falhar).
fn answer(
    req: &Request,
    lookup: impl Fn(&str) -> Option<crate::secrets::StoredAccount>,
) -> Option<String> {
    if req.protocol != "https" || req.host.is_empty() || req.host.contains(':') {
        return None;
    }
    let acc = lookup(&req.host)?;
    Some(format!("username={}\npassword={}\n", acc.login, acc.token))
}

/// Ponto de entrada do modo ajudante; devolve o código de saída.
pub fn run(action: Option<&str>) -> i32 {
    // `store` e `erase` são ignorados: quem guarda e apaga é o Arauto.
    if action != Some("get") {
        return 0;
    }
    let req = parse(std::io::stdin().lock());
    let reply = answer(&req, |host| crate::secrets::load(host).ok().flatten());
    if let Some(reply) = reply {
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(reply.as_bytes());
        let _ = out.flush();
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::StoredAccount;

    fn vault(host: &str) -> Option<StoredAccount> {
        (host == "github.com").then(|| StoredAccount {
            login: "octo".into(),
            token: "tok".into(),
        })
    }

    #[test]
    fn answers_only_https_for_connected_host() {
        let req = parse("protocol=https\nhost=GitHub.com\npath=x\n\nlixo=1\n".as_bytes());
        assert_eq!(req.host, "github.com");
        assert_eq!(
            answer(&req, vault).as_deref(),
            Some("username=octo\npassword=tok\n")
        );
        for input in [
            "protocol=http\nhost=github.com\n",
            "protocol=https\nhost=gitlab.com\n",
            "protocol=https\nhost=github.com:8443\n",
            "protocol=https\n",
        ] {
            assert_eq!(answer(&parse(input.as_bytes()), vault), None, "{input}");
        }
    }

    #[test]
    fn helper_command_quotes_path() {
        let cmd = helper_command().unwrap();
        assert!(cmd.starts_with("!'") && cmd.ends_with("' --git-credential"));
    }
}
