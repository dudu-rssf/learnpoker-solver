//! Exporta a solução final do pré-flop em tabelas de ranges.
//!
//! Uso: `preflop-exportar --config preflop/config/6max.json --destino <pasta> [--solucao preflop/saida/6max-final.json]
//! [--saida preflop/saida]`. Grava `<destino>/<formato>.json` (os nós curados e
//! os de open e call com a linha em 3% ou mais; os squeezes curados abaixo disso saem) e
//! `preflop/saida/<formato>-folhas.json` (os ranges de cada folha de flop) e
//! `preflop/saida/<formato>-ev-posicao.json` (EV de cada posição na raiz). Num cenário
//! de isolamento (`6max-iso-HJ.json`), os nomes saem da config e a tabela tem os nós de quem
//! fala depois do limp, com `premissas.limper`.

use solver_learnpoker::preflop::arvore::{ler_config, montar_arvore};
use solver_learnpoker::preflop::equity::{caminho_equity_hu, gravar_atomico, ler_equity_hu};
use solver_learnpoker::preflop::equity3::{caminho_equity3, ler_equity3};
use solver_learnpoker::preflop::exportar::{ev_por_posicao, folhas, limper_da_config, nos_a_exportar, nos_iso, tabela, com_nome_do_arquivo, coldcaller_da_config, nos_squeeze, alcance_da_linha, eh_open_e_call, ALCANCE_MIN_SQUEEZE};
use solver_learnpoker::preflop::pontofixo::{gerar_curados, ler_curados, ler_solucao, nome_da_config};
use std::path::PathBuf;

fn valor(args: &[String], nome: &str) -> Option<String> {
    args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1).cloned())
}

fn sair(msg: &str) -> ! {
    eprintln!("erro: {msg}");
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let config = valor(&args, "--config").unwrap_or_else(|| sair("falta --config"));
    let caminho = if raiz.join(&config).exists() { raiz.join(&config) } else { PathBuf::from(&config) };
    let c = ler_config(&caminho).unwrap_or_else(|e| sair(&e));
    let a = montar_arvore(&c).unwrap_or_else(|e| sair(&e));
    let nome = nome_da_config(&caminho);
    let sol_caminho = valor(&args, "--solucao")
        .map(PathBuf::from)
        .unwrap_or_else(|| raiz.join("preflop/saida").join(format!("{nome}-final.json")));
    let sol = ler_solucao(&sol_caminho).unwrap_or_else(|e| sair(&e));
    let curados_caminho = caminho.with_file_name(format!("nos-curados-{nome}.json"));
    let nos = if c.limper.is_some() {
        nos_iso(&a)
    } else if c.coldcaller.is_some() {
        nos_squeeze(&a)
    } else {
        let curados = if curados_caminho.exists() {
            ler_curados(&a, &curados_caminho).unwrap_or_else(|e| sair(&e))
        } else {
            gerar_curados(&a).iter().map(|id| solver_learnpoker::preflop::arvore::achar_id(&a, id).unwrap()).collect()
        };
        // mais os nós de open e call com a linha em 3% ou mais (e sem os curados abaixo disso)
        nos_a_exportar(&a, &sol.estrategia(), &curados)
    };
    if !c.cenario() {
        // as linhas de open e call mais frequentes, para ver o que o corte de 3% deixa de fora
        let e = sol.estrategia();
        let mut v: Vec<(f64, String)> = (0..a.nos.len())
            .filter(|&i| eh_open_e_call(&a, i))
            .map(|i| (alcance_da_linha(&a, &e, i), a.id(i)))
            .collect();
        v.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap());
        let n = v.iter().filter(|x| x.0 >= ALCANCE_MIN_SQUEEZE).count();
        println!("nós de open e call: {} na árvore, {n} com a linha em 3% ou mais; os mais frequentes:", v.len());
        for (x, id) in v.iter().take(5) {
            println!("  {:.2}% {id}", 100.0 * x);
        }
    }
    let hu = ler_equity_hu(&caminho_equity_hu()).unwrap_or_else(|e| sair(&e));
    let tres = ler_equity3(&caminho_equity3()).ok();
    // o conjunto vem da solução (o laço grava); uma solução de antes dele era sempre de 15 flops por
    // textura. O texto não pode ter "rodada <n>" antes da rodada de verdade: o app lê a primeira.
    if args.iter().any(|a| a == "--flops") {
        eprintln!("aviso: --flops não tem mais efeito (o conjunto de flops vem da solução)");
    }
    let flops = sol.conjunto_flops.clone().unwrap_or_else(|| "15 flops (subconjunto por textura)".into());
    let texto = format!(
        "R medido com o postflop-solver em {flops} por família (árvore padrão; potes de limp com raise 4x), rodada {}{}",
        sol.rodada_da_tabela(),
        if sol.amortecida { ", R amortecido (média das duas últimas)" } else { "" }
    );
    let t = tabela(&a, &sol, &hu, tres.as_ref(), &nos, &texto, limper_da_config(&a)).unwrap_or_else(|e| sair(&e));
    let mut t = com_nome_do_arquivo(t, &nome);
    t.premissas.coldcaller = coldcaller_da_config(&a);
    let pasta_t = valor(&args, "--destino").map(PathBuf::from).unwrap_or_else(|| sair("falta --destino <pasta> (onde gravar a tabela)"));
    let pasta_s = valor(&args, "--saida").map(PathBuf::from).unwrap_or_else(|| raiz.join("preflop/saida"));
    let destino = pasta_t.join(format!("{nome}.json"));
    gravar_atomico(&destino, (serde_json::to_string(&t).unwrap() + "\n").as_bytes()).unwrap_or_else(|e| sair(&e));
    let f = folhas(&a, &sol);
    let destino_f = pasta_s.join(format!("{nome}-folhas.json"));
    gravar_atomico(&destino_f, (serde_json::to_string(&f).unwrap() + "\n").as_bytes()).unwrap_or_else(|e| sair(&e));
    let ev = ev_por_posicao(&a, &sol, &hu, tres.as_ref()).unwrap_or_else(|e| sair(&e));
    let destino_ev = pasta_s.join(format!("{nome}-ev-posicao.json"));
    gravar_atomico(&destino_ev, (serde_json::to_string_pretty(&ev).unwrap() + "\n").as_bytes()).unwrap_or_else(|e| sair(&e));
    for (p, x) in &ev.ev_bb100 {
        println!("  EV {p}: {x:+.1} bb/100");
    }
    println!(
        "  excesso de realização {:+.2} bb/100 (lacuna {:+.2} com o R e {:+.2} com R = 1)",
        ev.excesso_realizacao_bb100, ev.lacuna_com_r_bb100, ev.lacuna_conservacao_bb100
    );
    println!("{}: {} nós em {}; {} folhas em {}", c.formato, t.nos.len(), destino.display(), f.folhas.len(), destino_f.display());
}
