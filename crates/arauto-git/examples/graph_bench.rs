//! Benchmark do protótipo da F1: grafo de um repositório grande.
//! Meta do plano: 100 mil+ commits visíveis em menos de 2 s na primeira abertura.
//!
//! cargo run --release -p arauto-git --example graph_bench -- ~/.cache/arauto/bench/linux

use std::path::PathBuf;
use std::time::{Duration, Instant};

use arauto_git::read::{open_repo, ref_tips, walk_history};

fn ms(d: Duration) -> String {
    format!("{:>8.1} ms", d.as_secs_f64() * 1000.0)
}

fn main() {
    let path: PathBuf = std::env::args()
        .nth(1)
        .expect("uso: graph_bench <repo>")
        .into();
    let t0 = Instant::now();

    let repo = open_repo(&path).expect("abrir repositório");
    let t_open = t0.elapsed();
    let tips = ref_tips(&repo).expect("ler refs");
    let t_refs = t0.elapsed();
    println!(
        "commit-graph: {}",
        if repo.commit_graph_if_enabled().ok().flatten().is_some() {
            "sim"
        } else {
            "não"
        }
    );

    // Primeira tela: ~60 linhas. O motor de lanes roda junto, como na interface.
    const FIRST_SCREEN: usize = 60;
    let mut lanes = arauto_graph::LaneState::new();
    let mut first_screen = None;
    let mut max_width = 0;
    let history = walk_history(&repo, tips.iter().map(|t| t.commit), |h, i| {
        let (id, parents) = (h.id(i), h.parents(i));
        lanes.push(id, parents);
        max_width = max_width.max(lanes.width());
        if i + 1 == FIRST_SCREEN {
            first_screen = Some(t0.elapsed());
        }
    })
    .expect("caminhar histórico");
    let t_walk = t0.elapsed();

    // Layout isolado, para separar o custo das lanes do custo da leitura.
    let t_layout = Instant::now();
    let rows = arauto_graph::layout(history.iter());
    let layout_only = t_layout.elapsed();

    println!("refs:                 {}", tips.len());
    println!("commits:              {}", history.len());
    println!("largura máxima:       {max_width} lanes");
    println!("abrir repositório:   {}", ms(t_open));
    println!("ler refs:            {}", ms(t_refs - t_open));
    println!(
        "primeira tela ({FIRST_SCREEN}):  {}",
        ms(first_screen.unwrap_or(t_walk))
    );
    println!("histórico + lanes:   {}", ms(t_walk));
    println!("só lanes ({} linhas): {}", rows.len(), ms(layout_only));
}
