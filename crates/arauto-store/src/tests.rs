use super::*;

fn meta(id: Vec<u8>, name: &str, time: i64, summary: &str) -> CommitMeta {
    CommitMeta {
        id,
        author_name: name.into(),
        author_email: format!("{}@exemplo.dev", name.to_lowercase()),
        author_time: time,
        summary: summary.into(),
    }
}

fn id(first: &[u8], len: usize) -> Vec<u8> {
    let mut v = first.to_vec();
    v.resize(len, 0x11);
    v
}

#[test]
fn reopening_keeps_data_and_does_not_rerun_migrations() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repo.sqlite");
    {
        let mut c = RepoCache::open(&path).unwrap();
        c.insert_commits(&[meta(id(&[1], 20), "Ana", 10, "primeiro")])
            .unwrap();
    }
    let c = RepoCache::open(&path).unwrap();
    assert!(c.commit(&id(&[1], 20)).unwrap().is_some());
}

#[test]
fn rejects_cache_from_newer_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repo.sqlite");
    drop(RepoCache::open(&path).unwrap());
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    let err = RepoCache::open(&path).err().unwrap();
    assert_eq!(err.code, ErrorCode::Cache);
}

#[test]
fn graph_is_split_into_chunks_and_read_back() {
    for id_len in [20, 32] {
        let mut c = RepoCache::open_in_memory().unwrap();
        assert_eq!(c.graph_info().unwrap(), None);
        let total = CHUNK_ROWS + 10;
        let ids: Vec<Vec<u8>> = (0..total as u32)
            .map(|i| id(&i.to_be_bytes(), id_len))
            .collect();
        let rows: Vec<Vec<u8>> = (0..total as u16)
            .map(|i| i.to_le_bytes().to_vec())
            .collect();
        c.save_graph(
            b"fp1",
            id_len,
            ids.iter()
                .zip(&rows)
                .map(|(i, r)| (i.as_slice(), r.as_slice())),
        )
        .unwrap();

        let info = c.graph_info().unwrap().unwrap();
        assert_eq!(
            info,
            GraphInfo {
                refs_fingerprint: b"fp1".to_vec(),
                total_rows: total as u64,
                id_len
            }
        );

        let first = c.graph_chunk(0).unwrap().unwrap();
        assert_eq!(first.ids.len(), CHUNK_ROWS);
        assert_eq!(first.ids[1], ids[1]);
        assert_eq!(&first.rows[..4], &[0, 0, 1, 0]);
        let last = c.graph_chunk(1).unwrap().unwrap();
        assert_eq!(last.ids.len(), 10);
        assert_eq!(last.ids[9], ids[total - 1]);
        assert_eq!(c.graph_chunk(2).unwrap(), None);
    }
}

#[test]
fn saving_again_replaces_the_graph() {
    let mut c = RepoCache::open_in_memory().unwrap();
    let a = id(&[1], 20);
    let b = id(&[2], 20);
    c.save_graph(
        b"v1",
        20,
        [(a.as_slice(), &[1u8][..]), (b.as_slice(), &[2u8][..])],
    )
    .unwrap();
    c.save_graph(b"v2", 20, [(b.as_slice(), &[9u8][..])])
        .unwrap();
    let info = c.graph_info().unwrap().unwrap();
    assert_eq!(
        (info.refs_fingerprint.as_slice(), info.total_rows),
        (&b"v2"[..], 1)
    );
    assert_eq!(c.graph_chunk(0).unwrap().unwrap().ids, vec![b]);
}

fn searchable() -> RepoCache {
    let mut c = RepoCache::open_in_memory().unwrap();
    c.insert_commits(&[
        meta(
            id(&[0xab, 0xcd, 0xef], 20),
            "Ana",
            300,
            "Correção no parser de diff",
        ),
        meta(
            id(&[0xab, 0xc0], 20),
            "Bruno",
            200,
            "Adiciona busca de commits",
        ),
        meta(
            id(&[0x12, 0x34], 32),
            "Carla",
            100,
            "Grafo: lanes \"incrementais\"",
        ),
    ])
    .unwrap();
    c
}

#[test]
fn search_by_sha_prefix_including_odd_length() {
    let c = searchable();
    let names = |q: &str| -> Vec<String> {
        c.search(q, 10)
            .unwrap()
            .into_iter()
            .map(|m| m.author_name)
            .collect()
    };
    assert_eq!(names("abcd"), ["Ana"]);
    assert_eq!(
        names("abc"),
        Vec::<String>::new(),
        "prefixo com menos de 4 dígitos não busca SHA"
    );
    assert_eq!(names("abcde"), ["Ana"]);
    assert_eq!(names("ABC0"), ["Bruno"]);
    assert_eq!(names("1234"), ["Carla"], "id SHA-256");
}

#[test]
fn hex_range_handles_odd_lengths_and_overflow() {
    assert_eq!(
        hex_prefix_range("abcde"),
        Some((vec![0xab, 0xcd, 0xe0], Some(vec![0xab, 0xcd, 0xf0])))
    );
    assert_eq!(
        hex_prefix_range("abff"),
        Some((vec![0xab, 0xff], Some(vec![0xac, 0x00])))
    );
    assert_eq!(hex_prefix_range("ffff"), Some((vec![0xff, 0xff], None)));
    assert_eq!(
        hex_prefix_range("fffff"),
        Some((vec![0xff, 0xff, 0xf0], None))
    );
    assert_eq!(hex_prefix_range("xyz1"), None);
}

#[test]
fn text_search_ignores_accents_and_matches_prefixes() {
    let c = searchable();
    let names = |q: &str| -> Vec<String> {
        c.search(q, 10)
            .unwrap()
            .into_iter()
            .map(|m| m.author_name)
            .collect()
    };
    assert_eq!(names("correcao"), ["Ana"]);
    assert_eq!(
        names("pars diff"),
        ["Ana"],
        "palavras viram prefixos combinados com E"
    );
    assert_eq!(names("bruno"), ["Bruno"], "nome do autor");
    assert_eq!(names("carla@exemplo"), ["Carla"], "e-mail");
    assert_eq!(names("commits"), ["Bruno"]);
}

#[test]
fn text_search_is_safe_with_fts_syntax() {
    let c = searchable();
    for q in ["\"incrementais\"", "lanes OR x", "NEAR(", "a\"b", "*", "-"] {
        c.search(q, 10).unwrap_or_else(|e| panic!("{q}: {e}"));
    }
    assert_eq!(
        c.search("\"incrementais", 10).unwrap()[0].author_name,
        "Carla"
    );
}

#[test]
fn newest_first_and_limit() {
    let c = searchable();
    let mut c = c;
    c.insert_commits(&[meta(id(&[0x99], 20), "Ana", 400, "outra correção")])
        .unwrap();
    let r = c.search("correcao", 10).unwrap();
    assert_eq!(
        r.iter().map(|m| m.author_time).collect::<Vec<_>>(),
        [400, 300]
    );
    assert_eq!(c.search("correcao", 1).unwrap().len(), 1);
}
