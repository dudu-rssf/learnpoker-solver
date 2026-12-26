use postflop_solver::PostFlopGame;
use serde_json::json;
use solver_learnpoker::acoes::{ir_para, listar_nos, rotulo};
use solver_learnpoker::jogo::{montar, resolver};
use solver_learnpoker::situacao::{ler_situacao, Situacao};
use std::path::Path;

fn exemplo(nome: &str) -> Situacao {
    ler_situacao(Path::new(&format!("situacoes/{nome}.json"))).unwrap()
}

/// Flop pequeno (pote 3-betado) com a árvore padrão.
fn flop_pequeno() -> Situacao {
    serde_json::from_value(json!({
        "id": "flop", "trilha": "teste", "nivel": 4, "conceitos": ["c-bet"],
        "formato": "6max", "oop": "SB", "ip": "BTN", "historico": [],
        "pote_bb": 22, "stack_bb": 89, "board": "Qs7h3d",
        "ranges": { "oop": "JJ-99,AQs-AJs", "ip": "TT+,AQs+" }, "explicacao": "Teste."
    }))
    .unwrap()
}

fn caminho(tokens: &[&str]) -> Vec<String> {
    tokens.iter().map(|t| t.to_string()).collect()
}

fn opcoes(jogo: &PostFlopGame) -> Vec<String> {
    jogo.available_actions().iter().map(rotulo).collect()
}

#[test]
fn rotulos_do_river() {
    let mut jogo = montar(&exemplo("exemplo-river-raise")).unwrap();
    assert_eq!(opcoes(&jogo), ["check", "bet 5.0", "allin 30.0"]);
    ir_para(&mut jogo, &caminho(&["bet 5.0"])).unwrap();
    assert_eq!(opcoes(&jogo), ["fold", "call", "raise 15.0", "allin 30.0"]);
}

#[test]
fn raise_e_total_na_rua() {
    let mut jogo = montar(&exemplo("exemplo-river-raise")).unwrap();
    ir_para(&mut jogo, &caminho(&["bet 5.0", "raise 15.0", "call"])).unwrap();
    assert!(jogo.is_terminal_node());
    assert_eq!(jogo.total_bet_amount(), [150, 150]);
    let pote = jogo.tree_config().starting_pot + jogo.total_bet_amount().iter().sum::<i32>();
    assert_eq!(pote, 400);
}

#[test]
fn caminho_invalido() {
    let mut jogo = montar(&exemplo("exemplo-river-raise")).unwrap();
    let erro = ir_para(&mut jogo, &caminho(&["bet 7.0"])).unwrap_err();
    assert!(erro.contains("bet 7.0") && erro.contains("bet 5.0"), "{erro}");
    // depois do fim da mão não há o que jogar
    let erro = ir_para(&mut jogo, &caminho(&["check", "check", "check"])).unwrap_err();
    assert!(erro.contains("\"check\""), "{erro}");
}

#[test]
fn carta_no_no_de_chance() {
    let mut jogo = montar(&flop_pequeno()).unwrap();
    ir_para(&mut jogo, &caminho(&["check", "check", "2c"])).unwrap();
    assert_eq!(jogo.current_board().len(), 4);
    assert!(!jogo.is_chance_node());
    // carta que já está no board e ação onde se espera carta
    for errado in ["Qs", "check"] {
        let erro = ir_para(&mut jogo, &caminho(&["check", "check", errado])).unwrap_err();
        assert!(erro.contains(errado) && erro.contains("2c"), "{erro}");
    }
}

#[test]
fn exemplo_river_confere_teoria() {
    let s = exemplo("exemplo-river");
    let mut jogo = montar(&s).unwrap();
    assert!(resolver(&mut jogo, &s) <= 0.003 * 1000.0);
}

#[test]
fn listar_flop() {
    let mut jogo = montar(&flop_pequeno()).unwrap();
    let raiz = opcoes(&jogo);
    assert!(raiz.contains(&"check".to_string()) && raiz.contains(&"bet 16.5".to_string()), "{raiz:?}");
    let mut esperado = vec![Vec::new()];
    esperado.extend(raiz.into_iter().map(|a| vec![a]));
    assert_eq!(listar_nos(&mut jogo, 1), esperado);
    // mais fundo: continua só na rua inicial (check, check já é o turn) e volta à raiz
    let fundo = listar_nos(&mut jogo, 3);
    assert!(fundo.len() > esperado.len());
    assert!(!fundo.contains(&caminho(&["check", "check"])), "{fundo:?}");
    assert!(jogo.history().is_empty());
}

#[test]
fn conferir_precisao_recusa_acima_de_0_3_pct_do_pote() {
    use solver_learnpoker::jogo::conferir_precisao;
    // pote de 100 bb = 1000 fichas: 0,3% são 3 fichas
    assert_eq!(conferir_precisao(3.0, 1000), Ok(0.3));
    assert_eq!(conferir_precisao(0.0, 1000), Ok(0.0));
    let erro = conferir_precisao(3.01, 1000).unwrap_err();
    assert!(erro.contains("0.301") && erro.contains("0.3%"), "{erro}");
    assert!(conferir_precisao(f32::NAN, 1000).is_err());
    assert!(conferir_precisao(f32::INFINITY, 1000).is_err());
}
