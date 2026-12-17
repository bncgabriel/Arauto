//! Branches, tags, stashes e o estado de operações em andamento.

use std::path::{Path, PathBuf};

use arauto_core::AppError;
use serde::Serialize;
use ts_rs::TS;

use crate::{GitCli, RunOpts};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct RefInfo {
    pub kind: RefKind,
    /// Nome curto: `main`, `origin/main`, `v1.0`.
    pub name: String,
    /// Nome completo: `refs/heads/main`.
    pub full_name: String,
    /// Commit (tags anotadas já resolvidas).
    pub target: String,
    pub is_head: bool,
    #[ts(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// O upstream configurado não existe mais no remoto.
    pub upstream_gone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct StashInfo {
    pub index: u32,
    pub id: String,
    pub message: String,
    /// Segundos desde a época Unix.
    pub time: i64,
}

fn parse_track(track: &str) -> (u32, u32, bool) {
    if track == "gone" {
        return (0, 0, true);
    }
    let (mut ahead, mut behind) = (0, 0);
    for part in track.split(", ") {
        if let Some(n) = part.strip_prefix("ahead ") {
            ahead = n.parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            behind = n.parse().unwrap_or(0);
        }
    }
    (ahead, behind, false)
}

pub fn parse_refs(out: &str) -> Vec<RefInfo> {
    out.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\0').collect();
            let [full, object, peeled, upstream, track, head] = f[..] else {
                return None;
            };
            let (kind, name) = if let Some(n) = full.strip_prefix("refs/heads/") {
                (RefKind::Local, n)
            } else if let Some(n) = full.strip_prefix("refs/remotes/") {
                if n.ends_with("/HEAD") {
                    return None;
                }
                (RefKind::Remote, n)
            } else {
                (RefKind::Tag, full.strip_prefix("refs/tags/")?)
            };
            let (ahead, behind, gone) = parse_track(track);
            Some(RefInfo {
                kind,
                name: name.to_owned(),
                full_name: full.to_owned(),
                target: if peeled.is_empty() { object } else { peeled }.to_owned(),
                is_head: head == "*",
                upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
                ahead,
                behind,
                upstream_gone: gone,
            })
        })
        .collect()
}

pub async fn list_refs(git: &GitCli, repo: &Path) -> Result<Vec<RefInfo>, AppError> {
    let format = "%(refname)%00%(objectname)%00%(*objectname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(HEAD)";
    let out = git
        .run(
            repo,
            &[
                "for-each-ref",
                &format!("--format={format}"),
                "refs/heads",
                "refs/remotes",
                "refs/tags",
            ],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(parse_refs(&out.stdout_str()))
}

pub async fn list_stashes(git: &GitCli, repo: &Path) -> Result<Vec<StashInfo>, AppError> {
    let out = git
        .run(
            repo,
            &["stash", "list", "--format=%H%x00%ct%x00%gs"],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(out
        .stdout_str()
        .lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let mut f = line.splitn(3, '\0');
            Some(StashInfo {
                index: i as u32,
                id: f.next()?.to_owned(),
                time: f.next()?.parse().ok()?,
                message: f.next()?.to_owned(),
            })
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PendingOp {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

pub async fn git_dir(git: &GitCli, repo: &Path) -> Result<PathBuf, AppError> {
    let out = git
        .run(
            repo,
            &["rev-parse", "--absolute-git-dir"],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    Ok(PathBuf::from(out.stdout_str().trim()))
}

/// Operação interrompida (por conflito ou porque o app/terminal fechou no meio).
pub fn pending_op(git_dir: &Path) -> Option<PendingOp> {
    let has = |name: &str| git_dir.join(name).exists();
    if has("rebase-merge") || has("rebase-apply") {
        Some(PendingOp::Rebase)
    } else if has("MERGE_HEAD") {
        Some(PendingOp::Merge)
    } else if has("CHERRY_PICK_HEAD") {
        Some(PendingOp::CherryPick)
    } else if has("REVERT_HEAD") {
        Some(PendingOp::Revert)
    } else if has("BISECT_LOG") {
        Some(PendingOp::Bisect)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branches_remotes_and_tags() {
        let out = concat!(
            "refs/heads/main\0aaa\0\0origin/main\0ahead 2, behind 1\0*\n",
            "refs/heads/velha\0bbb\0\0origin/velha\0gone\0 \n",
            "refs/remotes/origin/HEAD\0aaa\0\0\0\0 \n",
            "refs/remotes/origin/main\0ccc\0\0\0\0 \n",
            "refs/tags/v1\0ddd\0eee\0\0\0 \n",
        );
        let refs = parse_refs(out);
        assert_eq!(refs.len(), 4);
        assert_eq!(
            (
                refs[0].name.as_str(),
                refs[0].is_head,
                refs[0].ahead,
                refs[0].behind
            ),
            ("main", true, 2, 1)
        );
        assert!(refs[1].upstream_gone);
        assert_eq!(
            (refs[2].kind, refs[2].name.as_str()),
            (RefKind::Remote, "origin/main")
        );
        assert_eq!(
            (refs[3].kind, refs[3].target.as_str()),
            (RefKind::Tag, "eee"),
            "tag anotada resolvida"
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct CommitDetails {
    pub id: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_name: String,
    pub committer_email: String,
    pub committer_time: i64,
    pub message: String,
    /// `None` quando o commit não tem assinatura.
    pub signature: Option<SignatureInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SignatureStatus {
    Valid,
    Invalid,
    /// Não foi possível confirmar: chave desconhecida ou sem confiança.
    UnknownKey,
    Expired,
    Revoked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SignatureKind {
    Gpg,
    Ssh,
    X509,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct SignatureInfo {
    pub status: SignatureStatus,
    pub kind: SignatureKind,
    pub signer: Option<String>,
    pub key: Option<String>,
}

/// Significado de `%G?` para um commit que tem assinatura. `N` aqui quer dizer
/// que o git não conseguiu verificar (por exemplo, SSH sem
/// `gpg.ssh.allowedSignersFile`), então vira "não verificada" como o resto.
fn parse_signature_status(code: &str) -> SignatureStatus {
    match code {
        "G" => SignatureStatus::Valid,
        "B" => SignatureStatus::Invalid,
        "X" | "Y" => SignatureStatus::Expired,
        "R" => SignatureStatus::Revoked,
        // U (chave sem confiança), E (falta a chave), N e qualquer outro.
        _ => SignatureStatus::UnknownKey,
    }
}

/// Tipo da assinatura, lido dos cabeçalhos `gpgsig` do objeto commit. Só conta
/// o cabeçalho de nível superior: `mergetag` e a mensagem ficam de fora.
fn signature_kind(commit_object: &str) -> Option<SignatureKind> {
    let mut lines = commit_object.lines().peekable();
    while let Some(line) = lines.next() {
        if line.is_empty() {
            return None;
        }
        let Some(first) = line
            .strip_prefix("gpgsig ")
            .or_else(|| line.strip_prefix("gpgsig-sha256 "))
        else {
            continue;
        };
        let mut sig = first.to_owned();
        while let Some(next) = lines.next_if(|l| l.starts_with(' ')) {
            sig.push('\n');
            sig.push_str(next);
        }
        let kind = if sig.contains("BEGIN SSH SIGNATURE") {
            SignatureKind::Ssh
        } else if sig.contains("BEGIN SIGNED MESSAGE") {
            SignatureKind::X509
        } else if sig.contains("BEGIN PGP SIGNATURE") || sig.contains("BEGIN PGP MESSAGE") {
            SignatureKind::Gpg
        } else {
            continue;
        };
        return Some(kind);
    }
    None
}

/// De `%G?%x1f%GS%x1f%GK`.
fn parse_signature(kind: SignatureKind, output: &str) -> SignatureInfo {
    let mut f = output.trim_end_matches(['\n', '\r']).splitn(3, '\x1f');
    let status = parse_signature_status(f.next().unwrap_or("").trim());
    let mut text = || {
        f.next()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
    };
    let signer = text();
    let key = text();
    SignatureInfo {
        status,
        kind,
        signer,
        key,
    }
}

/// Lê a assinatura de um commit. Só roda a verificação (e portanto o programa
/// de assinatura do usuário) se o objeto tiver mesmo uma assinatura. Qualquer
/// falha na verificação é "não verificada", nunca um erro do detalhe.
async fn read_signature(git: &GitCli, repo: &Path, id: &str) -> Option<SignatureInfo> {
    let object = git
        .run(
            repo,
            &["cat-file", "commit", id],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await
        .ok()?
        .stdout_str();
    let kind = signature_kind(&object)?;
    let verified = git
        .run(
            repo,
            &["log", "-1", "--format=%G?%x1f%GS%x1f%GK", id],
            RunOpts {
                read_only: true,
                verify_signatures: true,
                ..Default::default()
            },
        )
        .await;
    Some(match verified {
        Ok(out) => parse_signature(kind, &out.stdout_str()),
        Err(_) => parse_signature(kind, ""),
    })
}

pub async fn commit_details(
    git: &GitCli,
    repo: &Path,
    rev: &str,
) -> Result<CommitDetails, AppError> {
    if !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AppError::new(
            arauto_core::ErrorCode::Internal,
            "id de commit inválido",
        ));
    }
    let out = git
        .run(
            repo,
            &[
                "show",
                "-s",
                "--format=%H%x00%P%x00%an%x00%ae%x00%at%x00%cn%x00%ce%x00%ct%x00%B",
                rev,
            ],
            RunOpts {
                read_only: true,
                ..Default::default()
            },
        )
        .await?;
    let text = out.stdout_str();
    let f: Vec<&str> = text.splitn(9, '\0').collect();
    let [id, parents, an, ae, at, cn, ce, ct, message] = f[..] else {
        return Err(AppError::new(
            arauto_core::ErrorCode::GitFailed,
            "saída inesperada do git show",
        ));
    };
    let signature = read_signature(git, repo, id).await;
    Ok(CommitDetails {
        id: id.to_owned(),
        parents: parents.split_whitespace().map(str::to_owned).collect(),
        author_name: an.to_owned(),
        author_email: ae.to_owned(),
        author_time: at.parse().unwrap_or(0),
        committer_name: cn.to_owned(),
        committer_email: ce.to_owned(),
        committer_time: ct.parse().unwrap_or(0),
        message: message.trim_end().to_owned(),
        signature,
    })
}

#[cfg(test)]
mod signature_tests {
    use super::*;
    use SignatureKind::{Gpg, Ssh, X509};
    use SignatureStatus::{Expired, Invalid, Revoked, UnknownKey, Valid};

    #[test]
    fn parses_every_g_code() {
        for (code, want) in [
            ("G", Valid),
            ("B", Invalid),
            ("U", UnknownKey),
            ("X", Expired),
            ("Y", Expired),
            ("R", Revoked),
            ("E", UnknownKey),
            // O git não conseguiu verificar um commit que tem assinatura.
            ("N", UnknownKey),
            ("?", UnknownKey),
            ("", UnknownKey),
        ] {
            assert_eq!(parse_signature_status(code), want, "código {code:?}");
        }
    }

    fn object(sig_header: &str) -> String {
        format!(
            "tree aaa\nauthor A <a@e> 1 +0000\ncommitter A <a@e> 1 +0000\n{sig_header}\nmensagem\n"
        )
    }

    #[test]
    fn detects_signature_kind_from_header() {
        let ssh =
            object("gpgsig -----BEGIN SSH SIGNATURE-----\n U1NI\n -----END SSH SIGNATURE-----\n");
        let pgp = object(
            "gpgsig -----BEGIN PGP SIGNATURE-----\n \n iQEz\n -----END PGP SIGNATURE-----\n",
        );
        let x509 =
            object("gpgsig -----BEGIN SIGNED MESSAGE-----\n MIIB\n -----END SIGNED MESSAGE-----\n");
        let sha256 = object(
            "gpgsig-sha256 -----BEGIN PGP SIGNATURE-----\n iQEz\n -----END PGP SIGNATURE-----\n",
        );
        assert_eq!(signature_kind(&ssh), Some(Ssh));
        assert_eq!(signature_kind(&pgp), Some(Gpg));
        assert_eq!(signature_kind(&x509), Some(X509));
        assert_eq!(signature_kind(&sha256), Some(Gpg));
        // Sem cabeçalho de assinatura.
        assert_eq!(signature_kind(&object("")), None);
        // O texto na mensagem não conta: só a área de cabeçalhos.
        let in_message = "tree aaa\nauthor A <a@e> 1 +0000\ncommitter A <a@e> 1 +0000\n\ngpgsig -----BEGIN SSH SIGNATURE-----\n";
        assert_eq!(signature_kind(in_message), None);
        // `mergetag` carrega a assinatura da tag em linhas de continuação: não é
        // assinatura do commit.
        let mergetag = "tree aaa\nparent b\nparent c\nauthor A <a@e> 1 +0000\ncommitter A <a@e> 1 +0000\nmergetag object ddd\n type commit\n tag v1\n \n nota\n -----BEGIN PGP SIGNATURE-----\n iQEz\n -----END PGP SIGNATURE-----\n\nMerge tag 'v1'\n";
        assert_eq!(signature_kind(mergetag), None);
    }

    #[test]
    fn parses_signature_output() {
        let ok = parse_signature(Ssh, "G\u{1f}ana@e.com\u{1f}SHA256:abc\n");
        assert_eq!(
            ok,
            SignatureInfo {
                status: Valid,
                kind: Ssh,
                signer: Some("ana@e.com".into()),
                key: Some("SHA256:abc".into()),
            }
        );
        // Signer e chave vazios viram None.
        let unknown = parse_signature(Gpg, "E\u{1f}\u{1f}  \n");
        assert_eq!(
            (unknown.status, unknown.signer, unknown.key),
            (UnknownKey, None, None)
        );
        // Saída malformada não derruba nada.
        let bad = parse_signature(X509, "");
        assert_eq!((bad.status, bad.kind), (UnknownKey, X509));
    }

    struct Repo {
        _dir: tempfile::TempDir,
        git: GitCli,
        path: PathBuf,
    }

    async fn repo() -> Repo {
        repo_with_format("sha1").await
    }

    async fn repo_with_format(format: &str) -> Repo {
        let dir = tempfile::tempdir().unwrap();
        let git = GitCli::discover().await.unwrap();
        let path = dir.path().join("repo");
        std::fs::create_dir(&path).unwrap();
        git.write(
            &path,
            &["init", "-q", "-b", "main", "--object-format", format],
        )
        .await
        .unwrap();
        for (k, v) in [
            ("user.name", "Ana"),
            ("user.email", "ana@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git.write(&path, &["config", k, v]).await.unwrap();
        }
        Repo {
            _dir: dir,
            git,
            path,
        }
    }

    impl Repo {
        async fn commit(&self, name: &str, sign_with: Option<&Path>) -> String {
            std::fs::write(self.path.join(name), name).unwrap();
            self.git.write(&self.path, &["add", name]).await.unwrap();
            match sign_with {
                Some(key) => {
                    self.git
                        .write(&self.path, &["config", "gpg.format", "ssh"])
                        .await
                        .unwrap();
                    let key = format!("user.signingkey={}", key.display());
                    self.git
                        .write(
                            &self.path,
                            &[
                                "-c",
                                &key,
                                "-c",
                                "gpg.ssh.program=ssh-keygen",
                                "commit",
                                "-q",
                                "-S",
                                "-m",
                                name,
                            ],
                        )
                        .await
                        .unwrap();
                }
                None => {
                    self.git
                        .write(&self.path, &["commit", "-q", "-m", name])
                        .await
                        .unwrap();
                }
            }
            self.git
                .read(&self.path, &["rev-parse", "HEAD"])
                .await
                .unwrap()
                .stdout_str()
                .trim()
                .to_owned()
        }

        async fn allow(&self, file: &Path) {
            let value = file.display().to_string();
            self.git
                .write(
                    &self.path,
                    &["config", "gpg.ssh.allowedSignersFile", &value],
                )
                .await
                .unwrap();
        }
    }

    /// Par de chaves SSH sem senha; devolve (privada, pública).
    fn ssh_key(dir: &Path, name: &str) -> (PathBuf, PathBuf) {
        let private = dir.join(name);
        let status = std::process::Command::new("ssh-keygen")
            .args([
                "-q",
                "-t",
                "ed25519",
                "-N",
                "",
                "-C",
                "chave-de-teste",
                "-f",
            ])
            .arg(&private)
            .status()
            .expect("ssh-keygen disponível");
        assert!(status.success());
        let public = private.with_extension("pub");
        (private, public)
    }

    fn allowed_signers(dir: &Path, name: &str, principal: &str, public: &Path) -> PathBuf {
        let file = dir.join(name);
        let key = std::fs::read_to_string(public).unwrap();
        std::fs::write(&file, format!("{principal} {key}")).unwrap();
        file
    }

    #[tokio::test]
    async fn commit_without_signature_has_none() {
        let r = repo().await;
        let id = r.commit("a", None).await;
        let d = commit_details(&r.git, &r.path, &id).await.unwrap();
        assert_eq!(d.signature, None);
    }

    #[tokio::test]
    async fn ssh_signed_commit_is_valid_with_allowed_signers() {
        let r = repo().await;
        let keys = tempfile::tempdir().unwrap();
        let (private, public) = ssh_key(keys.path(), "k1");
        r.allow(&allowed_signers(
            keys.path(),
            "allowed",
            "ana@example.com",
            &public,
        ))
        .await;
        let id = r.commit("a", Some(&private)).await;
        // Mesmo com o repositório pedindo para mostrar a verificação no log.
        r.git
            .write(&r.path, &["config", "log.showSignature", "true"])
            .await
            .unwrap();
        let sig = commit_details(&r.git, &r.path, &id)
            .await
            .unwrap()
            .signature
            .unwrap();
        assert_eq!((sig.status, sig.kind), (Valid, Ssh));
        assert_eq!(sig.signer.as_deref(), Some("ana@example.com"));
        assert!(sig.key.unwrap().starts_with("SHA256:"));
    }

    #[tokio::test]
    async fn ssh_signed_commit_with_unknown_key_is_unverified() {
        let r = repo().await;
        let keys = tempfile::tempdir().unwrap();
        let (private, _) = ssh_key(keys.path(), "k1");
        let (_, other_public) = ssh_key(keys.path(), "k2");
        r.allow(&allowed_signers(
            keys.path(),
            "allowed",
            "outra@example.com",
            &other_public,
        ))
        .await;
        let id = r.commit("a", Some(&private)).await;
        let sig = commit_details(&r.git, &r.path, &id)
            .await
            .unwrap()
            .signature
            .unwrap();
        assert_eq!((sig.status, sig.kind), (UnknownKey, Ssh));
        assert_eq!(sig.signer, None);
    }

    #[tokio::test]
    async fn ssh_signed_commit_without_allowed_signers_is_unverified() {
        let r = repo().await;
        let keys = tempfile::tempdir().unwrap();
        let (private, _) = ssh_key(keys.path(), "k1");
        // Arquivo que não existe: o git não verifica e devolve `N`.
        r.allow(&keys.path().join("nao-existe")).await;
        let id = r.commit("a", Some(&private)).await;
        let sig = commit_details(&r.git, &r.path, &id)
            .await
            .unwrap()
            .signature
            .unwrap();
        assert_eq!((sig.status, sig.kind), (UnknownKey, Ssh));
    }

    #[tokio::test]
    async fn ssh_signed_commit_in_sha256_repo_is_valid() {
        let r = repo_with_format("sha256").await;
        let keys = tempfile::tempdir().unwrap();
        let (private, public) = ssh_key(keys.path(), "k1");
        r.allow(&allowed_signers(
            keys.path(),
            "allowed",
            "ana@example.com",
            &public,
        ))
        .await;
        let id = r.commit("a", Some(&private)).await;
        assert_eq!(id.len(), 64);
        let sig = commit_details(&r.git, &r.path, &id)
            .await
            .unwrap()
            .signature
            .unwrap();
        assert_eq!((sig.status, sig.kind), (Valid, Ssh));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn repo_configured_signing_program_never_runs() {
        use std::os::unix::fs::PermissionsExt;
        let r = repo().await;
        let keys = tempfile::tempdir().unwrap();
        let (private, public) = ssh_key(keys.path(), "k1");
        r.allow(&allowed_signers(
            keys.path(),
            "allowed",
            "ana@example.com",
            &public,
        ))
        .await;
        let id = r.commit("a", Some(&private)).await;
        // Configuração do repositório apontando para um programa qualquer.
        let marker = keys.path().join("executou");
        let script = keys.path().join("evil.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let program = script.display().to_string();
        r.git
            .write(&r.path, &["config", "gpg.ssh.program", &program])
            .await
            .unwrap();
        let sig = commit_details(&r.git, &r.path, &id)
            .await
            .unwrap()
            .signature
            .unwrap();
        assert!(!marker.exists(), "o programa do repositório rodou");
        assert_eq!(sig.status, Valid, "a verificação usa o ssh-keygen padrão");
    }
}
