use postflop_solver::{holes_to_strings, PostFlopGame};
use solver_learnpoker::extrair::{extrair, MaoNoPonto, Ponto};
use solver_learnpoker::jogo::{montar, resolver};
use solver_learnpoker::situacao::{ler_situacao, Situacao};
use std::path::Path;

/// River de brinquedo: pote 100 bb, stack 100 bb, OOP só QQ (dá check), IP KK e 65s com
/// aposta só do pote (que é all-in). Sem rake.
///
/// Resolvido com exploitability de 0,03% do pote, não com os 0,3% padrão: com o padrão o QQ
/// paga 50,7% e o all-in do 65s sai -1,42 bb, ruído de convergência maior que a tolerância
/// de 1 bb dos testes da convenção de EV.
fn exemplo_river() -> Situacao {
    let mut s = ler_situacao(Path::new("situacoes/exemplo-river.json")).unwrap();
    s.precisao = 0.0003;
    s
}

fn resolvido(s: &Situacao) -> PostFlopGame {
    let mut jogo = montar(s).unwrap();
    resolver(&mut jogo, s);
    jogo
}

fn caminho(tokens: &[&str]) -> Vec<String> {
    tokens.iter().map(|t| t.to_string()).collect()
}

fn ev(mao: &MaoNoPonto, rotulo: &str) -> f64 {
    opcao(mao, rotulo).ev_bb
}

fn opcao<'a>(mao: &'a MaoNoPonto, rotulo: &str) -> &'a solver_learnpoker::extrair::OpcaoMao {
    mao.opcoes
        .iter()
        .find(|o| o.rotulo == rotulo)
        .unwrap_or_else(|| panic!("{} sem a opção \"{rotulo}\": {:?}", mao.mao, mao.opcoes))
}

fn perto(obtido: f64, esperado: f64, tol: f64, o_que: &str) {
    assert!((obtido - esperado).abs() <= tol, "{o_que}: obtido {obtido}, esperado {esperado} ± {tol}");
}

fn reis(p: &Ponto) -> Vec<&MaoNoPonto> {
    p.maos.iter().filter(|m| m.mao.starts_with('K') && m.mao[2..].starts_with('K')).collect()
}

fn e_65s(m: &MaoNoPonto) -> bool {
    let b = m.mao.as_bytes();
    b[0] == b'6' && b[2] == b'5' && b[1] == b[3]
}

#[test]
fn ip_depois_do_check() {
    let mut jogo = resolvido(&exemplo_river());
    let p = extrair(&mut jogo, &caminho(&["check"])).unwrap();
    assert_eq!(p.jogador, 1);
    assert_eq!(p.caminho, caminho(&["check"]));

    let kk = reis(&p);
    assert_eq!(kk.len(), 3, "KK sem o Ks do board: {:?}", p.maos.iter().map(|m| &m.mao).collect::<Vec<_>>());
    for m in kk {
        let rotulos: Vec<&str> = m.opcoes.iter().map(|o| o.rotulo.as_str()).collect();
        assert_eq!(rotulos, ["check", "allin 100.0"], "{}", m.mao);
        // check: ganha o pote de 100 bb sem pôr mais nada
        perto(ev(m, "check"), 100.0, 0.5, &format!("{} check", m.mao));
        // all-in: QQ larga metade (leva 100) e paga metade (leva 300, pôs 100)
        perto(ev(m, "allin 100.0"), 150.0, 1.0, &format!("{} allin", m.mao));
        assert!(opcao(m, "allin 100.0").freq >= 0.99, "{} {:?}", m.mao, m.opcoes);
    }

    let blefes: Vec<&MaoNoPonto> = p.maos.iter().filter(|m| e_65s(m)).collect();
    assert_eq!(blefes.len(), 4);
    for m in blefes {
        // indiferente: perde no showdown (0) ou blefa com EV 0 contra QQ que paga metade
        perto(ev(m, "check"), 0.0, 1.0, &format!("{} check", m.mao));
        perto(ev(m, "allin 100.0"), 0.0, 1.0, &format!("{} allin", m.mao));
    }
}

#[test]
fn oop_contra_allin() {
    let mut jogo = resolvido(&exemplo_river());
    let p = extrair(&mut jogo, &caminho(&["check", "allin 100.0"])).unwrap();
    assert_eq!(p.jogador, 0);
    assert_eq!(p.maos.len(), 3, "QQ sem o Qh do board");
    for m in &p.maos {
        let rotulos: Vec<&str> = m.opcoes.iter().map(|o| o.rotulo.as_str()).collect();
        assert_eq!(rotulos, ["fold", "call"], "{}", m.mao);
        assert_eq!(ev(m, "fold"), 0.0, "{}", m.mao);
        // bluff-catcher indiferente: 2/3 contra KK (-100) e 1/3 contra 65s (+200)
        perto(ev(m, "call"), 0.0, 1.0, &format!("{} call", m.mao));
        let soma: f64 = m.opcoes.iter().map(|o| o.freq).sum();
        perto(soma, 1.0, 1e-4, &format!("{} soma das freq", m.mao));
    }
}

#[test]
fn com_rake() {
    let mut s = exemplo_river();
    s.rake.taxa = 0.05;
    s.rake.teto_bb = 1000.0;
    let mut jogo = resolvido(&s);
    let p = extrair(&mut jogo, &caminho(&["check"])).unwrap();
    let kk = reis(&p);
    assert_eq!(kk.len(), 3);
    for m in kk {
        // ganha o pote de 100 bb menos 5% de rake
        perto(ev(m, "check"), 95.0, 0.5, &format!("{} check com rake", m.mao));
    }
    // rake padrão (5% com teto de 3 bb): o teto vale e o KK leva 97 bb
    s.rake.teto_bb = 3.0;
    let mut jogo = resolvido(&s);
    let p = extrair(&mut jogo, &caminho(&["check"])).unwrap();
    for m in reis(&p) {
        perto(ev(m, "check"), 97.0, 0.5, &format!("{} check com teto de rake", m.mao));
    }
}

#[test]
fn alcance_e_board() {
    let mut jogo = resolvido(&exemplo_river());
    let p = extrair(&mut jogo, &caminho(&["check", "allin 100.0"])).unwrap();
    assert_eq!(p.pote_inicio_rua_bb, 100.0);
    assert_eq!(p.aposta_rua_bb, [0.0, 100.0]);
    assert_eq!(p.stack_inicio_rua_bb, [100.0, 100.0]);
    assert_eq!(p.board, "KsQh7d4c2s");
    for m in &p.maos {
        assert!((0.0..=1.0).contains(&m.alcance), "{} alcance {}", m.mao, m.alcance);
    }
    // QQ só tem check na raiz: chega inteiro ao ponto
    for m in &p.maos {
        perto(m.alcance, 1.0, 1e-6, &format!("{} alcance", m.mao));
    }
    // 65s chega ao ponto do IP inteiro (OOP só deu check)
    let ip = extrair(&mut jogo, &caminho(&["check"])).unwrap();
    for m in &ip.maos {
        perto(m.alcance, 1.0, 1e-6, &format!("{} alcance do IP", m.mao));
    }
}

#[test]
fn mao_que_colide_nao_aparece() {
    let mut jogo = resolvido(&exemplo_river());
    for c in [caminho(&["check"]), caminho(&["check", "allin 100.0"])] {
        let p = extrair(&mut jogo, &c).unwrap();
        for m in &p.maos {
            for i in (0..p.board.len()).step_by(2) {
                assert!(!m.mao.contains(&p.board[i..i + 2]), "{} colide com o board {}", m.mao, p.board);
            }
        }
    }

    // turn com river dado pelo caminho: o Kh do river tira KhKd e KhKc do IP
    let p = extrair(&mut jogo_de_turn(""), &caminho(&["check", "check", "Kh", "check"])).unwrap();
    assert_eq!(p.board, "KsQh7d4cKh");
    assert_eq!(p.jogador, 1);
    let maos: Vec<&str> = p.maos.iter().map(|m| m.mao.as_str()).collect();
    assert!(maos.iter().all(|m| !m.contains("Kh")), "{maos:?}");
    assert!(maos.contains(&"KdKc"), "{maos:?}");
    for m in &p.maos {
        assert!((0.0..=1.0).contains(&m.alcance), "{} alcance {}", m.mao, m.alcance);
    }
}

/// O exemplo com o board no turn e estes tamanhos de aposta do IP no turn.
fn jogo_de_turn(apostas_ip_turn: &str) -> PostFlopGame {
    let mut s = exemplo_river();
    s.board = "KsQh7d4c".to_string();
    s.arvore.turn.ip.apostas = apostas_ip_turn.to_string();
    resolvido(&s)
}

#[test]
fn pote_e_apostas_por_rua() {
    let mut jogo = jogo_de_turn("50%");
    // no meio do turn: o IP apostou 50 bb nesta rua
    let p = extrair(&mut jogo, &caminho(&["check", "bet 50.0"])).unwrap();
    assert_eq!(p.jogador, 0);
    assert_eq!(p.board, "KsQh7d4c");
    assert_eq!(p.pote_inicio_rua_bb, 100.0);
    assert_eq!(p.aposta_rua_bb, [0.0, 50.0]);
    assert_eq!(p.stack_inicio_rua_bb, [100.0, 100.0]);
    // no river depois de bet e call no turn: pote 200, stacks 50, nada apostado na rua
    let p = extrair(&mut jogo, &caminho(&["check", "bet 50.0", "call", "2s"])).unwrap();
    assert_eq!(p.jogador, 0);
    assert_eq!(p.board, "KsQh7d4c2s");
    assert_eq!(p.pote_inicio_rua_bb, 200.0);
    assert_eq!(p.aposta_rua_bb, [0.0, 0.0]);
    assert_eq!(p.stack_inicio_rua_bb, [50.0, 50.0]);
    let p = extrair(&mut jogo, &caminho(&["check", "bet 50.0", "call", "2s", "check", "allin 50.0"])).unwrap();
    assert_eq!(p.pote_inicio_rua_bb, 200.0);
    assert_eq!(p.aposta_rua_bb, [0.0, 50.0]);
    assert_eq!(p.stack_inicio_rua_bb, [50.0, 50.0]);
    assert_eq!(p.maos.len(), 3, "QQ chega ao river");
    // conta direta do call do QQ contra o range do IP que chega ao all-in: pote final 300 bb,
    // o QQ põe mais 50; ganha do 65s (leva 300) e perde do KK (leva 0)
    let pesos = jogo.weights(1);
    let ip = holes_to_strings(jogo.private_cards(1)).unwrap();
    let peso_de = |reis: bool| -> f64 {
        ip.iter().zip(pesos).filter(|(m, _)| m.starts_with('K') == reis).map(|(_, &w)| f64::from(w)).sum()
    };
    let (kk, blefe) = (peso_de(true), peso_de(false));
    assert!(kk > 0.0 && blefe > 0.0, "KK {kk}, 65s {blefe}");
    let call_esperado = (blefe * 250.0 - kk * 50.0) / (kk + blefe);
    for m in &p.maos {
        assert_eq!(ev(m, "fold"), 0.0, "{}", m.mao);
        perto(ev(m, "call"), call_esperado, 0.05, &format!("{} call no river", m.mao));
    }
}

#[test]
fn no_que_nao_e_de_decisao() {
    let mut jogo = resolvido(&exemplo_river());
    let erro = extrair(&mut jogo, &caminho(&["check", "check"])).unwrap_err();
    assert!(erro.contains("decisão"), "{erro}");
    let erro = extrair(&mut jogo, &caminho(&["bet 5.0"])).unwrap_err();
    assert!(erro.contains("bet 5.0"), "{erro}");
}
