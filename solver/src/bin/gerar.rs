//! Resolve situações e grava os candidatos a puzzle em `<saida>/<id>.jsonl`, um por linha.
//! Uso: `gerar <situacao.json>... [--saida <pasta>]` (padrão: `solver/saida`) ou
//! `gerar --listar <situacao.json>...` (só imprime os caminhos da rua inicial).
//! A saída de uma situação é apagada antes de resolvê-la, e nada é gravado se o solve parar com
//! exploitability acima de 0,3% do pote. `--max-iteracoes <n>` troca o teto de iterações (teste e diagnóstico).

use serde::Serialize;
use solver_learnpoker::acoes::listar_nos;
use solver_learnpoker::extrair::{extrair, MaoNoPonto, Ponto};
use solver_learnpoker::filtro::{conferir_ponto, pontos_padrao, selecionar};
use solver_learnpoker::jogo::{conferir_precisao, montar, resolver_ate, MAX_ITERACOES};
use solver_learnpoker::situacao::{ler_situacao, Situacao};
use std::path::{Path, PathBuf};
use std::time::Instant;

const VERSAO_SOLVER: &str = "postflop-solver 9d1509f";
const USO: &str =
    "uso: gerar <situacao.json>... [--saida <pasta>] [--max-iteracoes <n>] | gerar --listar <situacao.json>...";

/// Uma linha do JSONL, com as chaves na ordem em que são gravadas.
#[derive(Serialize)]
struct Linha<'a> {
    situacao: &'a str,
    caminho: &'a [String],
    jogador: &'static str,
    board: String,
    pote_inicio_rua_bb: f64,
    aposta_rua_bb: [f64; 2],
    stack_inicio_rua_bb: [f64; 2],
    mao: &'a str,
    opcoes: Vec<OpcaoLinha<'a>>,
    exploitability_pct_pote: f64,
    versao_solver: &'static str,
    alcance_linha: f64,
}

#[derive(Serialize)]
struct OpcaoLinha<'a> {
    rotulo: &'a str,
    ev_bb: f64,
    freq: f64,
}

/// Arredonda só na hora de gravar; somar 0.0 troca -0.0 por 0.0.
fn arredondar(x: f64, casas: i32) -> f64 {
    let escala = 10f64.powi(casas);
    (x * escala).round() / escala + 0.0
}

fn linha<'a>(s: &'a Situacao, p: &'a Ponto, m: &'a MaoNoPonto, exploitability_pct_pote: f64) -> Linha<'a> {
    let bb = |x: f64| arredondar(x, 1);
    // o board como a situação o escreve, mais as cartas do caminho: é o que o conversor compara
    // (nenhum rótulo de ação tem 2 caracteres)
    let cartas: String = p.caminho.iter().filter(|t| t.len() == 2).map(String::as_str).collect();
    Linha {
        situacao: &s.id,
        caminho: &p.caminho,
        jogador: ["oop", "ip"][p.jogador],
        board: format!("{}{cartas}", s.board),
        pote_inicio_rua_bb: bb(p.pote_inicio_rua_bb),
        aposta_rua_bb: p.aposta_rua_bb.map(bb),
        stack_inicio_rua_bb: p.stack_inicio_rua_bb.map(bb),
        mao: &m.mao,
        opcoes: m
            .opcoes
            .iter()
            .map(|o| OpcaoLinha { rotulo: &o.rotulo, ev_bb: bb(o.ev_bb), freq: arredondar(o.freq, 3) })
            .collect(),
        exploitability_pct_pote,
        versao_solver: VERSAO_SOLVER,
        alcance_linha: arredondar(p.alcance_vilao, 3),
    }
}

fn gerar(s: &Situacao, saida: &Path, max_iteracoes: u32) -> Result<(), String> {
    let inicio = Instant::now();
    // uma rodada que falha não deixa para o conversor a saída da rodada anterior
    let destino = saida.join(format!("{}.jsonl", s.id));
    match std::fs::remove_file(&destino) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", destino.display())),
        _ => {}
    }
    let mut jogo = montar(s)?;
    let (memoria, comprimida) = jogo.memory_usage();

    // os pontos são conferidos antes de resolver, que é a parte demorada
    let mut pontos = if s.pontos.is_empty() { pontos_padrao(&mut jogo) } else { s.pontos.clone() };
    pontos.sort();
    pontos.dedup();
    for caminho in &pontos {
        conferir_ponto(&mut jogo, caminho)?;
    }

    let exploitability = resolver_ate(&mut jogo, s, max_iteracoes);
    let pct_pote = conferir_precisao(exploitability, jogo.tree_config().starting_pot)?;

    let mut texto = String::new();
    let mut candidatos = 0;
    for caminho in &pontos {
        let ponto = extrair(&mut jogo, caminho)?;
        let mut maos = selecionar(&ponto);
        maos.sort_by(|a, b| a.mao.cmp(&b.mao));
        for m in &maos {
            let l = linha(s, &ponto, m, arredondar(pct_pote, 3));
            texto += &serde_json::to_string(&l).map_err(|e| e.to_string())?;
            texto.push('\n');
            candidatos += 1;
        }
    }

    std::fs::create_dir_all(saida)
        .and_then(|()| std::fs::write(&destino, texto))
        .map_err(|e| format!("{}: {e}", destino.display()))?;

    let gb = |bytes: u64| bytes as f64 / f64::from(1 << 30);
    println!(
        "{}: memória {:.2} GB (comprimida {:.2} GB), tempo {:.1} s, exploitability {pct_pote:.3}% do pote, \
         {} pontos, {candidatos} candidatos, gravado em {}",
        s.id,
        gb(memoria),
        gb(comprimida),
        inicio.elapsed().as_secs_f64(),
        pontos.len(),
        destino.display()
    );
    if pct_pote > 100.0 * s.precisao {
        eprintln!("aviso: {} não chegou à precisão pedida ({}% do pote)", s.id, 100.0 * s.precisao);
    }
    Ok(())
}

/// Lê a situação; sem histórico o app não refaz o pote, então o `gerar` não a aceita.
fn ler(arquivo: &Path) -> Result<Situacao, String> {
    let s = ler_situacao(arquivo)?;
    if s.historico.is_empty() {
        return Err(format!("{}: historico vazio (só vale em situações de teste)", arquivo.display()));
    }
    Ok(s)
}

fn executar() -> Result<(), String> {
    let mut saida = Path::new(env!("CARGO_MANIFEST_DIR")).join("saida");
    let mut listar = false;
    let mut max_iteracoes = MAX_ITERACOES;
    let mut arquivos = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--listar") => listar = true,
            Some("--saida") => saida = PathBuf::from(args.next().ok_or(USO)?),
            Some("--max-iteracoes") => {
                max_iteracoes = args
                    .next()
                    .and_then(|v| v.to_str()?.parse().ok())
                    .filter(|&n: &u32| n > 0)
                    .ok_or_else(|| format!("--max-iteracoes precisa de um inteiro positivo\n{USO}"))?
            }
            Some(a) if a.starts_with("--") => return Err(format!("opção desconhecida \"{a}\"\n{USO}")),
            _ => arquivos.push(PathBuf::from(arg)),
        }
    }
    if arquivos.is_empty() {
        return Err(USO.to_string());
    }
    // todas são lidas antes de resolver a primeira
    let situacoes = arquivos.iter().map(|a| ler(a)).collect::<Result<Vec<_>, _>>()?;
    for s in &situacoes {
        if listar {
            let mut jogo = montar(s)?;
            for caminho in listar_nos(&mut jogo, 4) {
                println!("{}", serde_json::to_string(&caminho).map_err(|e| e.to_string())?);
            }
        } else {
            gerar(s, &saida, max_iteracoes).map_err(|e| format!("situação {}: {e}", s.id))?;
        }
    }
    Ok(())
}

fn main() {
    if let Err(e) = executar() {
        eprintln!("gerar: {e}");
        std::process::exit(1);
    }
}
