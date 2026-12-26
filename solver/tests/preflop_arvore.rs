//! Árvore de ações do pré-flop: ações por nó, potes nas folhas, limites de jogadores e 9-max.

use solver_learnpoker::preflop::arvore::{
    achar, achar_folha, achar_id, achar_no, ler_config, montar_arvore, Arvore, Filho, Tipo, TipoPote, IP, OOP,
};
use std::path::Path;

fn arvore(nome: &str) -> Arvore {
    let caminho = Path::new(env!("CARGO_MANIFEST_DIR")).join("preflop/config").join(nome);
    montar_arvore(&ler_config(&caminho).unwrap()).unwrap()
}

fn acoes(a: &Arvore, linha: &str, jogador: &str) -> Vec<String> {
    let no = achar_no(a, linha, jogador).unwrap_or_else(|e| panic!("{linha}|{jogador}: {e}"));
    a.rotulos(no)
}

#[test]
fn primeiro_a_entrar() {
    let a = arvore("6max.json");
    assert_eq!(a.nos[0].linha, "");
    assert_eq!(a.config.posicoes[a.nos[0].jogador], "UTG");
    assert_eq!(acoes(&a, "", "UTG"), ["fold", "raise 2.5"]);
    assert_eq!(acoes(&a, "", "HJ"), ["fold", "raise 2.5"]);
    assert_eq!(acoes(&a, "", "BTN"), ["fold", "raise 2.5"]);
    assert_eq!(acoes(&a, "", "SB"), ["fold", "limp 1.0", "raise 3.0"]);
}

#[test]
fn blind_contra_blind() {
    let a = arvore("6max.json");
    assert_eq!(acoes(&a, "SB limp", "BB"), ["check", "raise 3.5"]);
    assert_eq!(acoes(&a, "SB raise 3.0", "BB"), ["fold", "call", "raise 9.0"]);
    assert_eq!(acoes(&a, "SB limp, BB raise 3.5", "SB"), ["fold", "call", "raise 13.0"]);
    assert_eq!(acoes(&a, "SB limp, BB raise 3.5, SB raise 13.0", "BB"), ["fold", "call", "raise 28.0"]);
    assert_eq!(acoes(&a, "SB limp, BB raise 3.5, SB raise 13.0, BB raise 28.0", "SB"), ["fold", "call", "allin 100.0"]);
    assert_eq!(acoes(&a, "SB raise 3.0, BB raise 9.0", "SB"), ["fold", "call", "raise 24.0"]);
    assert_eq!(acoes(&a, "SB raise 3.0, BB raise 9.0, SB raise 24.0", "BB"), ["fold", "call", "allin 100.0"]);
    assert_eq!(acoes(&a, "SB raise 3.0, BB raise 9.0, SB raise 24.0, BB allin", "SB"), ["fold", "call"]);
}

#[test]
fn squeeze() {
    let a = arvore("6max.json");
    assert_eq!(acoes(&a, "UTG raise 2.5, HJ call", "CO"), ["fold", "call", "raise 11.0"]);
    assert_eq!(acoes(&a, "UTG raise 2.5, HJ call, CO call", "BTN"), ["fold", "raise 13.5"]);
    assert_eq!(acoes(&a, "UTG raise 2.5, HJ call, CO call", "SB"), ["fold", "raise 15.0"]);
    assert_eq!(acoes(&a, "UTG raise 2.5, HJ call, CO call", "BB"), ["fold", "raise 15.0"]);
    // 4-bet contra squeeze: 27 bb; quem pagou o open também pode
    assert_eq!(acoes(&a, "UTG raise 2.5, HJ call, BTN raise 11.0", "UTG"), ["fold", "call", "raise 27.0"]);
    assert_eq!(acoes(&a, "UTG raise 2.5, HJ call, BTN raise 11.0", "HJ"), ["fold", "call", "raise 27.0"]);
    // contra o 4-bet, só quem deu o squeeze decide; quem pagou o open só tem fold
    assert_eq!(acoes(&a, "UTG raise 2.5, HJ call, BTN raise 11.0, UTG raise 27.0", "HJ"), ["fold"]);
    assert_eq!(acoes(&a, "UTG raise 2.5, HJ call, BTN raise 11.0, UTG raise 27.0", "BTN"), ["fold", "call", "allin 100.0"]);
}

#[test]
fn pote_3bet_heads_up() {
    let a = arvore("6max.json");
    assert_eq!(acoes(&a, "CO raise 2.5, BTN raise 8.5", "SB"), ["fold", "raise 23.0"]);
    assert_eq!(acoes(&a, "CO raise 2.5, BTN raise 8.5", "BB"), ["fold", "raise 23.0"]);
    assert_eq!(acoes(&a, "CO raise 2.5, BTN raise 8.5", "CO"), ["fold", "call", "raise 23.0"]);
    assert_eq!(acoes(&a, "CO raise 2.5", "BB"), ["fold", "call", "raise 10.0"]);
    assert_eq!(acoes(&a, "UTG raise 2.5, HJ call, BTN raise 11.0, SB fold, BB fold, UTG call", "HJ"), ["fold"]);
    // cold 4-bet: o opener só tem fold; quem deu o 3-bet decide
    assert_eq!(acoes(&a, "CO raise 2.5, BTN raise 8.5, BB raise 23.0", "CO"), ["fold"]);
    assert_eq!(acoes(&a, "CO raise 2.5, BTN raise 8.5, BB raise 23.0", "BTN"), ["fold", "call", "allin 100.0"]);
}

fn folha<'a>(a: &'a Arvore, linha: &str) -> &'a solver_learnpoker::preflop::arvore::Folha {
    &a.folhas[achar_folha(a, linha).unwrap_or_else(|e| panic!("{linha}: {e}"))]
}

#[test]
fn potes_nas_folhas() {
    let a = arvore("6max.json");
    let f = folha(&a, "UTG raise 2.5, BB call");
    assert_eq!(f.pote, 55);
    assert_eq!(f.familia(), Some("F1"));
    assert_eq!(a.stack - f.investido[a.posicao("UTG").unwrap()], 975);
    let Tipo::Flop { jogadores, pote_tipo, realizacao } = &f.tipo else { panic!("{f:?}") };
    assert_eq!(pote_tipo, &TipoPote::Simples);
    assert_eq!(jogadores, &[a.posicao("BB").unwrap(), a.posicao("UTG").unwrap()]);
    assert_eq!(realizacao, &[("F1".to_string(), OOP), ("F1".to_string(), IP)]);

    let f = folha(&a, "BTN raise 2.5, BB raise 10.0, BTN call");
    assert_eq!((f.pote, f.familia()), (205, Some("T1")));
    assert_eq!(a.stack - f.investido[a.posicao("BTN").unwrap()], 900);

    let f = folha(&a, "SB limp, BB check");
    assert_eq!((f.pote, f.familia()), (20, Some("F8")));
    let f = folha(&a, "SB raise 3.0, BB call");
    assert_eq!((f.pote, f.familia()), (60, Some("F5")));
    let f = folha(&a, "SB limp, BB raise 3.5, SB call");
    assert_eq!((f.pote, f.familia()), (70, Some("F9")));

    let f = folha(&a, "UTG raise 2.5, HJ call, BB call");
    assert_eq!(f.pote, 80);
    let Tipo::Flop { jogadores, realizacao, .. } = &f.tipo else { panic!() };
    assert_eq!(jogadores.len(), 3);
    // BB contra o UTG (F1, OOP); UTG contra o HJ que tem posição (F7, OOP); HJ contra o UTG (F7, IP)
    assert_eq!(
        realizacao,
        &[("F1".to_string(), OOP), ("F7".to_string(), OOP), ("F7".to_string(), IP)]
    );

    let f = folha(&a, "CO raise 2.5, BTN raise 8.5, CO raise 23.0, BTN allin, CO call");
    assert_eq!(f.pote, 2015);
    assert!(matches!(f.tipo, Tipo::AllIn { .. }));

    let f = folha(&a, "UTG raise 2.5");
    assert_eq!(f.pote, 40);
    assert_eq!(f.tipo, Tipo::Fold { vencedor: a.posicao("UTG").unwrap() });

    // famílias de 3-bet e 4-bet
    assert_eq!(folha(&a, "UTG raise 2.5, BB raise 10.0, UTG call").familia(), Some("T3"));
    assert_eq!(folha(&a, "BTN raise 2.5, SB raise 10.0, BTN call").familia(), Some("T2"));
    assert_eq!(folha(&a, "CO raise 2.5, BTN raise 8.5, CO call").familia(), Some("T4"));
    assert_eq!(folha(&a, "UTG raise 2.5, CO raise 8.5, UTG call").familia(), Some("T5"));
    assert_eq!(folha(&a, "SB raise 3.0, BB raise 9.0, SB call").familia(), Some("T6"));
    assert_eq!(folha(&a, "BTN raise 2.5, BB raise 10.0, BTN raise 23.0, BB call").familia(), Some("Q1"));
    assert_eq!(folha(&a, "CO raise 2.5, BTN raise 8.5, CO raise 23.0, BTN call").familia(), Some("Q2"));
    assert_eq!(folha(&a, "SB raise 3.0, BB raise 9.0, SB raise 24.0, BB call").familia(), Some("Q3"));
    assert_eq!(folha(&a, "CO raise 2.5, BTN call").familia(), Some("F6"));
    assert_eq!(folha(&a, "HJ raise 2.5, CO call").familia(), Some("F7"));
}

#[test]
fn nenhuma_folha_passa_do_limite() {
    for nome in ["6max.json", "9max.json"] {
        let a = arvore(nome);
        let mut por_tipo = [0usize; 3];
        for f in &a.folhas {
            match &f.tipo {
                Tipo::Flop { jogadores, pote_tipo, .. } => {
                    let max = match pote_tipo {
                        TipoPote::Limp | TipoPote::Simples => 3,
                        _ => 2,
                    };
                    assert!(jogadores.len() <= max && jogadores.len() >= 2, "{}: {}", f.linha, jogadores.len());
                    assert_eq!(f.pote, f.investido.iter().sum::<i32>());
                    por_tipo[2] += 1;
                }
                Tipo::AllIn { jogadores } => {
                    assert_eq!(jogadores.len(), 2, "{}", f.linha);
                    por_tipo[1] += 1;
                }
                Tipo::Fold { .. } => por_tipo[0] += 1,
            }
        }
        assert!(por_tipo.iter().all(|&n| n > 0));
        println!("{nome}: {} nós, {} folhas (fold {}, all-in {}, flop {})", a.nos.len(), a.folhas.len(), por_tipo[0], por_tipo[1], por_tipo[2]);
    }
}

#[test]
fn pushfold_10bb() {
    let a = arvore("teste-hu-pushfold-10bb.json");
    assert_eq!(a.nos.len(), 2);
    assert_eq!(a.folhas.len(), 3);
    assert_eq!(a.rotulos(0), ["fold", "allin 10.0"]);
    assert_eq!(acoes(&a, "SB allin", "BB"), ["fold", "call"]);
    assert_eq!(folha(&a, "SB allin, BB call").pote, 200);
}

/// O 9-max depois de UTG, UTG+1 e MP darem fold é o 6-max com o LJ no lugar do UTG.
#[test]
fn nove_isomorfo() {
    let seis = arvore("6max.json");
    let nove = arvore("9max.json");
    let inicio = achar(&nove, "UTG fold, UTG+1 fold, MP fold").unwrap();
    assert_eq!(nove.config.posicoes[nove.nos[inicio].jogador], "LJ");
    let mapa = |p: usize| p + 3; // 6-max -> 9-max
    fn comparar(s: &Arvore, n: &Arvore, fs: Filho, fn_: Filho, mapa: &dyn Fn(usize) -> usize) {
        match (fs, fn_) {
            (Filho::No(i), Filho::No(j)) => {
                let (a, b) = (&s.nos[i], &n.nos[j]);
                assert_eq!(mapa(a.jogador), b.jogador, "{}", a.linha);
                assert_eq!(s.rotulos(i), n.rotulos(j), "{}", a.linha);
                for (x, y) in a.filhos.iter().zip(&b.filhos) {
                    comparar(s, n, *x, *y, mapa);
                }
            }
            (Filho::Folha(i), Filho::Folha(j)) => {
                let (a, b) = (&s.folhas[i], &n.folhas[j]);
                assert_eq!(a.pote, b.pote, "{}", a.linha);
                for p in 0..6 {
                    assert_eq!(a.investido[p], b.investido[mapa(p)], "{}", a.linha);
                }
                match (&a.tipo, &b.tipo) {
                    (Tipo::Fold { vencedor: x }, Tipo::Fold { vencedor: y }) => assert_eq!(mapa(*x), *y),
                    (Tipo::AllIn { jogadores: x }, Tipo::AllIn { jogadores: y }) => {
                        assert_eq!(x.iter().map(|&p| mapa(p)).collect::<Vec<_>>(), *y)
                    }
                    (
                        Tipo::Flop { jogadores: x, realizacao: rx, pote_tipo: tx },
                        Tipo::Flop { jogadores: y, realizacao: ry, pote_tipo: ty },
                    ) => {
                        assert_eq!(x.iter().map(|&p| mapa(p)).collect::<Vec<_>>(), *y);
                        assert_eq!((rx, tx), (ry, ty), "{}", a.linha);
                    }
                    outro => panic!("{}: {outro:?}", a.linha),
                }
            }
            outro => panic!("estrutura diferente: {outro:?}"),
        }
    }
    comparar(&seis, &nove, Filho::No(0), Filho::No(inicio), &mapa);
}

#[test]
fn achar_linha() {
    let a = arvore("6max.json");
    let no = achar_no(&a, "UTG raise 2.5", "BB").unwrap();
    assert_eq!(a.id(no), "6max:UTG raise 2.5|BB");
    assert_eq!(achar_id(&a, "6max:UTG raise 2.5|BB").unwrap(), no);
    // folds explícitos e implícitos dão o mesmo nó
    assert_eq!(achar_no(&a, "UTG raise 2.5, HJ fold, CO fold, BTN fold, SB fold", "BB").unwrap(), no);
    assert_eq!(achar(&a, "UTG raise 2.5, HJ fold, CO fold, BTN fold, SB fold"), Some(no));
    assert!(achar_no(&a, "UTG raise 3.0", "BB").is_err());
    assert!(achar_no(&a, "UTG raise 2.5, BB call", "HJ").is_err());
    assert!(achar_id(&a, "9max:UTG raise 2.5|BB").is_err());
    // aceita "allin" sem valor e "raise 2.50"
    assert!(achar_folha(&a, "CO raise 2.50, BTN raise 8.5, CO raise 23.0, BTN allin, CO call").is_ok());
    // a linha do nó não tem os folds
    let no = achar_no(&a, "UTG fold, HJ raise 2.5, CO fold, BTN call", "SB").unwrap();
    assert_eq!(a.nos[no].linha, "HJ raise 2.5, BTN call");
}
