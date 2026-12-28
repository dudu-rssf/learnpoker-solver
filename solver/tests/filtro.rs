use serde_json::{json, Value};
use solver_learnpoker::extrair::{MaoNoPonto, OpcaoMao, Ponto};
use solver_learnpoker::filtro::{pontos_padrao, selecionar, selecionar_ate, tipo_da_mao, TipoMao, MAX_POR_PONTO};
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
        equity: None,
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
fn limite_maior_comeca_pelas_mesmas_maos() {
    let p = ponto(15.0, seis_maos());
    let todas = selecionar_ate(&p, 100);
    // a ordem de escolha continua: uma por melhor ação, depois o maior gap
    assert_eq!(
        todas.iter().map(|(m, o)| (m.mao.as_str(), *o)).collect::<Vec<_>>(),
        [("AhKh", 1), ("QhQd", 2), ("AdQd", 3), ("AcJc", 4), ("AsTs", 5), ("JhJd", 6)]
    );
    // as de ordem até 3 são as do padrão; um limite no meio corta na mesma ordem
    let padrao: Vec<MaoNoPonto> = todas.iter().filter(|(_, o)| *o <= MAX_POR_PONTO).map(|(m, _)| m.clone()).collect();
    assert_eq!(padrao, selecionar(&p));
    assert_eq!(selecionar_ate(&p, 4), todas[..4].to_vec());
}

#[test]
fn limite_maior_nao_muda_o_filtro() {
    // gap abaixo do mínimo, frequência baixa e mão repetida da classe continuam fora com qualquer limite
    let baixa = mao("AhKh", &[("fold", 0.0, 0.6), ("call", 2.0, 0.4)]);
    let p = ponto(15.0, vec![call_por("AdKd", 0.4), baixa, call_por("QhQd", 2.0), call_por("QsQc", 1.0)]);
    assert_eq!(selecionar_ate(&p, 100).iter().map(|(m, _)| m.mao.as_str()).collect::<Vec<_>>(), ["QhQd"]);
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
    // Ah9h e AhKh têm a mesma decisão e os mesmos EVs: fica a primeira na ordem alfabética
    assert_eq!(nomes(&direta), ["Ah9h", "QhQd", "AdQd"]);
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
fn mesma_decisao_com_os_mesmos_evs_ocupa_uma_vaga() {
    // AQs e AQo num board de um naipe de cada: o naipe não muda nada, e os EVs saem iguais
    let barrel = |nome: &str| mao(nome, &[("check", 2.7, 1.0), ("bet 4.6", 2.0, 0.0), ("bet 9.1", 1.1, 0.0)]);
    let outra = mao("KsQs", &[("check", 1.0, 0.0), ("bet 4.6", 2.5, 1.0), ("bet 9.1", 1.2, 0.0)]);
    let mut p = ponto(9.1, vec![barrel("AdQd"), barrel("AdQh"), outra]);
    p.aposta_rua_bb = [0.0, 0.0];
    p.jogador = 1;
    assert_eq!(nomes(&selecionar(&p)), ["KsQs", "AdQd"]);
    // EVs diferentes a 0,1 bb: são decisões diferentes
    let mut quase = barrel("AdQh");
    quase.opcoes[2].ev_bb = 1.3;
    p.maos = vec![barrel("AdQd"), quase];
    assert_eq!(nomes(&selecionar(&p)), ["AdQd", "AdQh"]);
}

/// Mão de river com a equity dada contra o range do adversário no ponto.
fn no_river(nome: &str, equity: f64, opcoes: &[(&str, f64, f64)]) -> MaoNoPonto {
    let mut m = mao(nome, opcoes);
    m.equity = Some(equity);
    m
}

/// Ponto do IP depois do check do OOP, no river.
fn depois_do_check(maos: Vec<MaoNoPonto>) -> Ponto {
    let mut p = ponto(27.3, maos);
    p.caminho = vec!["check".to_string()];
    p.jogador = 1;
    p.pote_inicio_rua_bb = 27.3;
    p.aposta_rua_bb = [0.0, 0.0];
    p
}

#[test]
fn tipo_da_mao_no_river() {
    let call = |eq: f64| no_river("9s9d", eq, &[("fold", 0.0, 0.0), ("call", 3.0, 1.0), ("raise 15.0", 1.0, 0.0)]);
    let raise = no_river("Ad4d", 0.9, &[("fold", 0.0, 0.0), ("call", 10.0, 0.0), ("allin 86.6", 20.0, 1.0)]);
    let contra_aposta = ponto(15.0, vec![]);
    // diante da aposta: bluff-catcher só com call ou fold como melhor e equity na faixa
    assert_eq!(tipo_da_mao(&contra_aposta, &call(0.3)), Some(TipoMao::BluffCatcher));
    assert_eq!(tipo_da_mao(&contra_aposta, &call(0.05)), None);
    assert_eq!(tipo_da_mao(&contra_aposta, &call(0.55)), None);
    // a wheel que vai all-in não é bluff-catcher
    assert_eq!(tipo_da_mao(&contra_aposta, &raise), None);
    // depois do check: sem showdown, valor fino, ou nenhum dos dois (as melhores mãos)
    let bet = |nome: &str, eq: f64| no_river(nome, eq, &[("check", 1.0, 0.0), ("bet 41.0", 3.0, 1.0)]);
    let p = depois_do_check(vec![]);
    assert_eq!(tipo_da_mao(&p, &bet("Ac6s", 0.02)), Some(TipoMao::SemShowdown));
    assert_eq!(tipo_da_mao(&p, &bet("6h4h", 0.3)), None);
    // a maior aposta como melhor opção não é valor fino, mesmo com a equity na faixa
    assert_eq!(tipo_da_mao(&p, &bet("9h9c", 0.57)), None);
    let check = no_river("9h9c", 0.57, &[("check", 3.0, 1.0), ("bet 41.0", 1.0, 0.0)]);
    assert_eq!(tipo_da_mao(&p, &check), Some(TipoMao::ValorFino));
    // overpair e set que estão bem na frente não são "mão boa, mas não a melhor"
    assert_eq!(tipo_da_mao(&p, &bet("KdKc", 0.95)), None);
    // antes do river não há tipo
    assert_eq!(tipo_da_mao(&p, &mao("KdKc", &[("check", 1.0, 0.0), ("bet 41.0", 3.0, 1.0)])), None);
}

/// As opções de river-kh7d2c5stc depois do check (1000 iterações, ranges provisórios, 25/12/2026).
fn quatro_opcoes(nome: &str, equity: f64, evs: [f64; 4], freqs: [f64; 4]) -> MaoNoPonto {
    let rotulos = ["check", "bet 9.0", "bet 20.5", "bet 41.0"];
    let opcoes: Vec<(&str, f64, f64)> = (0..4).map(|i| (rotulos[i], evs[i], freqs[i])).collect();
    no_river(nome, equity, &opcoes)
}

#[test]
fn valor_fino_pela_melhor_opcao() {
    let p = depois_do_check(vec![]);
    // dois pares com overbet: equity de 0,898, sob o teto de 0,9, mas a resposta é o maior tamanho
    let dois_pares = quatro_opcoes("7h5h", 0.898, [23.3, 26.4, 27.7, 28.5], [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(tipo_da_mao(&p, &dois_pares), None);
    // top pair com aposta pequena: valor fino
    let top_pair = quatro_opcoes("KsJc", 0.869, [22.5, 24.3, 23.8, 23.6], [0.0, 0.96, 0.04, 0.0]);
    assert_eq!(tipo_da_mao(&p, &top_pair), Some(TipoMao::ValorFino));
    // par médio que dá check atrás: valor fino
    let check = quatro_opcoes("JcTd", 0.564, [14.6, 12.3, 6.2, 5.1], [1.0, 0.0, 0.0, 0.0]);
    assert_eq!(tipo_da_mao(&p, &check), Some(TipoMao::ValorFino));
    // a aposta do meio conta como menor que a maior; o all-in, quando existe, é a maior
    let meio = quatro_opcoes("KsTs", 0.8, [20.0, 21.0, 23.0, 22.0], [0.0, 0.0, 1.0, 0.0]);
    assert_eq!(tipo_da_mao(&p, &meio), Some(TipoMao::ValorFino));
    let allin = no_river("KsTs", 0.8, &[("check", 20.0, 0.0), ("bet 41.0", 22.0, 0.0), ("allin 86.6", 23.0, 1.0)]);
    assert_eq!(tipo_da_mao(&p, &allin), None);
}

#[test]
fn river_escolhe_ate_tres_de_cada_tipo() {
    let bet = |nome: &str, eq: f64, gap: f64| no_river(nome, eq, &[("check", 1.0, 0.0), ("bet 41.0", 1.0 + gap, 1.0)]);
    let check = |nome: &str, eq: f64, gap: f64| no_river(nome, eq, &[("check", 1.0 + gap, 1.0), ("bet 41.0", 1.0, 0.0)]);
    let p = depois_do_check(vec![
        bet("KdKc", 0.95, 9.0),
        bet("KsQs", 0.92, 8.0),
        bet("7h5h", 0.93, 7.0),
        bet("AsAh", 0.91, 6.0),
        check("9h9c", 0.57, 2.0),
        check("8d8c", 0.51, 1.0),
        bet("Ac6s", 0.02, 1.5),
        check("QcJc", 0.05, 1.2),
    ]);
    let escolhidas = selecionar(&p);
    let tipos: Vec<Option<TipoMao>> = escolhidas.iter().map(|m| tipo_da_mao(&p, m)).collect();
    let conta = |t: Option<TipoMao>| tipos.iter().filter(|&&x| x == t).count();
    // as fortes ocupavam as três vagas e o blefe e o valor fino ficavam sem puzzle
    assert_eq!(conta(Some(TipoMao::ValorFino)), 2, "{:?}", nomes(&escolhidas));
    assert_eq!(conta(Some(TipoMao::SemShowdown)), 2, "{:?}", nomes(&escolhidas));
    assert_eq!(conta(None), 3, "{:?}", nomes(&escolhidas));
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
        "equity", "tipo_mao", "ordem", "ranges_provisorios", "impressao",
    ];
    let impressao = solver_learnpoker::situacao::ler_situacao(&s).unwrap().impressao;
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
        // a saída fica presa à versão da situação que a gerou
        assert_eq!(v["impressao"], impressao.as_str(), "{linha}");
        assert_eq!(v["ranges_provisorios"], false, "{linha}");
        // river: equity de 0 a 1 com 3 casas, e o tipo (ou null) da mão
        let eq = v["equity"].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&eq) && casas(&v["equity"], 3), "{linha}");
        assert!(v["tipo_mao"].is_null() || v["tipo_mao"].is_string(), "{linha}");
        // sem --max-por-ponto: até 3 por ponto (e por tipo de mão)
        assert!((1..=3).contains(&v["ordem"].as_u64().unwrap()), "{linha}");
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

#[test]
fn gerar_recusa_max_por_ponto_invalido() {
    let dir = pasta("por-ponto-invalido");
    let s = river_com_historico(&dir, json!({}));
    for v in ["0", "x", "-1"] {
        let o = Command::new(env!("CARGO_BIN_EXE_gerar")).arg(&s).args(["--max-por-ponto", v]).output().unwrap();
        assert!(!o.status.success());
        assert!(texto(&o.stderr).contains("--max-por-ponto precisa de um inteiro positivo"), "{}", texto(&o.stderr));
    }
}

/// As linhas do JSONL como (caminho, tipo, mão, ordem) e o texto sem a ordem.
fn linhas_com_ordem(jsonl: &str) -> Vec<(String, String, String, u64, String)> {
    jsonl
        .lines()
        .map(|l| {
            let mut v: Value = serde_json::from_str(l).unwrap();
            let ordem = v["ordem"].as_u64().unwrap();
            v.as_object_mut().unwrap().remove("ordem");
            (v["caminho"].to_string(), v["tipo_mao"].to_string(), v["mao"].to_string(), ordem, v.to_string())
        })
        .collect()
}

#[test]
fn gerar_com_mais_maos_por_ponto_comeca_pelas_do_padrao() {
    let dir = pasta("por-ponto");
    let s = Path::new("situacoes/exemplo-turn.json");
    let padrao = ler_saida(&gerar(&[s], &dir.join("padrao")), &dir.join("padrao/exemplo-turn.jsonl"));
    let o = Command::new(env!("CARGO_BIN_EXE_gerar"))
        .arg(s)
        .arg("--saida")
        .arg(dir.join("mais"))
        .args(["--max-por-ponto", "50"])
        .output()
        .unwrap();
    let mais = ler_saida(&o, &dir.join("mais/exemplo-turn.jsonl"));
    let (padrao, mais) = (linhas_com_ordem(&padrao), linhas_com_ordem(&mais));
    // o exemplo tem pontos com mais de 3 mãos que passam no filtro: o limite maior grava mais
    assert!(mais.len() > padrao.len(), "{} contra {}", mais.len(), padrao.len());
    // as de ordem até 3 são as mesmas linhas do padrão, na mesma ordem do arquivo
    let ate_tres: Vec<_> = mais.iter().filter(|l| l.3 <= 3).cloned().collect();
    assert_eq!(ate_tres, padrao);
    // a ordem vai de 1 em diante, sem buraco, em cada ponto e tipo de mão
    let mut grupos: std::collections::BTreeMap<(String, String), Vec<u64>> = Default::default();
    for (caminho, tipo, _, ordem, _) in &mais {
        grupos.entry((caminho.clone(), tipo.clone())).or_default().push(*ordem);
    }
    for (grupo, mut ordens) in grupos {
        ordens.sort_unstable();
        assert_eq!(ordens, (1..=ordens.len() as u64).collect::<Vec<_>>(), "{grupo:?}");
    }
}
