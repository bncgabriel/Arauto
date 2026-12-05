use super::*;

/// Desenho textual: `*` no nó, `|` nas lanes que atravessam, seguido do id e
/// das lanes de entrada (de onde vêm os filhos) e saída (para onde vão os pais).
pub(crate) fn render(commits: &[(&str, &[&str])]) -> String {
    let rows = layout(commits.iter().map(|(id, ps)| (*id, *ps)));
    let width = rows
        .iter()
        .map(|r| r.max_lane() as usize + 1)
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for ((id, _), row) in commits.iter().zip(&rows) {
        let mut cells = vec![' '; width];
        let (mut ins, mut outs) = (Vec::new(), Vec::new());
        for s in &row.segments {
            match *s {
                Segment::Pass { lane, .. } => cells[lane as usize] = '|',
                Segment::In { from, .. } => ins.push(from),
                Segment::Out { to, .. } => outs.push(to),
            }
        }
        cells[row.lane as usize] = '*';
        let cells: String = cells.iter().flat_map(|c| [*c, ' ']).collect();
        out.push_str(&format!("{cells}{id:<4} in{ins:?} out{outs:?}\n"));
    }
    out
}

#[test]
fn linear() {
    insta::assert_snapshot!(render(&[("c", &["b"]), ("b", &["a"]), ("a", &[])]), @r"
    * c    in[] out[0]
    * b    in[0] out[0]
    * a    in[0] out[]
    ");
}

#[test]
fn branch_and_merge() {
    // m = merge(c, f); f sai de b.
    insta::assert_snapshot!(render(&[
        ("m", &["c", "f"]),
        ("f", &["b"]),
        ("c", &["b"]),
        ("b", &["a"]),
        ("a", &[]),
    ]), @r"
    *   m    in[] out[0, 1]
    | * f    in[1] out[1]
    * | c    in[0] out[0]
    *   b    in[0, 1] out[0]
    *   a    in[0] out[]
    ");
}

#[test]
fn octopus_opens_one_lane_per_parent() {
    insta::assert_snapshot!(render(&[
        ("o", &["x", "y", "z"]),
        ("z", &["b"]),
        ("y", &["b"]),
        ("x", &["b"]),
        ("b", &[]),
    ]), @r"
    *     o    in[] out[0, 1, 2]
    | | * z    in[2] out[2]
    | * | y    in[1] out[1]
    * | | x    in[0] out[0]
    *     b    in[0, 1, 2] out[]
    ");
}

#[test]
fn second_parent_reuses_lane_already_waiting() {
    // Duas merges apontam para o mesmo commit f: a segunda liga na lane existente.
    insta::assert_snapshot!(render(&[
        ("m2", &["m1", "f"]),
        ("m1", &["c", "f"]),
        ("f", &["c"]),
        ("c", &[]),
    ]), @r"
    *   m2   in[] out[0, 1]
    * | m1   in[0] out[0, 1]
    | * f    in[1] out[1]
    *   c    in[0, 1] out[]
    ");
}

#[test]
fn independent_roots_and_tip_reuse_freed_slot() {
    // Duas histórias sem ancestral comum; a segunda ponta reaproveita a lane livre.
    insta::assert_snapshot!(render(&[
        ("a2", &["a1"]),
        ("a1", &[]),
        ("b2", &["b1"]),
        ("b1", &[]),
    ]), @r"
    * a2   in[] out[0]
    * a1   in[0] out[]
    * b2   in[] out[0]
    * b1   in[0] out[]
    ");
}

#[test]
fn duplicate_parents_are_ignored() {
    let rows = layout([("m", &["a", "a"][..]), ("a", &[][..])]);
    assert_eq!(rows[0].segments, vec![Segment::Out { to: 0, color: 0 }]);
    assert_eq!(rows[1].segments, vec![Segment::In { from: 0, color: 0 }]);
}

#[test]
fn colors_follow_the_lane() {
    let rows = layout([
        ("m", &["c", "f"][..]),
        ("f", &["b"][..]),
        ("c", &["b"][..]),
        ("b", &[][..]),
    ]);
    assert_eq!(rows[0].color, 0);
    assert_eq!(
        rows[1].color, 1,
        "a lane da branch mesclada tem cor própria"
    );
    assert_eq!(rows[2].color, 0);
    assert_eq!(
        rows[3].segments,
        vec![
            Segment::In { from: 0, color: 0 },
            Segment::In { from: 1, color: 1 }
        ]
    );
}

#[test]
fn state_resumes_identically_from_a_checkpoint() {
    let commits: Vec<(u32, Vec<u32>)> = (0..200u32)
        .map(|i| {
            let parents = match i % 7 {
                0 if i + 9 < 200 => vec![i + 1, i + 9],
                _ if i + 1 < 200 => vec![i + 1],
                _ => vec![],
            };
            (i, parents)
        })
        .collect();
    let full = layout(commits.iter().map(|(i, p)| (*i, p.as_slice())));

    let mut state = LaneState::new();
    for (i, p) in &commits[..100] {
        state.push(*i, p);
    }
    let checkpoint = state.clone();
    let mut resumed = checkpoint;
    let tail: Vec<Row> = commits[100..]
        .iter()
        .map(|(i, p)| resumed.push(*i, p))
        .collect();
    assert_eq!(tail, full[100..]);
}
