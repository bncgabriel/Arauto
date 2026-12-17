//! Filtro do fluxo do `git fast-export`: tira de cada commit as mudanças dos
//! caminhos pedidos e conta o que mudou. Tudo o mais passa byte a byte.
//!
//! O fluxo vem de `fast-export --no-data --show-original-ids --use-done-feature`:
//! as linhas `M` citam o SHA do blob, então nenhum conteúdo de arquivo passa
//! por aqui, e o texto das mensagens (`data <n>`) é pulado por contagem de bytes.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{BufRead, Read, Write};

use arauto_core::{AppError, ErrorCode};

/// Caminhos (bytes crus, sem aspas) a remover.
#[derive(Debug, Clone, Default)]
pub struct PathSet(HashSet<Vec<u8>>);

impl PathSet {
    pub fn new<I, S>(paths: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<[u8]>,
    {
        Self(paths.into_iter().map(|p| p.as_ref().to_vec()).collect())
    }

    pub fn contains(&self, path: &[u8]) -> bool {
        self.0.contains(path)
    }
}

/// O que o filtro viu.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FilterReport {
    /// Commits no fluxo.
    pub commits: u32,
    /// Linhas `M`/`D`/`R`/`C` retiradas.
    pub removed: u32,
    /// SHAs originais dos commits que mudam: os que tinham o caminho, os
    /// assinados e todos os que descendem de algum deles.
    pub changed_oids: HashSet<String>,
    /// Refs completas (`refs/heads/x`) cuja ponta mudou.
    pub changed_refs: BTreeSet<String>,
}

/// Desfaz as escapes em C que o git usa nos caminhos (`caf\303\251`); recebe
/// o texto entre as aspas.
pub fn unquote_c(inner: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(inner.len());
    let mut it = inner.iter().copied().peekable();
    while let Some(b) = it.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        let e = it.next()?;
        out.push(match e {
            b'a' => 7,
            b'b' => 8,
            b'f' => 12,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'v' => 11,
            b'\\' | b'"' => e,
            b'0'..=b'3' => {
                let mut v = u32::from(e - b'0');
                for _ in 0..2 {
                    let d = it.next().filter(|d| (b'0'..=b'7').contains(d))?;
                    v = v * 8 + u32::from(d - b'0');
                }
                u8::try_from(v).ok()?
            }
            _ => return None,
        });
    }
    Some(out)
}

/// Caminho de uma linha do fluxo: entre aspas em C ou cru.
fn parse_path(raw: &[u8]) -> Vec<u8> {
    if raw.len() >= 2 && raw[0] == b'"' && raw[raw.len() - 1] == b'"' {
        unquote_c(&raw[1..raw.len() - 1]).unwrap_or_else(|| raw.to_vec())
    } else {
        raw.to_vec()
    }
}

/// Separa `src dst` de uma linha `R`/`C`: a origem tem aspas ou vai até o
/// primeiro espaço. Devolve os trechos crus.
fn split_two(rest: &[u8]) -> Option<(&[u8], &[u8])> {
    if rest.first() == Some(&b'"') {
        let mut i = 1;
        while i < rest.len() {
            match rest[i] {
                b'\\' => i += 2,
                b'"' => {
                    return (rest.get(i + 1) == Some(&b' ')).then(|| (&rest[..=i], &rest[i + 2..]));
                }
                _ => i += 1,
            }
        }
        None
    } else {
        let sp = rest.iter().position(|b| *b == b' ')?;
        Some((&rest[..sp], &rest[sp + 1..]))
    }
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::GitFailed, msg)
}

enum Cur {
    None,
    Commit {
        r: String,
        mark: Option<u32>,
        oid: Option<String>,
        parent_changed: bool,
        dropped: bool,
    },
    Tag {
        name: String,
        from: Option<u32>,
    },
    Reset {
        r: String,
    },
}

const TOP_LEVEL: [&[u8]; 12] = [
    b"commit ",
    b"tag ",
    b"reset ",
    b"blob",
    b"done",
    b"progress ",
    b"feature ",
    b"checkpoint",
    b"option ",
    b"alias",
    b"get-mark ",
    b"cat-blob ",
];

fn mark_of(rest: &[u8]) -> Option<u32> {
    std::str::from_utf8(rest.strip_prefix(b":")?)
        .ok()?
        .trim()
        .parse()
        .ok()
}

struct State<'a> {
    paths: &'a PathSet,
    signed: &'a HashSet<String>,
    report: FilterReport,
    changed_marks: HashSet<u32>,
    tips: BTreeMap<String, u32>,
    cur: Cur,
}

impl State<'_> {
    fn flush(&mut self) {
        match std::mem::replace(&mut self.cur, Cur::None) {
            Cur::Commit {
                r,
                mark,
                oid,
                parent_changed,
                dropped,
            } => {
                self.report.commits += 1;
                let changed = dropped
                    || parent_changed
                    || oid.as_ref().is_some_and(|o| self.signed.contains(o));
                if changed {
                    if let Some(m) = mark {
                        self.changed_marks.insert(m);
                    }
                    if let Some(o) = oid {
                        self.report.changed_oids.insert(o);
                    }
                }
                if let Some(m) = mark {
                    self.tips.insert(r, m);
                }
            }
            Cur::Tag { name, from } => {
                if from.is_some_and(|m| self.changed_marks.contains(&m)) {
                    self.report.changed_refs.insert(format!("refs/tags/{name}"));
                }
            }
            Cur::Reset { .. } | Cur::None => {}
        }
    }
}

/// Passa o fluxo de `input` para `output` sem as mudanças de `paths`.
/// `signed`: SHAs originais de commits assinados (a assinatura é descartada
/// na reescrita, então eles mudam mesmo sem tocar o caminho). `stop` é
/// consultado a cada comando para cancelar.
pub fn filter_stream(
    mut input: impl BufRead,
    mut output: impl Write,
    paths: &PathSet,
    signed: &HashSet<String>,
    stop: &dyn Fn() -> bool,
) -> Result<FilterReport, AppError> {
    let mut st = State {
        paths,
        signed,
        report: FilterReport::default(),
        changed_marks: HashSet::new(),
        tips: BTreeMap::new(),
        cur: Cur::None,
    };
    let (mut feature_done, mut done) = (false, false);
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        let body = line.strip_suffix(b"\n").unwrap_or(&line);
        if TOP_LEVEL.iter().any(|k| body.starts_with(k)) {
            st.flush();
            if stop() {
                return Err(AppError::cancelled());
            }
            let text = |prefix: &[u8]| String::from_utf8_lossy(&body[prefix.len()..]).into_owned();
            if body.starts_with(b"commit ") {
                st.cur = Cur::Commit {
                    r: text(b"commit "),
                    mark: None,
                    oid: None,
                    parent_changed: false,
                    dropped: false,
                };
            } else if body.starts_with(b"tag ") {
                st.cur = Cur::Tag {
                    name: text(b"tag "),
                    from: None,
                };
            } else if body.starts_with(b"reset ") {
                let r = text(b"reset ");
                st.tips.remove(&r);
                st.cur = Cur::Reset { r };
            } else if body == b"feature done" {
                feature_done = true;
            } else if body == b"done" {
                done = true;
            }
            output.write_all(&line)?;
            if done {
                break;
            }
            continue;
        }

        if body.starts_with(b"data ") {
            let n = body[5..]
                .iter()
                .all(u8::is_ascii_digit)
                .then(|| std::str::from_utf8(&body[5..]).ok()?.parse::<u64>().ok())
                .flatten()
                .ok_or_else(|| bad("fluxo do git com `data` que o Arauto não entende"))?;
            output.write_all(&line)?;
            let copied = std::io::copy(&mut (&mut input).take(n), &mut output)?;
            if copied != n {
                return Err(bad("fluxo do git incompleto (mensagem cortada)"));
            }
            continue;
        }

        let mut keep = true;
        match &mut st.cur {
            Cur::Commit {
                mark,
                oid,
                parent_changed,
                dropped,
                ..
            } => {
                if let Some(rest) = body.strip_prefix(b"mark ") {
                    *mark = mark_of(rest);
                } else if let Some(rest) = body.strip_prefix(b"original-oid ") {
                    *oid = Some(String::from_utf8_lossy(rest).into_owned());
                } else if let Some(rest) = body
                    .strip_prefix(b"from ")
                    .or_else(|| body.strip_prefix(b"merge "))
                {
                    if mark_of(rest).is_some_and(|m| st.changed_marks.contains(&m)) {
                        *parent_changed = true;
                    }
                } else if let Some(rest) = body.strip_prefix(b"M ") {
                    // M <modo> <dataref> <caminho>
                    let mut parts = rest.splitn(3, |b| *b == b' ');
                    if let (Some(_), Some(_), Some(path)) =
                        (parts.next(), parts.next(), parts.next())
                        && st.paths.contains(&parse_path(path))
                    {
                        keep = false;
                    }
                } else if let Some(rest) = body.strip_prefix(b"D ") {
                    keep = !st.paths.contains(&parse_path(rest));
                } else if let Some(rest) = body
                    .strip_prefix(b"R ")
                    .or_else(|| body.strip_prefix(b"C "))
                {
                    if let Some((src, dst)) = split_two(rest) {
                        let (src_hit, dst_hit) = (
                            st.paths.contains(&parse_path(src)),
                            st.paths.contains(&parse_path(dst)),
                        );
                        if src_hit || dst_hit {
                            keep = false;
                            if body.starts_with(b"R ") && dst_hit && !src_hit {
                                // O destino some, mas a origem também deixou de existir.
                                output.write_all(b"D ")?;
                                output.write_all(src)?;
                                output.write_all(b"\n")?;
                            }
                        }
                    }
                }
                if !keep {
                    *dropped = true;
                    st.report.removed += 1;
                }
            }
            Cur::Tag { from, .. } => {
                if let Some(rest) = body.strip_prefix(b"from ") {
                    *from = mark_of(rest);
                }
            }
            Cur::Reset { r } => {
                if let Some(m) = body.strip_prefix(b"from ").and_then(mark_of) {
                    st.tips.insert(r.clone(), m);
                }
            }
            Cur::None => {}
        }
        if keep {
            output.write_all(&line)?;
        }
    }
    st.flush();
    if feature_done && !done {
        return Err(bad("fluxo do git incompleto (sem `done`)"));
    }
    for (r, m) in &st.tips {
        if st.changed_marks.contains(m) {
            st.report.changed_refs.insert(r.clone());
        }
    }
    output.flush()?;
    Ok(st.report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn never() -> bool {
        false
    }

    fn commit(
        r: &str,
        mark: u32,
        oid: &str,
        parents: &[u32],
        changes: &[&str],
        msg: &str,
    ) -> String {
        let mut s = format!(
            "commit {r}\nmark :{mark}\noriginal-oid {oid}\nauthor A <a@e> 1 +0000\ncommitter A <a@e> 1 +0000\ndata {}\n{msg}\n",
            msg.len() + 1
        );
        for (i, p) in parents.iter().enumerate() {
            s.push_str(if i == 0 { "from" } else { "merge" });
            s.push_str(&format!(" :{p}\n"));
        }
        for c in changes {
            s.push_str(c);
            s.push('\n');
        }
        s.push('\n');
        s
    }

    fn stream(parts: &[String]) -> String {
        format!("feature done\n{}done\n", parts.concat())
    }

    fn run(input: &str, paths: &[&str], signed: &[&str]) -> (String, FilterReport) {
        let mut out = Vec::new();
        let signed = signed.iter().map(|s| (*s).to_owned()).collect();
        let report = filter_stream(
            input.as_bytes(),
            &mut out,
            &PathSet::new(paths),
            &signed,
            &never,
        )
        .unwrap();
        (String::from_utf8(out).unwrap(), report)
    }

    const M_ENV: &str = "M 100644 aaaa .env";
    const M_OK: &str = "M 100644 bbbb src/main.rs";

    #[test]
    fn removes_only_the_path() {
        let input = stream(&[commit(
            "refs/heads/main",
            1,
            "o1",
            &[],
            &[M_ENV, M_OK],
            "um",
        )]);
        let (out, rep) = run(&input, &[".env"], &[]);
        assert!(!out.contains(".env"));
        assert!(out.contains(M_OK));
        assert_eq!((rep.commits, rep.removed), (1, 1));
        assert!(rep.changed_oids.contains("o1"));
    }

    #[test]
    fn untouched_stream_is_identical() {
        let input = stream(&[
            commit("refs/heads/main", 1, "o1", &[], &[M_OK], "um"),
            commit("refs/heads/main", 2, "o2", &[1], &["D old.txt"], "dois"),
        ]);
        let (out, rep) = run(&input, &[".env"], &[]);
        assert_eq!(out, input);
        assert_eq!((rep.commits, rep.removed), (2, 0));
        assert!(rep.changed_oids.is_empty() && rep.changed_refs.is_empty());
    }

    #[test]
    fn removes_deletions_too() {
        let input = stream(&[
            commit("refs/heads/main", 1, "o1", &[], &[M_ENV], "um"),
            commit("refs/heads/main", 2, "o2", &[1], &["D .env"], "dois"),
        ]);
        let (out, rep) = run(&input, &[".env"], &[]);
        assert!(!out.contains(".env"));
        assert_eq!(rep.removed, 2);
    }

    #[test]
    fn quoted_paths_with_space_quotes_and_accents() {
        let spaced = "M 100644 aaaa dir/com espaço.txt";
        let quoted = r#"M 100644 bbbb "caf\303\251 \"q\".txt""#;
        let input = stream(&[commit(
            "refs/heads/main",
            1,
            "o1",
            &[],
            &[spaced, quoted, M_OK],
            "x",
        )]);
        // Sem aspas no stream: o caminho é o resto da linha, com espaços.
        let (out, rep) = run(&input, &["dir/com espaço.txt"], &[]);
        assert!(!out.contains("com espaço"));
        assert_eq!(rep.removed, 1);
        // Com aspas em C: compara o caminho já desfeito.
        let (out, rep) = run(&input, &["café \"q\".txt"], &[]);
        assert!(!out.contains("caf\\303"));
        assert!(out.contains("com espaço") && out.contains(M_OK));
        assert_eq!(rep.removed, 1);
    }

    #[test]
    fn similar_names_are_kept() {
        let input = stream(&[commit(
            "refs/heads/main",
            1,
            "o1",
            &[],
            &[
                "M 100644 aaaa .env.example",
                "M 100644 bbbb sub/.env",
                M_ENV,
            ],
            "x",
        )]);
        let (out, rep) = run(&input, &[".env"], &[]);
        assert!(out.contains(".env.example") && out.contains("sub/.env"));
        assert_eq!(rep.removed, 1);
    }

    #[test]
    fn message_bytes_are_skipped_by_count() {
        // A mensagem imita comandos do fluxo; não pode ser interpretada.
        let msg = "M 100644 aaaa .env\ncommit refs/heads/x\ndone";
        let input = stream(&[commit("refs/heads/main", 1, "o1", &[], &[M_OK], msg)]);
        let (out, rep) = run(&input, &[".env"], &[]);
        assert_eq!(out, input);
        assert_eq!((rep.commits, rep.removed), (1, 0));
    }

    #[test]
    fn unquote_handles_escapes() {
        assert_eq!(unquote_c(b"a\\\\b\\\"c\\td").unwrap(), b"a\\b\"c\td");
        assert_eq!(unquote_c(br"caf\303\251").unwrap(), "café".as_bytes());
        assert_eq!(unquote_c(b"simples").unwrap(), b"simples");
        assert!(unquote_c(br"quebrado\").is_none());
    }

    #[test]
    fn changes_propagate_to_children_and_merges() {
        let input = stream(&[
            commit("refs/heads/main", 1, "o1", &[], &[M_OK], "raiz"),
            commit("refs/heads/f", 2, "o2", &[1], &[M_ENV], "tem o arquivo"),
            commit(
                "refs/heads/main",
                3,
                "o3",
                &[1],
                &[M_OK],
                "lado sem o arquivo",
            ),
            commit("refs/heads/main", 4, "o4", &[3, 2], &[], "merge"),
            commit("refs/heads/main", 5, "o5", &[4], &[M_OK], "depois"),
        ]);
        let (_, rep) = run(&input, &[".env"], &[]);
        let mut changed: Vec<_> = rep.changed_oids.iter().map(String::as_str).collect();
        changed.sort_unstable();
        assert_eq!(
            changed,
            ["o2", "o4", "o5"],
            "raiz e lado sem o arquivo não mudam"
        );
        assert_eq!(
            rep.changed_refs.iter().collect::<Vec<_>>(),
            ["refs/heads/f", "refs/heads/main"]
        );
    }

    #[test]
    fn untouched_ref_is_not_reported() {
        let input = stream(&[
            commit("refs/heads/main", 1, "o1", &[], &[M_OK], "raiz"),
            commit("refs/heads/f", 2, "o2", &[1], &[M_ENV], "f"),
            "reset refs/heads/outra\nfrom :1\n\n".to_owned(),
        ]);
        let (_, rep) = run(&input, &[".env"], &[]);
        assert_eq!(
            rep.changed_refs.iter().collect::<Vec<_>>(),
            ["refs/heads/f"]
        );
    }

    #[test]
    fn tags_light_and_annotated() {
        let input = stream(&[
            commit("refs/heads/main", 1, "o1", &[], &[M_ENV], "um"),
            commit("refs/heads/main", 2, "o2", &[1], &[M_OK], "dois"),
            "reset refs/tags/leve\nfrom :2\n\n".to_owned(),
            "tag v1\nfrom :2\noriginal-oid t1\ntagger A <a@e> 1 +0000\ndata 4\nnota\n\n".to_owned(),
            "tag v0\nfrom :1\noriginal-oid t0\ntagger A <a@e> 1 +0000\ndata 3\nzz\n\n".to_owned(),
        ]);
        let (out, rep) = run(&input, &[".env"], &[]);
        assert!(out.contains("tag v1\nfrom :2\n") && out.contains("data 4\nnota\n"));
        assert!(rep.changed_refs.contains("refs/tags/leve"));
        assert!(rep.changed_refs.contains("refs/tags/v1"));
        assert!(rep.changed_refs.contains("refs/tags/v0"));
    }

    #[test]
    fn signed_commits_change_even_without_the_path() {
        let input = stream(&[
            commit("refs/heads/main", 1, "o1", &[], &[M_OK], "um"),
            commit("refs/heads/main", 2, "o2", &[1], &[M_OK], "assinado"),
            commit("refs/heads/main", 3, "o3", &[2], &[M_OK], "filho"),
        ]);
        let (out, rep) = run(&input, &[".env"], &["o2"]);
        assert_eq!(out, input);
        let mut changed: Vec<_> = rep.changed_oids.iter().map(String::as_str).collect();
        changed.sort_unstable();
        assert_eq!(changed, ["o2", "o3"]);
    }

    #[test]
    fn absent_path_removes_nothing() {
        let input = stream(&[commit("refs/heads/main", 1, "o1", &[], &[M_OK], "um")]);
        let (_, rep) = run(&input, &["nao-existe"], &[]);
        assert_eq!(rep.removed, 0);
    }

    #[test]
    fn defensive_rename_and_copy_lines() {
        let input = stream(&[commit(
            "refs/heads/main",
            1,
            "o1",
            &[],
            &[
                "R a.txt .env",
                "R .env b.txt",
                "C a.txt .env",
                "R a.txt c.txt",
                "deleteall",
            ],
            "x",
        )]);
        let (out, rep) = run(&input, &[".env"], &[]);
        assert!(
            out.contains("D a.txt"),
            "destino removido vira apagar a origem"
        );
        assert!(out.contains("R a.txt c.txt") && out.contains("deleteall"));
        assert!(!out.contains("R .env b.txt") && !out.contains("C a.txt .env"));
        assert_eq!(rep.removed, 3);
    }

    #[test]
    fn truncated_stream_is_an_error() {
        let full = stream(&[commit("refs/heads/main", 1, "o1", &[], &[M_OK], "um")]);
        let cut = full.trim_end_matches("done\n");
        let err = filter_stream(
            cut.as_bytes(),
            std::io::sink(),
            &PathSet::new([".env"]),
            &HashSet::new(),
            &never,
        )
        .unwrap_err();
        assert!(err.message.contains("incompleto"), "{}", err.message);
        // Sem `data` completo também.
        let cut = "feature done\ncommit refs/heads/main\nmark :1\ndata 100\ncurto\n";
        assert!(
            filter_stream(
                cut.as_bytes(),
                std::io::sink(),
                &PathSet::default(),
                &HashSet::new(),
                &never
            )
            .is_err()
        );
    }

    #[test]
    fn stop_cancels() {
        let input = stream(&[commit("refs/heads/main", 1, "o1", &[], &[M_OK], "um")]);
        let err = filter_stream(
            input.as_bytes(),
            std::io::sink(),
            &PathSet::default(),
            &HashSet::new(),
            &|| true,
        )
        .unwrap_err();
        assert_eq!(err.code, arauto_core::ErrorCode::Cancelled);
    }
}
