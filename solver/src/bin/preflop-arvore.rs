//! Imprime os nós e as folhas da árvore de ações do pré-flop de uma config.
//! Uso: `preflop-arvore preflop/config/6max.json [--nos]` (com `--nos`, uma linha por nó).

use solver_learnpoker::preflop::arvore::{ler_config, montar_arvore, Tipo, TipoPote};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(caminho) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("uso: preflop-arvore <config.json> [--nos]");
        std::process::exit(2);
    };
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let c = ler_config(&raiz.join(caminho)).or_else(|_| ler_config(&PathBuf::from(caminho))).unwrap_or_else(|e| {
        eprintln!("erro: {e}");
        std::process::exit(1);
    });
    let a = montar_arvore(&c).unwrap_or_else(|e| {
        eprintln!("erro: {e}");
        std::process::exit(1);
    });
    let (mut fold, mut allin, mut flop2, mut flop3) = (0, 0, 0, 0);
    let mut por_tipo = [0usize; 4];
    let mut familias = std::collections::BTreeMap::new();
    for f in &a.folhas {
        match &f.tipo {
            Tipo::Fold { .. } => fold += 1,
            Tipo::AllIn { .. } => allin += 1,
            Tipo::Flop { jogadores, pote_tipo, realizacao } => {
                if jogadores.len() == 2 {
                    flop2 += 1;
                } else {
                    flop3 += 1;
                }
                por_tipo[match pote_tipo {
                    TipoPote::Limp => 0,
                    TipoPote::Simples => 1,
                    TipoPote::TresBet => 2,
                    TipoPote::QuatroBet => 3,
                }] += 1;
                for (fam, _) in realizacao {
                    *familias.entry(fam.clone()).or_insert(0) += 1;
                }
            }
        }
    }
    println!("{}: {} nós, {} folhas", c.formato, a.nos.len(), a.folhas.len());
    println!("folhas: fold {fold}, all-in {allin}, flop a 2 {flop2}, flop a 3 {flop3}");
    println!("folhas de flop por pote: limp {}, simples {}, 3-bet {}, 4-bet {}", por_tipo[0], por_tipo[1], por_tipo[2], por_tipo[3]);
    println!("famílias (jogador-folha): {familias:?}");
    if args.iter().any(|a| a == "--nos") {
        for i in 0..a.nos.len() {
            println!("{} {:?}", a.id(i), a.rotulos(i));
        }
    }
}
