use serde_json::{json, Value};
use solver_learnpoker::situacao::{fichas, ler_situacao, Situacao};
use std::path::Path;

/// Situação mínima válida (flop), sem nenhum campo que tem padrão.
fn minima() -> Value {
    json!({
        "id": "teste", "trilha": "teste", "nivel": 4, "conceitos": ["c-bet"],
        "formato": "6max", "oop": "BB", "ip": "BTN", "historico": [],
        "pote_bb": 5.5, "stack_bb": 97.5, "board": "Kh7d2c",
        "ranges": { "oop": "QQ", "ip": "KK" }, "explicacao": "Teste."
    })
}

fn ler(nome: &str, v: &Value) -> Result<Situacao, String> {
    let caminho = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{nome}.json"));
    std::fs::write(&caminho, v.to_string()).unwrap();
    ler_situacao(&caminho)
}

/// Troca um campo da situação mínima e devolve o resultado da leitura.
fn com(nome: &str, campo: &str, valor: Value) -> Result<Situacao, String> {
    let mut v = minima();
    v[campo] = valor;
    ler(nome, &v)
}

fn recusa(nome: &str, campo: &str, valor: Value, trecho: &str) {
    let erro = com(nome, campo, valor.clone()).expect_err(&format!("{campo} = {valor} deveria ser recusado"));
    assert!(erro.starts_with("situação teste: "), "prefixo errado: {erro}");
    assert!(erro.contains(trecho), "{campo} = {valor}: esperava \"{trecho}\" em: {erro}");
}

#[test]
fn le_exemplo_river() {
    let s = ler_situacao(Path::new("situacoes/exemplo-river.json")).unwrap();
    assert_eq!(s.pote_bb, 100.0);
    assert_eq!(s.stack_bb, 100.0);
    assert_eq!(s.board, "KsQh7d4c2s");
    assert_eq!(s.rake.taxa, 0.0);
    assert_eq!(s.ranges.oop, "QQ");
    assert_eq!(s.ranges.ip, "KK,65s:0.75");
    assert_eq!(s.arvore.river.ip.apostas, "100%");
    assert_eq!(s.arvore.river.oop.apostas, "");
    assert!(s.historico.is_empty());
}

#[test]
fn aplica_padroes() {
    let s = ler("padroes", &minima()).unwrap();
    assert_eq!(s.arvore.flop.oop.apostas, "33%, 75%");
    assert_eq!(s.arvore.flop.ip.apostas, "33%, 75%");
    assert_eq!(s.arvore.turn.ip.apostas, "66%");
    assert_eq!(s.arvore.river.ip.apostas, "75%");
    assert_eq!(s.arvore.river.oop.aumentos, "3x");
    assert_eq!(s.rake.taxa, 0.05);
    assert_eq!(s.rake.teto_bb, 3.0);
    assert_eq!(s.precisao, 0.003);
    assert!(s.pontos.is_empty());
    assert!(!s.ranges_provisorios);
    assert_eq!(s.licao, None);
}

#[test]
fn recusa_duas_casas() {
    recusa("casas-pote", "pote_bb", json!(5.55), "uma casa decimal");
    recusa("casas-stack", "stack_bb", json!(97.45), "uma casa decimal");
    let historico = json!([{ "rua": "preflop", "acoes": [{ "texto": "BTN raise", "bb": 2.25 }] }]);
    recusa("casas-historico", "historico", historico, "uma casa decimal");
    assert_eq!(fichas(2.5), Ok(25));
    assert_eq!(fichas(97.5), Ok(975));
    assert_eq!(fichas(0.3), Ok(3));
    assert!(fichas(5.55).is_err());
}

#[test]
fn recusa_board_invalido() {
    for (i, board) in ["Kh7d", "KhKh7d", "Kh7d2c5s9h3c", "Kh7d2", "Kh7d2x", ""].iter().enumerate() {
        recusa(&format!("board-{i}"), "board", json!(board), "board");
    }
}

#[test]
fn recusa_range_invalido() {
    recusa("range-ordem", "ranges", json!({ "oop": "22-99", "ip": "KK" }), "range");
    recusa("range-ip", "ranges", json!({ "oop": "QQ", "ip": "XY" }), "range");
    recusa("range-vazio", "ranges", json!({ "oop": "", "ip": "KK" }), "range");
}

#[test]
fn confere_o_historico() {
    let rua = |r: &str| json!({ "rua": r, "acoes": [{ "texto": "check" }] });
    let (pre, flop, turn) = (rua("preflop"), rua("flop"), rua("turn"));
    // termina na rua anterior à do board
    assert!(com("h-flop", "historico", json!([pre])).is_ok());
    let mut v = minima();
    v["board"] = json!("Kh7d2c5s");
    v["historico"] = json!([pre, flop]);
    assert!(ler("h-turn", &v).is_ok());
    v["board"] = json!("Kh7d2c5s9h");
    v["historico"] = json!([pre, flop, turn]);
    assert!(ler("h-river", &v).is_ok());
    // river sem a rua do turn
    v["historico"] = json!([pre, flop]);
    assert!(ler("h-curto", &v).unwrap_err().contains("historico"));
    // fora de ordem, sem preflop, passando da rua do board, rua desconhecida
    v["historico"] = json!([pre, turn, flop]);
    assert!(ler("h-ordem", &v).unwrap_err().contains("historico"));
    recusa("h-sem-pre", "historico", json!([flop]), "historico");
    recusa("h-longo", "historico", json!([pre, flop]), "historico");
    recusa("h-rua", "historico", json!([rua("river")]), "historico");
}

#[test]
fn recusa_carta_de_ponto_no_board() {
    recusa("ponto-board", "pontos", json!([["check", "check", "Kh"]]), "Kh");
    recusa("ponto-repetida", "pontos", json!([["check", "check", "5s", "check", "5s"]]), "5s");
    // a mesma carta em pontos diferentes vale
    assert!(com("ponto-ok", "pontos", json!([["check", "check", "5s"], ["5s"]])).is_ok());
}

#[test]
fn recusa_formato_e_posicoes() {
    recusa("formato", "formato", json!("7max"), "formato");
    recusa("iguais", "oop", json!("BTN"), "BTN");
    recusa("posicao", "ip", json!("MP"), "MP");
    let mut v = minima();
    v["formato"] = json!("9max");
    v["ip"] = json!("MP");
    assert!(ler("posicao-9max", &v).is_ok());
}

#[test]
fn erro_de_json_cita_o_arquivo() {
    let erro = ler("sem-board", &json!({ "id": "x" })).unwrap_err();
    assert!(erro.starts_with("situação sem-board: "), "{erro}");
}

#[test]
fn limiares_da_arvore() {
    let s = ler("limiares-padrao", &minima()).unwrap();
    assert_eq!((s.arvore.limiar_allin, s.arvore.forcar_allin, s.arvore.fusao), (1.5, 0.15, 0.1));
    let s = ler_situacao(Path::new("situacoes/exemplo-river.json")).unwrap();
    assert_eq!((s.arvore.limiar_allin, s.arvore.forcar_allin, s.arvore.fusao), (0.0, 0.0, 0.0));
    // árvore escrita no arquivo, sem os limiares
    let t = json!({ "apostas": "50%", "aumentos": "" });
    let rua = json!({ "oop": t, "ip": t });
    let arvore = json!({ "flop": rua, "turn": rua, "river": rua });
    let s = com("limiares-omitidos", "arvore", arvore.clone()).unwrap();
    assert_eq!((s.arvore.limiar_allin, s.arvore.forcar_allin, s.arvore.fusao), (1.5, 0.15, 0.1));
    for campo in ["limiar_allin", "forcar_allin", "fusao"] {
        let mut a = arvore.clone();
        a[campo] = json!(-0.1);
        recusa(&format!("negativo-{campo}"), "arvore", a, campo);
    }
}

#[test]
fn recusa_campo_desconhecido() {
    let t = json!({ "apostas": "50%", "aumentos": "" });
    let rua = json!({ "oop": t, "ip": t });
    let arvore = json!({ "flop": rua, "turn": rua, "river": rua });
    let mut casos = vec![
        ("precisão", json!(0.01)),
        ("rake_taxa", json!(0.0)),
    ]
    .into_iter()
    .map(|(campo, valor)| (campo, campo, valor))
    .collect::<Vec<_>>();
    // um erro de digitação em cada objeto aninhado
    let mut a = arvore.clone();
    a["limiar_alin"] = json!(0);
    casos.push(("limiar_alin", "arvore", a));
    let mut a = arvore.clone();
    a["flop"]["opp"] = t.clone();
    casos.push(("opp", "arvore", a));
    let mut a = arvore.clone();
    a["flop"]["oop"]["aumento"] = json!("");
    casos.push(("aumento", "arvore", a));
    casos.push(("teto", "rake", json!({ "taxa": 0.05, "teto_bb": 3.0, "teto": 1 })));
    casos.push(("btn", "ranges", json!({ "oop": "QQ", "ip": "KK", "btn": "AA" })));
    casos.push(("acao", "historico", json!([{ "rua": "preflop", "acoes": [], "acao": [] }])));
    casos.push(("valor", "historico", json!([{ "rua": "preflop", "acoes": [{ "texto": "x", "valor": 2 }] }])));
    for (errado, campo, valor) in casos {
        let erro = com(&format!("desconhecido-{errado}"), campo, valor).unwrap_err();
        assert!(erro.contains(&format!("unknown field `{errado}`")), "{errado}: {erro}");
    }
}

#[test]
fn precisao_so_pode_apertar() {
    // o filtro foi medido a 0,3% do pote: uma situação não afrouxa esse alvo
    recusa("precisao-frouxa", "precisao", json!(0.004), "precisao");
    recusa("precisao-zero", "precisao", json!(0.0), "precisao");
    recusa("precisao-negativa", "precisao", json!(-0.001), "precisao");
    assert_eq!(com("precisao-limite", "precisao", json!(0.003)).unwrap().precisao, 0.003);
    assert_eq!(com("precisao-apertada", "precisao", json!(0.001)).unwrap().precisao, 0.001);
}
