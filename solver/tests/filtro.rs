use serde_json::{json, Value};
use solver_learnpoker::extrair::{MaoNoPonto, OpcaoMao, Ponto};
use solver_learnpoker::filtro::{pontos_padrao, selecionar};
use solver_learnpoker::jogo::{montar, resolver};
use solver_learnpoker::extrair::extrair;
use solver_learnpoker::situacao::ler_situacao;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Mão com alcance cheio; cada opção é (rótulo, EV em bb, frequência).
fn mao(nome: &str, opcoes: &[(&str, f64, f64)]) -> MaoNoPonto {
    MaoNoPonto {
        mao: nome.to_string(),
        alcance: 1.0,
        opcoes: opcoes
            .iter()
            .map(|&(r, ev_bb, freq)| OpcaoMao { rotulo: r.to_string(), ev_bb, freq })
            .collect(),
    }
}

/// Ponto do OOP contra uma aposta, com este pote no ponto (`pote - 5` no começo da rua mais 5 apostados).
fn ponto(pote: f64, maos: Vec<MaoNoPonto>) -> Ponto {
    Ponto {
        caminho: vec!["check".to_string(), "bet 5.0".to_string()],
        jogador: 0,
        board: "KsQh7d4c2s".to_string(),
        pote_inicio_rua_bb: pote - 5.0,
        aposta_rua_bb: [0.0, 5.0],
        stack_inicio_rua_bb: [90.0, 90.0],
        alcance_vilao: 1.0,
        maos,
    }
}

fn nomes(maos: &[MaoNoPonto]) -> Vec<&str> {
    maos.iter().map(|m| m.mao.as_str()).collect()
}

/// Mão em que o call ganha do fold por `gap` bb.
fn call_por(nome: &str, gap: f64) -> MaoNoPonto {
    mao(nome, &[("fold", 0.0, 0.0), ("call", gap, 1.0)])
}

#[test]
fn exige_gap() {
    let p = ponto(15.0, vec![call_por("AhKh", 0.4), call_por("AdKd", 0.6)]);
    assert_eq!(nomes(&selecionar(&p)), ["AdKd"]);
}

#[test]
fn gap_cresce_com_o_pote() {
    // pote de 100 bb no ponto: o mínimo é 1,5 bb
    let p = ponto(100.0, vec![call_por("AhKh", 1.0), call_por("AdKd", 2.0)]);
    assert_eq!(nomes(&selecionar(&p)), ["AdKd"]);
    // a aposta da rua conta no pote: 99 + 5 = 104 bb pedem 1,56 bb
    let p = ponto(104.0, vec![call_por("AhKh", 1.52), call_por("AdKd", 1.6)]);
    assert_eq!(nomes(&selecionar(&p)), ["AdKd"]);
}

#[test]
fn exige_freq_da_melhor() {
    let baixa = mao("AhKh", &[("fold", 0.0, 0.6), ("call", 2.0, 0.4)]);
    let alta = mao("AdKd", &[("fold", 0.0, 0.4), ("call", 2.0, 0.6)]);
    assert_eq!(nomes(&selecionar(&ponto(15.0, vec![baixa, alta]))), ["AdKd"]);
}

#[test]
fn exige_alcance() {
    let mut pouco = call_por("AhKh", 2.0);
    pouco.alcance = 0.3;
    let mut metade = call_por("AdKd", 2.0);
    metade.alcance = 0.5;
    assert_eq!(nomes(&selecionar(&ponto(15.0, vec![pouco, metade]))), ["AdKd"]);
}

fn seis_maos() -> Vec<MaoNoPonto> {
    let raise = |nome: &str, gap: f64| {
        mao(nome, &[("fold", 0.0, 0.0), ("call", 1.0, 0.0), ("raise 15.0", 1.0 + gap, 1.0)])
    };
    vec![
        call_por("AhKh", 9.0),
        call_por("AdQd", 8.0),
        call_por("AcJc", 7.0),
        call_por("AsTs", 6.0),
        raise("QhQd", 2.0),
        raise("JhJd", 1.0),
    ]
}

#[test]
fn no_maximo_tres_e_variedade() {
    // primeiro uma por melhor ação (a de maior gap), depois o maior gap que sobra
    assert_eq!(nomes(&selecionar(&ponto(15.0, seis_maos()))), ["AhKh", "QhQd", "AdQd"]);
}

#[test]
fn ordem_estavel() {
    let mut maos = seis_maos();
    // empate de gap: decide a ordem alfabética da mão
    maos.push(call_por("Ah9h", 9.0));
    let direta = selecionar(&ponto(15.0, maos.clone()));
    maos.reverse();
    maos.swap(1, 4);
    let embaralhada = selecionar(&ponto(15.0, maos));
    assert_eq!(direta, embaralhada);
    assert_eq!(nomes(&direta), ["Ah9h", "QhQd", "AhKh"]);
}

#[test]
fn uma_mao_por_classe() {
    let bet = |nome: &str, gap: f64| mao(nome, &[("check", 0.0, 0.0), ("bet 6.0", gap, 1.0)]);
    // os dois KK são a mesma decisão: fica o de maior gap
    let p = ponto(15.0, vec![bet("KdKc", 0.9), bet("KsKd", 1.0)]);
    assert_eq!(nomes(&selecionar(&p)), ["KsKd"]);
    // suited e offsuit são classes diferentes, e a repetida não ocupa vaga
    let p = ponto(15.0, vec![bet("AhKh", 4.0), bet("AdKd", 3.0), bet("AhKd", 2.0), bet("AcKs", 1.5), bet("QhQd", 1.0)]);
    assert_eq!(nomes(&selecionar(&p)), ["AhKh", "AhKd", "QhQd"]);
}

#[test]
fn exige_alcance_da_linha() {
    let mut p = ponto(15.0, vec![call_por("AhKh", 2.0)]);
    p.alcance_vilao = 0.049;
    assert!(selecionar(&p).is_empty());
    p.alcance_vilao = 0.05;
    assert_eq!(nomes(&selecionar(&p)), ["AhKh"]);
}

#[test]
fn alcance_da_linha_nan_descarta_o_ponto() {
    let mut p = ponto(15.0, vec![call_por("AhKh", 2.0)]);
    p.alcance_vilao = f64::NAN;
    assert!(selecionar(&p).is_empty());
}

#[test]
fn descarta_o_donk_do_turn_e_mantem_os_outros() {
    let s = ler_situacao(Path::new("situacoes/exemplo-turn.json")).unwrap();
    let mut jogo = montar(&s).unwrap();
    resolver(&mut jogo, &s);
    // o BB quase nunca aposta na raiz do turn
    let donk = extrair(&mut jogo, &caminho(&["bet 6.0"])).unwrap();
    assert!(donk.alcance_vilao < 0.05, "{}", donk.alcance_vilao);
    assert!(selecionar(&donk).is_empty());
    for tokens in [&["check"][..], &["check", "bet 6.0"]] {
        let p = extrair(&mut jogo, &caminho(tokens)).unwrap();
        assert!(p.alcance_vilao >= 0.05, "{tokens:?}: {}", p.alcance_vilao);
        assert!(!selecionar(&p).is_empty(), "{tokens:?}");
    }
    // na raiz o vilão ainda não agiu
    let raiz = extrair(&mut jogo, &[]).unwrap();
    assert!((raiz.alcance_vilao - 1.0).abs() < 1e-6, "{}", raiz.alcance_vilao);
}

fn caminho(tokens: &[&str]) -> Vec<String> {
    tokens.iter().map(|t| t.to_string()).collect()
}

#[test]
fn pontos_padrao_sem_aposta_propria() {
    let s = ler_situacao(Path::new("situacoes/exemplo-river-raise.json")).unwrap();
    let mut jogo = montar(&s).unwrap();
    let pontos = pontos_padrao(&mut jogo);
    assert!(pontos.contains(&Vec::new()), "{pontos:?}");
    assert!(pontos.contains(&caminho(&["bet 5.0"])), "{pontos:?}");
    assert!(!pontos.contains(&caminho(&["bet 5.0", "raise 15.0"])), "{pontos:?}");
    assert!(jogo.history().is_empty());
}

// ---------- o comando `gerar` ----------

/// Pasta limpa para um teste.
fn pasta(nome: &str) -> PathBuf {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(nome);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// O exemplo de river com aumento, com o histórico que o `gerar` exige e os campos trocados.
fn river_com_historico(dir: &Path, trocas: Value) -> PathBuf {
    let mut s: Value =
        serde_json::from_str(&std::fs::read_to_string("situacoes/exemplo-river-raise.json").unwrap()).unwrap();
    s["historico"] = json!([
        { "rua": "preflop", "acoes": [] },
        { "rua": "flop", "acoes": [] },
        { "rua": "turn", "acoes": [] }
    ]);
    for (campo, valor) in trocas.as_object().unwrap() {
        s[campo] = valor.clone();
    }
    let arquivo = dir.join("exemplo-river-raise.json");
    std::fs::write(&arquivo, s.to_string()).unwrap();
    arquivo
}

fn gerar(situacoes: &[&Path], saida: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gerar")).args(situacoes).arg("--saida").arg(saida).output().unwrap()
}

fn texto(saida: &[u8]) -> String {
    String::from_utf8_lossy(saida).into_owned()
}

fn ler_saida(o: &Output, arquivo: &Path) -> String {
    assert!(o.status.success(), "{}", texto(&o.stderr));
    std::fs::read_to_string(arquivo).unwrap()
}

#[test]
fn gerar_recusa_historico_vazio_antes_de_resolver() {
    let dir = pasta("sem-historico");
    let boa = river_com_historico(&dir, json!({}));
    // a situação boa vem primeiro: nem ela é resolvida
    let o = gerar(&[&boa, Path::new("situacoes/exemplo-river-raise.json")], &dir);
    assert!(!o.status.success());
    let erro = texto(&o.stderr);
    assert!(erro.contains("exemplo-river-raise.json") && erro.contains("historico vazio"), "{erro}");
    assert!(!dir.join("exemplo-river-raise.jsonl").exists());
}

#[test]
fn gerar_recusa_ponto_listado_com_aposta_propria() {
    let dir = pasta("aposta-propria");
    let s = river_com_historico(&dir, json!({ "pontos": [["bet 5.0", "raise 15.0"]] }));
    // a saída de uma rodada anterior some: o conversor não pode pegar um arquivo velho
    std::fs::write(dir.join("exemplo-river-raise.jsonl"), "velho\n").unwrap();
    let o = gerar(&[&s], &dir);
    assert!(!o.status.success());
    let erro = texto(&o.stderr);
    assert!(erro.contains("[bet 5.0, raise 15.0]") && erro.contains("aposta"), "{erro}");
    assert!(!dir.join("exemplo-river-raise.jsonl").exists());
}

fn casas(v: &Value, max: i32) -> bool {
    let x = v.as_f64().unwrap() * 10f64.powi(max);
    (x - x.round()).abs() < 1e-6
}

#[test]
fn gerar_grava_as_linhas_do_conversor() {
    let dir = pasta("linhas");
    // flop fora de ordem: o board gravado é o texto da situação, que o conversor compara
    let s = river_com_historico(&dir, json!({ "board": "7dKsQh4c2s" }));
    let o = gerar(&[&s], &dir);
    let jsonl = ler_saida(&o, &dir.join("exemplo-river-raise.jsonl"));
    assert!(!jsonl.is_empty());
    let chaves = [
        "situacao", "caminho", "jogador", "board", "pote_inicio_rua_bb", "aposta_rua_bb",
        "stack_inicio_rua_bb", "mao", "opcoes", "exploitability_pct_pote", "versao_solver", "alcance_linha",
    ];
    let mut ordem = Vec::new();
    for linha in jsonl.lines() {
        let posicoes: Vec<usize> = chaves.iter().map(|c| linha.find(&format!("\"{c}\":")).unwrap()).collect();
        assert!(posicoes.windows(2).all(|w| w[0] < w[1]), "ordem das chaves: {linha}");
        assert!(!linha.contains("-0.0,"), "{linha}");
        let v: Value = serde_json::from_str(linha).unwrap();
        assert_eq!(v.as_object().unwrap().len(), chaves.len());
        assert_eq!(v["situacao"], "exemplo-river-raise");
        let alcance = v["alcance_linha"].as_f64().unwrap();
        assert!((0.05..=1.0).contains(&alcance) && casas(&v["alcance_linha"], 3), "{linha}");
        assert_eq!(v["board"], "7dKsQh4c2s");
        assert!(v["jogador"] == "oop" || v["jogador"] == "ip", "{linha}");
        assert_eq!(v["versao_solver"], "postflop-solver 9d1509f");
        assert!(v["exploitability_pct_pote"].as_f64().unwrap() <= 0.3, "{linha}");
        assert!(casas(&v["pote_inicio_rua_bb"], 1), "{linha}");
        for campo in ["aposta_rua_bb", "stack_inicio_rua_bb"] {
            assert!(v[campo].as_array().unwrap().iter().all(|x| casas(x, 1)), "{campo}: {linha}");
        }
        for op in v["opcoes"].as_array().unwrap() {
            assert!(casas(&op["ev_bb"], 1) && casas(&op["freq"], 3), "{linha}");
            assert!(op["rotulo"].is_string());
        }
        let cam: Vec<String> = serde_json::from_value(v["caminho"].clone()).unwrap();
        ordem.push((cam, v["mao"].as_str().unwrap().to_string()));
    }
    assert!(ordem.windows(2).all(|w| w[0] < w[1]), "ordem das linhas: {ordem:?}");
    let resumo = texto(&o.stdout);
    for trecho in ["exemplo-river-raise", "memória", "tempo", "exploitability", "pontos", "candidatos"] {
        assert!(resumo.contains(trecho), "falta \"{trecho}\" em: {resumo}");
    }
}

#[test]
fn gerar_repetivel() {
    let dir = pasta("repetivel");
    let rodar = |sub: &str| {
        let saida = dir.join(sub);
        let o = gerar(&[Path::new("situacoes/exemplo-turn.json")], &saida);
        ler_saida(&o, &saida.join("exemplo-turn.jsonl"))
    };
    let (a, b) = (rodar("a"), rodar("b"));
    assert!(a.lines().count() >= 1);
    assert_eq!(a, b);
}

#[test]
fn gerar_descarta_ponto_listado_que_o_vilao_quase_nao_alcanca() {
    let dir = pasta("linha-rara");
    let mut s: Value =
        serde_json::from_str(&std::fs::read_to_string("situacoes/exemplo-turn.json").unwrap()).unwrap();
    s["pontos"] = json!([["bet 6.0"]]);
    let arquivo = dir.join("exemplo-turn.json");
    std::fs::write(&arquivo, s.to_string()).unwrap();
    let o = gerar(&[&arquivo], &dir.join("saida"));
    assert_eq!(ler_saida(&o, &dir.join("saida/exemplo-turn.jsonl")), "");
}

#[test]
fn gerar_recusa_solve_acima_de_0_3_pct_do_pote_e_nao_grava() {
    let dir = pasta("impreciso");
    let s = river_com_historico(&dir, json!({}));
    std::fs::write(dir.join("exemplo-river-raise.jsonl"), "velho\n").unwrap();
    // uma iteração só: a exploitability fica bem acima de 0,3% do pote
    let o = Command::new(env!("CARGO_BIN_EXE_gerar"))
        .arg(&s)
        .args(["--saida"])
        .arg(&dir)
        .args(["--max-iteracoes", "1"])
        .output()
        .unwrap();
    assert!(!o.status.success());
    let erro = texto(&o.stderr);
    assert!(erro.contains("situação exemplo-river-raise") && erro.contains("0.3%"), "{erro}");
    assert!(!dir.join("exemplo-river-raise.jsonl").exists());
}

#[test]
fn gerar_recusa_max_iteracoes_invalido() {
    let dir = pasta("iteracoes");
    let s = river_com_historico(&dir, json!({}));
    for v in ["0", "x"] {
        let o = Command::new(env!("CARGO_BIN_EXE_gerar")).arg(&s).args(["--max-iteracoes", v]).output().unwrap();
        assert!(!o.status.success());
        assert!(texto(&o.stderr).contains("--max-iteracoes precisa de um inteiro positivo"), "{}", texto(&o.stderr));
    }
}
