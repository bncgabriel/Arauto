// Sem janela de console extra no Windows em release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Chamado pelo git como ajudante de credencial: responde e sai, sem janela.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--git-credential") {
        std::process::exit(arauto_lib::git_credential(args.get(2).map(String::as_str)));
    }
    if let Some(code) = arauto_lib::askpass::run_helper() {
        std::process::exit(code);
    }
    arauto_lib::run();
}
