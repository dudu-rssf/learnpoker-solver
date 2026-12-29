//! Laço de ponto fixo do pré-flop com a realização de equity.
//!
//! Uso: `preflop-resolver --config preflop/config/6max.json [--ate-rodada 3] [--flops <arquivo.json | N>]
//! [--max-iter 20000] [--alvo 0.5] [--base <pasta>] [--m 1.0]`.
//! Grava `preflop/saida/<formato>-rN.json` (solução de cada rodada), `<formato>-rN-spots.json`
//! (os ranges das famílias), `<formato>-final.json` e `preflop/realizacao/<formato>/rN/*.json`.
//! Retomável: o que já foi resolvido com as mesmas entradas é lido de volta.
//! `--m` não tem mais efeito: com a divisão conservativa do flop (26/12/2026) ele multiplicaria os
//! três R do pote a 3 e se cancela; fica para não quebrar quem o passa.
//! `--ate-rodada 0` resolve só o pré-flop com a semente de R (para medir a precisão e o tempo do pré-flop).
//! `--curados` imprime os ids dos nós curados da config em JSON e sai.
//! `--flops` troca o conjunto da produção (`flops::NOME_PRODUCAO`) por um arquivo no formato de
//! `preflop/config/flops-N.json` ou pelo `subconjunto(N)` por textura (só para experimento); o
//! conjunto entra no hash da config, então nada do conjunto da produção é reaproveitado por engano.

use solver_learnpoker::preflop::arvore::{ler_config, montar_arvore};
use solver_learnpoker::preflop::equity::{caminho_equity_hu, ler_equity_hu};
use solver_learnpoker::preflop::equity3::{caminho_equity3, ler_equity3};
use solver_learnpoker::preflop::flops::{ler_conjunto, subconjunto};
use solver_learnpoker::preflop::pontofixo::{gerar_curados, rodar, ParametrosLaco};
use std::path::PathBuf;
use std::time::Instant;

fn valor(args: &[String], nome: &str) -> Option<String> {
    args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1).cloned())
}

fn sair(msg: &str) -> ! {
    eprintln!("erro: {msg}");
    std::process::exit(2);
}

/// O conjunto de `--flops`: um arquivo `flops-N.json` (caminho ou nome em `preflop/config/`) ou um
/// número (o `subconjunto(N)` por textura).
fn conjunto_da_opcao(raiz: &std::path::Path, x: &str) -> Result<(Vec<([u8; 3], f64)>, String), String> {
    if let Ok(n) = x.parse::<usize>() {
        return Ok((subconjunto(n), format!("subconjunto({n}) por textura")));
    }
    let c = [
        PathBuf::from(x),
        raiz.join("preflop/config").join(x),
        raiz.join("preflop/config").join(format!("{x}.json")),
        raiz.join("src/preflop").join(format!("{x}.json")),
    ];
    let caminho = c.iter().find(|c| c.is_file()).ok_or_else(|| format!("--flops {x}: não achei o arquivo"))?;
    let nome = caminho.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    Ok((ler_conjunto(caminho)?, nome))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let config = valor(&args, "--config").unwrap_or_else(|| sair("falta --config"));
    let caminho = if raiz.join(&config).exists() { raiz.join(&config) } else { PathBuf::from(&config) };
    let c = ler_config(&caminho).unwrap_or_else(|e| sair(&e));
    if args.iter().any(|a| a == "--curados") {
        let a = montar_arvore(&c).unwrap_or_else(|e| sair(&e));
        println!("{}", serde_json::to_string_pretty(&gerar_curados(&a)).unwrap());
        return;
    }
    let mut p = ParametrosLaco::producao(caminho, &raiz, &c.formato);
    let num = |nome: &str| valor(&args, nome).map(|v| v.parse::<f64>().unwrap_or_else(|_| sair(&format!("{nome} pede um número"))));
    if let Some(x) = num("--ate-rodada") {
        p.ate_rodada = x as u32;
    }
    if let Some(x) = valor(&args, "--flops") {
        (p.flops, p.nome_flops) = conjunto_da_opcao(&raiz, &x).unwrap_or_else(|e| sair(&e));
    }
    if let Some(x) = num("--max-iter") {
        p.max_iter = x as u32;
    }
    if let Some(x) = num("--alvo") {
        p.alvo_bb100 = x;
    }
    if let Some(x) = num("--m") {
        p.m_multiway = x;
    }
    if let Some(b) = valor(&args, "--base") {
        p.base = b.split(',').map(|x| if raiz.join(x).exists() { raiz.join(x) } else { PathBuf::from(x) }).collect();
    }
    let hu = ler_equity_hu(&caminho_equity_hu()).unwrap_or_else(|e| sair(&format!("{e} (rode `preflop-equity`)")));
    let tres = ler_equity3(&caminho_equity3()).ok();
    let t0 = Instant::now();
    println!(
        "{}: até a rodada {}, {} ({} flops), até {} iterações, alvo {} bb/100, m = {}",
        c.formato,
        p.ate_rodada,
        p.nome_flops,
        p.flops.len(),
        p.max_iter,
        p.alvo_bb100,
        p.m_multiway
    );
    let r = rodar(&p, &hu, tres.as_ref(), &mut |l| println!("{l}")).unwrap_or_else(|e| sair(&e));
    println!(
        "fim: {} solves de pré-flop, {} solves pós-flop ({} já feitos), {}; final em {}; {:.1} min",
        r.solves_preflop,
        r.solves_pos,
        r.ja_feitos_pos,
        if r.convergiu { "convergiu" } else { "sem convergir" },
        r.final_.display(),
        t0.elapsed().as_secs_f64() / 60.0
    );
}
