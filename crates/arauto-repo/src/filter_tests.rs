//! Filtro do grafo contra repositórios de verdade: fixtures SHA-1 e SHA-256 e
//! um repositório temporário com a branch `feature`.

use std::path::{Path, PathBuf};
use std::process::Command;

use arauto_graph::Segment;

use super::*;

const FORMATS: [&str; 2] = ["sha1", "sha256"];

/// Repositórios de `fixtures/gen.sh` no formato pedido, gerados uma vez por
/// execução de testes.
fn fixture(format: &str, name: &str) -> PathBuf {
    static GENERATED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let base = GENERATED.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let base =
            std::env::temp_dir().join(format!("arauto-repo-fixtures-{}", std::process::id()));
        for format in FORMATS {
            let status = Command::new("bash")
                .arg(root.join("fixtures/gen.sh"))
                .arg(base.join(format))
                .env("ARAUTO_OBJECT_FORMAT", format)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("bash para gerar fixtures");
            assert!(status.success(), "fixtures/gen.sh ({format}) falhou");
        }
        base
    });
    base.join(format).join(name)
}

fn filter(hidden: &[&str], isolated: &[&str]) -> GraphFilter {
    GraphFilter {
        hidden: hidden.iter().map(|s| (*s).to_owned()).collect(),
        isolated: isolated.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn open(path: &Path, f: &GraphFilter) -> Arc<RepoSession> {
    RepoSession::open_filtered(path, f, |_| {}).unwrap()
}

fn rows(s: &RepoSession) -> Vec<WindowRow> {
    s.window(0, s.len() + 1).unwrap()
}

fn summaries(s: &RepoSession) -> Vec<String> {
    rows(s).into_iter().map(|r| r.summary).collect()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

fn set(items: &[&str]) -> Vec<String> {
    sorted(items.iter().map(|s| (*s).to_owned()).collect())
}

/// Desenho textual do grafo: `*` no nó, `|` nas lanes que atravessam, e o
/// resumo do commit. Não mostra ids, então vale para SHA-1 e SHA-256.
fn render(s: &RepoSession) -> String {
    let rows = rows(s);
    let width = rows
        .iter()
        .map(|r| r.row.max_lane() as usize + 1)
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for r in &rows {
        let mut cells = vec![' '; width];
        for seg in &r.row.segments {
            if let Segment::Pass { lane, .. } = seg {
                cells[*lane as usize] = '|';
            }
        }
        cells[r.row.lane as usize] = '*';
        let cells: String = cells.iter().flat_map(|c| [*c, ' ']).collect();
        let refs = if r.refs.is_empty() {
            String::new()
        } else {
            format!("  ({})", r.refs.join(", "))
        };
        out.push_str(&format!("{cells} {}{refs}\n", r.summary));
    }
    out
}

/// Toda lane que sai de uma linha (`Out` ou `Pass`) chega na seguinte (`In` ou
/// `Pass`), e a última linha não deixa lane pendurada.
fn assert_lanes_continuous(s: &RepoSession) {
    let rows = rows(s);
    let down = |r: &WindowRow| {
        let mut v: Vec<u16> = r
            .row
            .segments
            .iter()
            .filter_map(|seg| match *seg {
                Segment::Out { to, .. } => Some(to),
                Segment::Pass { lane, .. } => Some(lane),
                Segment::In { .. } => None,
            })
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let up = |r: &WindowRow| {
        let mut v: Vec<u16> = r
            .row
            .segments
            .iter()
            .filter_map(|seg| match *seg {
                Segment::In { from, .. } => Some(from),
                Segment::Pass { lane, .. } => Some(lane),
                Segment::Out { .. } => None,
            })
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    for (i, pair) in rows.windows(2).enumerate() {
        assert_eq!(
            down(&pair[0]),
            up(&pair[1]),
            "lanes quebradas entre as linhas {i} e {}",
            i + 1
        );
    }
    if let Some(last) = rows.last() {
        assert!(
            down(last).is_empty(),
            "lane pendurada depois da última linha"
        );
    }
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=Ana",
            "-c",
            "user.email=a@e",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// base ← main (na main, tag v1); feature (na feature) sai de base; topic = base.
fn repo_with_feature() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    git(d, &["init", "-q", "-b", "main"]);
    git(d, &["commit", "-q", "--allow-empty", "-m", "base"]);
    git(d, &["branch", "topic"]);
    git(d, &["switch", "-q", "-c", "feature"]);
    git(d, &["commit", "-q", "--allow-empty", "-m", "na feature"]);
    git(d, &["switch", "-q", "main"]);
    git(d, &["commit", "-q", "--allow-empty", "-m", "na main"]);
    git(d, &["tag", "v1"]);
    dir
}

#[test]
fn empty_filter_is_exactly_the_unfiltered_graph() {
    let mut paths: Vec<PathBuf> = FORMATS
        .iter()
        .flat_map(|f| ["merges", "octopus", "linear"].map(|n| fixture(f, n)))
        .collect();
    let tmp = repo_with_feature();
    paths.push(tmp.path().to_owned());
    for path in paths {
        // Montagem manual, como era antes do filtro: todas as pontas, nenhuma exclusão.
        let repo = arauto_git::read::open_repo(&path).unwrap();
        let tips = ref_tips(&repo).unwrap();
        let history = walk_history(&repo, tips.iter().map(|t| t.commit), |_, _| {}).unwrap();
        let expected = arauto_graph::layout(history.iter());

        for s in [
            RepoSession::open(&path, |_| {}).unwrap(),
            open(&path, &GraphFilter::default()),
            // Filtro que só cita o que não existe também não muda nada.
            open(&path, &filter(&["apagada"], &["sumiu"])),
        ] {
            let got: Vec<_> = rows(&s).into_iter().map(|r| r.row).collect();
            assert_eq!(got, expected, "{}", path.display());
            assert_eq!(s.len(), history.len());
        }
    }
}

#[test]
fn hiding_a_branch_removes_only_its_exclusive_commits() {
    let dir = repo_with_feature();
    let all = open(dir.path(), &GraphFilter::default());
    assert_eq!(
        sorted(summaries(&all)),
        set(&["base", "na feature", "na main"])
    );

    let s = open(dir.path(), &filter(&["feature"], &[]));
    assert_eq!(sorted(summaries(&s)), set(&["base", "na main"]));
    assert_eq!(s.len(), 2);
    assert_lanes_continuous(&s);
    assert_eq!(s.max_width(), 1);

    // A tag v1 não segura commits da branch oculta, mas continua como rótulo.
    let labels: Vec<_> = rows(&s).into_iter().flat_map(|r| r.refs).collect();
    assert!(labels.contains(&"v1".to_owned()));
    assert!(labels.contains(&"HEAD".to_owned()));
    assert!(!labels.contains(&"feature".to_owned()));
}

#[test]
fn isolating_a_branch_shows_only_what_it_reaches() {
    let dir = repo_with_feature();
    let s = open(dir.path(), &filter(&[], &["main"]));
    assert_eq!(sorted(summaries(&s)), set(&["base", "na main"]));
    assert_lanes_continuous(&s);

    let s = open(dir.path(), &filter(&[], &["feature"]));
    assert_eq!(sorted(summaries(&s)), set(&["base", "na feature"]));
    assert_lanes_continuous(&s);
    // HEAD (em main) fica fora do isolamento: nenhum commit de main aparece.
    assert!(!summaries(&s).contains(&"na main".to_owned()));
}

#[test]
fn hidden_branch_label_disappears_from_visible_commits() {
    let dir = repo_with_feature();
    let label_of_base = |s: &RepoSession| {
        rows(s)
            .into_iter()
            .find(|r| r.summary == "base")
            .unwrap()
            .refs
    };
    assert!(
        label_of_base(&open(dir.path(), &GraphFilter::default())).contains(&"topic".to_owned())
    );
    // `topic` aponta para um commit que main alcança: o commit fica, o rótulo some.
    let s = open(dir.path(), &filter(&["topic"], &[]));
    assert_eq!(
        sorted(summaries(&s)),
        set(&["base", "na feature", "na main"])
    );
    assert!(!label_of_base(&s).contains(&"topic".to_owned()));
}

#[test]
fn hiding_theirs_in_the_conflict_fixture_drops_its_commit() {
    for format in FORMATS {
        let path = fixture(format, "conflict");
        let all = open(&path, &GraphFilter::default());
        assert_eq!(
            sorted(summaries(&all)),
            set(&["deles", "linha original", "nossa"]),
            "{format}"
        );
        let s = open(&path, &filter(&["theirs"], &[]));
        assert_eq!(
            sorted(summaries(&s)),
            set(&["linha original", "nossa"]),
            "{format}"
        );
        assert_lanes_continuous(&s);
        insta::assert_snapshot!("hidden_theirs_conflict", render(&s));
    }
}

#[test]
fn isolating_feature_b_in_the_merges_fixture() {
    for format in FORMATS {
        let path = fixture(format, "merges");
        let s = open(&path, &filter(&[], &["feature-b"]));
        assert_eq!(
            sorted(summaries(&s)),
            set(&[
                "a1",
                "a2",
                "b1",
                "b2",
                "base",
                "m1",
                "merge feature-a",
                "merge main em feature-b",
            ]),
            "{format}"
        );
        assert_lanes_continuous(&s);
        insta::assert_snapshot!("isolated_feature_b_merges", render(&s));
    }
}

#[test]
fn isolating_main_in_the_merges_fixture_keeps_everything_main_reaches() {
    for format in FORMATS {
        let path = fixture(format, "merges");
        let s = open(&path, &filter(&[], &["main"]));
        // Tudo foi mesclado em main: o grafo é o mesmo, só sem o rótulo das outras.
        assert_eq!(
            s.len(),
            open(&path, &GraphFilter::default()).len(),
            "{format}"
        );
        assert_lanes_continuous(&s);
        insta::assert_snapshot!("isolated_main_merges", render(&s));
    }
}

#[test]
fn hiding_a_fully_merged_branch_keeps_the_rows() {
    for format in FORMATS {
        let path = fixture(format, "merges");
        let all = rows(&open(&path, &GraphFilter::default()));
        let hidden = rows(&open(&path, &filter(&["feature-a"], &[])));
        let rows_of = |v: &[WindowRow]| v.iter().map(|r| r.row.clone()).collect::<Vec<_>>();
        assert_eq!(rows_of(&hidden), rows_of(&all), "{format}");
        assert!(
            hidden
                .iter()
                .all(|r| !r.refs.contains(&"feature-a".to_owned()))
        );
        assert!(all.iter().any(|r| r.refs.contains(&"feature-a".to_owned())));
    }
}

#[test]
fn check_filter_refuses_hiding_the_current_branch() {
    let dir = repo_with_feature();
    let s = open(dir.path(), &GraphFilter::default());
    let err = s.check_filter(&filter(&["main"], &[])).unwrap_err();
    assert_eq!(err.code, ErrorCode::Internal);
    assert!(err.message.contains("main"), "{}", err.message);
    assert!(s.check_filter(&filter(&["feature"], &[])).is_ok());
    assert!(
        s.check_filter(&filter(&[], &["main"])).is_ok(),
        "isolar a atual pode"
    );
    assert!(s.check_filter(&GraphFilter::default()).is_ok());
}

#[test]
fn refresh_after_switching_to_a_hidden_branch_keeps_head_visible() {
    let dir = repo_with_feature();
    let f = filter(&["feature"], &[]);
    let before = open(dir.path(), &f);
    assert!(!summaries(&before).contains(&"na feature".to_owned()));
    assert_eq!(before.filter(), &f);

    git(dir.path(), &["switch", "-q", "feature"]);
    // O filtro guardado esconde a branch que agora é a atual: não falha, e o HEAD aparece.
    let after = open(dir.path(), before.filter());
    assert!(summaries(&after).contains(&"na feature".to_owned()));
    assert_lanes_continuous(&after);
    assert_eq!(after.filter(), &f, "o filtro pedido não é normalizado");
}

#[test]
fn detached_head_stays_visible_when_hiding() {
    let path = fixture("sha1", "detached");
    let s = open(&path, &filter(&["main"], &[]));
    // main não é a atual (HEAD solto): some, mas o commit do HEAD segue lá.
    let head = s.head().unwrap();
    assert!(s.index_of(&head.to_string()).is_some());
}
