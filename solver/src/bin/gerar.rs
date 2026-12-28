//! Resolve situações e grava os candidatos a puzzle em `<saida>/<id>.jsonl`, um por linha.
//! Uso: `gerar <situacao.json>... [--saida <pasta>]` (padrão: `solver/saida`) ou
//! `gerar --listar <situacao.json>...` (só imprime os caminhos da rua inicial).
//! A saída de uma situação é apagada antes de resolvê-la, e nada é gravado se o solve parar com
//! exploitability acima de 0,3% do pote. `--max-iteracoes <n>` troca o teto de iterações (teste e diagnóstico).
//! `gerar --ranges-no-ponto <situacao.json> <caminho>` resolve a situação e imprime, em JSON, os ranges dos
//! dois jogadores ao chegar ao fim do caminho (um JSON de textos, ex.: '["check","bet 1.8","call","5s"]'),
//! no formato que uma situação da rua seguinte aceita; recusa o solve acima de 0,3% do pote, como o resto.
//! `--ranges-em <caminho JSON>` (pode repetir), junto do modo normal, grava no mesmo solve
//! `<saida>/<id>.ranges.json`: a lista desses ranges, um por caminho (é o que a rodada na nuvem usa).
//! Toda saída leva a `impressao` das entradas da situação (`impressao.rs`) e a marca `ranges_provisorios`
//! com que ela foi resolvida: o conversor e o `ranges_da_origem.py` recusam a saída de outra versão.
//! No river, cada candidato leva também a equity de showdown e o tipo da mão (`filtro::tipo_da_mao`).
//! `--max-por-ponto <n>` grava até n mãos por ponto (por tipo de mão no river), no lugar de
//! `filtro::MAX_POR_PONTO` (3): é o que o treino contínuo usa. Cada candidato leva a `ordem` em que foi
//! escolhido no ponto; as de ordem até 3 são as mesmas do padrão, e o conversor do app corta as trilhas
//! dos níveis nelas.

use postflop_solver::PostFlopGame;
use serde::Serialize;
use serde_json::Value;
use solver_learnpoker::acoes::ir_para;
use solver_learnpoker::acoes::listar_nos;
use solver_learnpoker::extrair::{extrair, MaoNoPonto, Ponto};
use solver_learnpoker::filtro::{conferir_ponto, pontos_padrao, selecionar_ate, tipo_da_mao, MAX_POR_PONTO};
use solver_learnpoker::jogo::{conferir_precisao, montar, resolver_ate, MAX_ITERACOES};
use solver_learnpoker::ranges::ranges_no_ponto;
use solver_learnpoker::situacao::{ler_situacao, Situacao};
use std::path::{Path, PathBuf};
use std::time::Instant;

const VERSAO_SOLVER: &str = "postflop-solver 9d1509f";
const USO: &str = "uso: gerar <situacao.json>... [--saida <pasta>] [--max-iteracoes <n>] [--max-por-ponto <n>] \
     [--ranges-em <caminho JSON>]... \
     | gerar --listar <situacao.json>... \
     | gerar --ranges-no-ponto <situacao.json> <caminho JSON> [--max-iteracoes <n>]";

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
    /// Só no river; `null` antes.
    equity: Option<f64>,
    tipo_mao: Option<&'static str>,
    /// Em que ordem a mão foi escolhida no ponto (no grupo do tipo dela, no river), de 1 em diante.
    ordem: usize,
    ranges_provisorios: bool,
    impressao: &'a str,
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

fn linha<'a>(s: &'a Situacao, p: &'a Ponto, m: &'a MaoNoPonto, ordem: usize, exploitability_pct_pote: f64) -> Linha<'a> {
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
        equity: m.equity.map(|e| arredondar(e, 3)),
        tipo_mao: tipo_da_mao(p, m).map(|t| t.nome()),
        ordem,
        ranges_provisorios: s.ranges_provisorios,
        impressao: &s.impressao,
    }
}

/// O que muda a rodada do `gerar` além da situação.
struct Opcoes {
    max_iteracoes: u32,
    max_por_ponto: usize,
    ranges_em: Vec<Vec<String>>,
}

fn gerar(s: &Situacao, saida: &Path, o: &Opcoes) -> Result<(), String> {
    let ranges_em = &o.ranges_em;
    let inicio = Instant::now();
    // uma rodada que falha não deixa para o conversor a saída da rodada anterior
    let destino = saida.join(format!("{}.jsonl", s.id));
    let destino_ranges = saida.join(format!("{}.ranges.json", s.id));
    for arquivo in [&destino, &destino_ranges] {
        match std::fs::remove_file(arquivo) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", arquivo.display())),
            _ => {}
        }
    }
    let mut jogo = montar(s)?;
    for caminho in ranges_em {
        conferir_caminho_de_ranges(&mut jogo, caminho).map_err(|e| format!("--ranges-em {e}"))?;
    }
    jogo.back_to_root();
    let (memoria, comprimida) = jogo.memory_usage();

    // os pontos são conferidos antes de resolver, que é a parte demorada
    let mut pontos = if s.pontos.is_empty() { pontos_padrao(&mut jogo) } else { s.pontos.clone() };
    pontos.sort();
    pontos.dedup();
    for caminho in &pontos {
        conferir_ponto(&mut jogo, caminho)?;
    }

    let exploitability = resolver_ate(&mut jogo, s, o.max_iteracoes);
    let pct_pote = conferir_precisao(exploitability, jogo.tree_config().starting_pot)?;

    let mut texto = String::new();
    let mut candidatos = 0;
    for caminho in &pontos {
        let ponto = extrair(&mut jogo, caminho)?;
        let mut maos = selecionar_ate(&ponto, o.max_por_ponto);
        maos.sort_by(|a, b| a.0.mao.cmp(&b.0.mao));
        for (m, ordem) in &maos {
            let l = linha(s, &ponto, m, *ordem, arredondar(pct_pote, 3));
            texto += &serde_json::to_string(&l).map_err(|e| e.to_string())?;
            texto.push('\n');
            candidatos += 1;
        }
    }

    // os candidatos primeiro: um range que chega vazio não leva junto as trilhas desta situação
    std::fs::create_dir_all(saida)
        .and_then(|()| std::fs::write(&destino, texto))
        .map_err(|e| format!("{}: {e}", destino.display()))?;

    // os ranges nos pontos pedidos, no mesmo solve: a entrada das situações da rua seguinte
    let ranges = ranges_em
        .iter()
        .map(|caminho| ranges_json(s, &mut jogo, caminho, pct_pote))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{e} (os candidatos ficaram gravados em {}; nenhum range gravado)", destino.display()))?;
    if !ranges.is_empty() {
        let texto = serde_json::to_string_pretty(&ranges).map_err(|e| e.to_string())? + "\n";
        std::fs::write(&destino_ranges, texto).map_err(|e| format!("{}: {e}", destino_ranges.display()))?;
    }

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

/// Os ranges no fim do caminho de um jogo resolvido, com o que a situação da rua seguinte confere.
fn ranges_json(s: &Situacao, jogo: &mut PostFlopGame, caminho: &[String], pct_pote: f64) -> Result<Value, String> {
    let r = ranges_no_ponto(jogo, caminho)?;
    let cartas: String = caminho.iter().filter(|t| t.len() == 2).map(String::as_str).collect();
    Ok(serde_json::json!({
        "situacao": s.id,
        "caminho": caminho,
        "board": format!("{}{cartas}", s.board),
        "apostas_bb": r.apostas_bb,
        "pote_bb": r.pote_bb,
        "stack_bb": r.stack_bb,
        "alcance": r.alcance,
        "exploitability_pct_pote": arredondar(pct_pote, 3),
        "versao_solver": VERSAO_SOLVER,
        "ranges_provisorios": s.ranges_provisorios,
        "impressao": s.impressao,
        "ranges": { "oop": r.textos[0], "ip": r.textos[1] },
    }))
}

/// Recusa, antes do solve, o caminho de ranges que não existe ou que termina depois do fim da mão
/// (fold, ou call de all-in sem rua seguinte). Deixa o jogo no fim do caminho.
fn conferir_caminho_de_ranges(jogo: &mut PostFlopGame, caminho: &[String]) -> Result<(), String> {
    let onde = format!("[{}]", caminho.join(", "));
    ir_para(jogo, caminho).map_err(|e| format!("{onde}: {e}"))?;
    if jogo.is_terminal_node() {
        return Err(format!("{onde}: a mão acabou nesse caminho, que não leva a uma rua seguinte"));
    }
    Ok(())
}

/// Resolve a situação e imprime os ranges no fim do caminho.
fn imprimir_ranges(s: &Situacao, caminho: &[String], max_iteracoes: u32) -> Result<(), String> {
    let mut jogo = montar(s)?;
    // o caminho é conferido antes de resolver, que é a parte demorada
    conferir_caminho_de_ranges(&mut jogo, caminho)?;
    jogo.back_to_root();
    let exploitability = resolver_ate(&mut jogo, s, max_iteracoes);
    let pct_pote = conferir_precisao(exploitability, jogo.tree_config().starting_pot)?;
    let saida = ranges_json(s, &mut jogo, caminho, pct_pote)?;
    println!("{}", serde_json::to_string_pretty(&saida).map_err(|e| e.to_string())?);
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
    let mut ranges = false;
    let mut ranges_em: Vec<Vec<String>> = Vec::new();
    let mut max_iteracoes = MAX_ITERACOES;
    let mut max_por_ponto = MAX_POR_PONTO;
    let mut arquivos = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--listar") => listar = true,
            Some("--ranges-no-ponto") => ranges = true,
            Some("--ranges-em") => {
                let texto = args.next().ok_or(USO)?;
                let texto = texto.to_string_lossy();
                ranges_em.push(
                    serde_json::from_str(&texto)
                        .map_err(|e| format!("--ranges-em {texto}: {e} (use um JSON de textos)"))?,
                );
            }
            Some("--saida") => saida = PathBuf::from(args.next().ok_or(USO)?),
            Some("--max-iteracoes") => {
                max_iteracoes = args
                    .next()
                    .and_then(|v| v.to_str()?.parse().ok())
                    .filter(|&n: &u32| n > 0)
                    .ok_or_else(|| format!("--max-iteracoes precisa de um inteiro positivo\n{USO}"))?
            }
            Some("--max-por-ponto") => {
                max_por_ponto = args
                    .next()
                    .and_then(|v| v.to_str()?.parse().ok())
                    .filter(|&n: &usize| n > 0)
                    .ok_or_else(|| format!("--max-por-ponto precisa de um inteiro positivo\n{USO}"))?
            }
            Some(a) if a.starts_with("--") => return Err(format!("opção desconhecida \"{a}\"\n{USO}")),
            _ => arquivos.push(PathBuf::from(arg)),
        }
    }
    if arquivos.is_empty() {
        return Err(USO.to_string());
    }
    if ranges {
        let [situacao, caminho] = &arquivos[..] else {
            return Err(format!("--ranges-no-ponto pede uma situação e um caminho\n{USO}"));
        };
        let caminho: Vec<String> = serde_json::from_str(&caminho.to_string_lossy())
            .map_err(|e| format!("caminho {}: {e} (use um JSON de textos)", caminho.to_string_lossy()))?;
        let s = ler(situacao)?;
        return imprimir_ranges(&s, &caminho, max_iteracoes).map_err(|e| format!("situação {}: {e}", s.id));
    }
    let opcoes = Opcoes { max_iteracoes, max_por_ponto, ranges_em };
    // todas são lidas antes de resolver a primeira
    let situacoes = arquivos.iter().map(|a| ler(a)).collect::<Result<Vec<_>, _>>()?;
    for s in &situacoes {
        if listar {
            let mut jogo = montar(s)?;
            for caminho in listar_nos(&mut jogo, 4) {
                println!("{}", serde_json::to_string(&caminho).map_err(|e| e.to_string())?);
            }
        } else {
            gerar(s, &saida, &opcoes).map_err(|e| format!("situação {}: {e}", s.id))?;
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
