//! Grava as tabelas de equity do pré-flop em `solver/preflop/dados/`.
//! Uso: `preflop-equity` (heads-up exata, `equity-hu.bin`) ou
//! `preflop-equity --tres [--amostras N] [--semente S]` (3 jogadores por Monte Carlo, `equity-3.bin`).

use solver_learnpoker::preflop::equity::{calcular_equity_hu, caminho_equity_hu};
use solver_learnpoker::preflop::equity3::{calcular_equity3, caminho_equity3};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--tres") {
        tres(&args);
        return;
    }
    let t0 = Instant::now();
    let tabela = calcular_equity_hu(&|feitos, total| {
        eprintln!("  {feitos} de {total} confrontos ({:.0} s)", t0.elapsed().as_secs_f64());
    });
    let caminho = caminho_equity_hu();
    if let Err(e) = tabela.gravar(&caminho) {
        eprintln!("erro: {e}");
        std::process::exit(1);
    }
    println!("equity heads-up gravada em {} ({:.1} min)", caminho.display(), t0.elapsed().as_secs_f64() / 60.0);
}

fn valor<T: std::str::FromStr>(args: &[String], nome: &str, padrao: T) -> T {
    match args.iter().position(|a| a == nome) {
        Some(i) => args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or_else(|| {
            eprintln!("erro: {nome} pede um número");
            std::process::exit(2);
        }),
        None => padrao,
    }
}

fn tres(args: &[String]) {
    let amostras: u32 = valor(args, "--amostras", 20_000);
    let semente: u64 = valor(args, "--semente", 20_261_224);
    let t0 = Instant::now();
    let tabela = calcular_equity3(amostras, semente);
    let caminho = caminho_equity3();
    if let Err(e) = tabela.gravar(&caminho) {
        eprintln!("erro: {e}");
        std::process::exit(1);
    }
    println!(
        "equity a 3 gravada em {} ({amostras} amostras por trio, semente {semente}, {:.1} min)",
        caminho.display(),
        t0.elapsed().as_secs_f64() / 60.0
    );
}
