//! Exportação: tabela dos nós curados, ranges das folhas e situação com `ranges_preflop`.

use serde_json::json;
use solver_learnpoker::preflop::arvore::{achar_id, achar_no, ler_config, montar_arvore, Arvore};
use solver_learnpoker::preflop::cfr::{resolver, Estrategia};
use solver_learnpoker::preflop::classes::{classe, combos, CLASSES};
use solver_learnpoker::preflop::equity::{caminho_equity_hu, ler_equity_hu, EquityHu};
use solver_learnpoker::preflop::exportar::{alcance_da_linha, com_nome_do_arquivo, eh_open_e_call, folhas, linha_app, nos_a_exportar, range_da_linha, tabela, ALCANCE_MIN_SQUEEZE};
use solver_learnpoker::preflop::folhas::{constante, Realizacao};
use solver_learnpoker::preflop::jogo::{uniforme, JogoPreflop};
use solver_learnpoker::preflop::pontofixo::{gerar_curados, SolucaoPreflop};
use solver_learnpoker::situacao::ler_situacao_com;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn arvore(nome: &str) -> Arvore {
    montar_arvore(&ler_config(&Path::new(env!("CARGO_MANIFEST_DIR")).join("preflop/config").join(nome)).unwrap()).unwrap()
}

fn hu() -> &'static EquityHu {
    static T: OnceLock<EquityHu> = OnceLock::new();
    T.get_or_init(|| ler_equity_hu(&caminho_equity_hu()).expect("rode `preflop-equity`"))
}

fn solucao(a: &Arvore, e: Estrategia, r: &Realizacao) -> SolucaoPreflop {
    SolucaoPreflop {
        formato: a.config.formato.clone(),
        rodada: 1,
        hash: "x".into(),
        hash_config: "cfg".into(),
        amortecida: false,
        iteracoes: 0,
        soma_bb100: 0.1234,
        ganho_br_bb100: vec![],
        lacuna_conservacao_bb100: 0.0,
        lacuna_r1_bb100: 0.0,
        excesso_realizacao_bb100: 0.0,
        realizacao: BTreeMap::new(),
        r_familias: r.por_familia.clone(),
        rho_familias: r.rho.clone(),
        m_multiway: r.m_multiway,
        mudanca: None,
        convergiu: None,
        rodada_base: None,
        conjunto_flops: None,
        nos: (0..a.nos.len()).map(|i| a.id(i)).collect(),
        estrategia: e.por_no,
    }
}

fn pesos_do_range(texto: &str) -> Vec<f64> {
    let r: postflop_solver::Range = texto.parse().unwrap();
    (0..169).map(|h| f64::from(r.get_weight_by_cards(combos(h)[0].0, combos(h)[0].1))).collect()
}

#[test]
fn range_parseia() {
    let a = arvore("teste-hu-20bb.json");
    let r = constante(&a, 1.0, 1.0);
    let f = folhas(&a, &solucao(&a, uniforme(&a), &r));
    let [bb, sb] = range_da_linha(&f, "SB raise 2.5, BB call").unwrap();
    // uniforme: cada um chega com 1/3 de cada classe
    for (t, nome) in [(&bb, "BB"), (&sb, "SB")] {
        let w = pesos_do_range(t);
        for h in 0..169 {
            assert!((w[h] - 0.333).abs() < 1e-6, "{nome} {}: {}", CLASSES[h], w[h]);
        }
    }
    // limp sem valor, como no histórico do app
    // (no heads-up o BB é o OOP: check em 1/2; o SB, limp em 1/3)
    let [oop, ip] = range_da_linha(&f, "SB limp, BB check").unwrap();
    assert!(oop.starts_with("AA:0.5,") && ip.starts_with("AA:0.333,"), "{oop} | {ip}");
    // linha que não vê o flop: o erro sugere as mais próximas
    let e = range_da_linha(&f, "SB raise 2.5, BB raise 7.5").unwrap_err();
    assert!(e.contains("mais próximas") && e.contains("\"SB raise 2.5, BB raise 7.5, SB call\""), "{e}");
    // peso abaixo de 0,005 vira 0 e sai do range
    let mut e2 = uniforme(&a);
    let aa = classe("AA").unwrap();
    e2.por_no[0][2 * 169 + aa] = 0.004;
    let f2 = folhas(&a, &solucao(&a, e2, &r));
    let [_, sb] = range_da_linha(&f2, "SB raise 2.5, BB call").unwrap();
    assert!(!sb.starts_with("AA"), "{sb}");
    // pote a 3 não serve para uma situação heads-up
    let seis = arvore("6max.json");
    let r6 = constante(&seis, 1.0, 1.0);
    let f6 = folhas(&seis, &solucao(&seis, uniforme(&seis), &r6));
    assert!(range_da_linha(&f6, "UTG raise 2.5, HJ call, BB call").unwrap_err().contains("3 jogadores"));
}

#[test]
fn tabela_confere() {
    let a = arvore("teste-hu-20bb.json");
    let r = constante(&a, 0.9, 1.0);
    let j = JogoPreflop::novo(&a, hu(), None, &r).unwrap();
    let (e, _) = resolver(&j, 5000, 0.05, &[]);
    let sol = solucao(&a, e, &r);
    let nos: Vec<usize> = gerar_curados(&a).iter().map(|id| achar_id(&a, id).unwrap()).collect();
    let t = tabela(&a, &sol, hu(), None, &nos, "teste", None).unwrap();
    assert_eq!(t.nos.len(), nos.len());
    assert_eq!(t.premissas.exploitability_bb100, 0.123);
    assert_eq!(t.premissas.rake, "5% com teto de 3 bb, sem rake sem flop");
    assert!(t.premissas.versao_solver.ends_with("config cfg"));
    for (k, no) in t.nos.iter().enumerate() {
        assert_eq!(no.maos.len(), 169);
        // a linha do app (folds implícitos) com o jogador leva ao mesmo nó: ele é quem age a seguir
        assert_eq!(achar_no(&a, &no.linha, &no.jogador).unwrap(), nos[k], "{}", no.id);
        // forma canônica: verbos limp, call, check, raise, allin; número só no raise, como String(Number(v)) do JS
        for acao in no.linha.split(", ").filter(|x| !x.is_empty()) {
            let p: Vec<&str> = acao.split(' ').collect();
            match p.as_slice() {
                [_, "raise", v] => assert!(!v.ends_with(".0") && v.parse::<f64>().unwrap() > 0.0, "{}", no.linha),
                [_, "limp" | "call" | "check" | "allin"] => {}
                _ => panic!("ação fora da forma canônica em \"{}\"", no.linha),
            }
        }
        // freqTotal = média de freq pesada por combos × chegada (tolerância do app: 0,005)
        let mut tot = vec![0.0; no.acoes.len()];
        let mut soma = 0.0;
        for (c, m) in &no.maos {
            let w = combos(classe(c).unwrap()).len() as f64 * m.chegada.unwrap();
            soma += w;
            for (x, f) in tot.iter_mut().zip(&m.freq) {
                *x += w * f;
            }
        }
        for (x, f) in tot.iter().zip(&no.freq_total) {
            assert!((x / soma - f).abs() <= 0.005, "{}: freqTotal {f} contra {}", no.id, x / soma);
        }
        let fold = no.acoes.iter().position(|x| x.id == "fold");
        for (c, m) in &no.maos {
            let s: f64 = m.freq.iter().sum();
            assert!((s - 1.0).abs() <= 0.005, "{} {c}: soma {s}", no.id);
            if let Some(f) = fold {
                assert_eq!(m.ev_bb[f], 0.0);
            }
        }
        let s: f64 = no.freq_total.iter().sum();
        assert!((s - 1.0).abs() <= 0.005, "{}: freq total {s}", no.id);
        // rótulo "<Verbo> <valor> bb" com vírgula decimal, como o validador do app confere
        for x in &no.acoes {
            match x.valor_bb {
                Some(v) => {
                    let (verbo, resto) = x.rotulo.split_once(' ').unwrap();
                    assert!(["Raise", "All-in"].contains(&verbo), "{}", x.rotulo);
                    assert_eq!(resto, format!("{} bb", format!("{v}").replace('.', ",")), "{}", x.rotulo);
                }
                None => assert!(["Fold", "Check", "Call", "Limp"].contains(&x.rotulo.as_str()), "{}", x.rotulo),
            }
            assert!(!x.rotulo.contains('—'));
        }
        // id = <formato>:<linha>|<jogador>, a linha sem folds
        assert_eq!(no.id, format!("{}:{}|{}", t.formato, no.linha, no.jogador));
        assert!(!no.linha.contains("fold"));
        for m in no.maos.values() {
            let c = m.chegada.unwrap();
            assert!((0.0..=1.0).contains(&c));
        }
    }
    // linha e jogador de cada nó: as ações antes da decisão e quem decide
    let raiz = &t.nos[0];
    assert_eq!((raiz.id.as_str(), raiz.linha.as_str(), raiz.jogador.as_str()), ("hu-20bb:|SB", "", "SB"));
    let bb = t.nos.iter().find(|n| n.id == "hu-20bb:SB raise 2.5|BB").unwrap();
    assert_eq!((bb.linha.as_str(), bb.jogador.as_str()), ("SB raise 2.5", "BB"));
    // AA abre no SB com EV positivo
    let raise = raiz.acoes.iter().position(|x| x.id == "raise-2.5").unwrap();
    assert_eq!(raiz.acoes[raise].rotulo, "Raise 2,5 bb");
    assert!(raiz.maos["AA"].ev_bb[raise] > 0.5, "{:?}", raiz.maos["AA"]);
    // chegada: 1 no primeiro a falar; contra o 3-bet, a freq com que o SB abriu a mão
    assert!(raiz.maos.values().all(|m| m.chegada == Some(1.0)));
    let tres = t.nos.iter().find(|n| n.jogador == "SB" && n.linha.starts_with("SB raise 2.5, BB raise")).unwrap();
    for (c, m) in &tres.maos {
        let f = raiz.maos[c].freq[raise];
        assert!((m.chegada.unwrap() - if f < 0.005 { 0.0 } else { f }).abs() <= 0.0011, "{c}: {:?} contra {f}", m.chegada);
    }
    // o limp do SB aparece sem valor na linha e no id
    assert!(t.nos.iter().any(|n| n.id == "hu-20bb:SB limp|BB"), "{:?}", t.nos.iter().map(|n| &n.id).collect::<Vec<_>>());
    assert_eq!(linha_app("SB limp 1.0, BB raise 10.0, SB allin 100.0"), "SB limp, BB raise 10, SB allin");
    assert_eq!(linha_app("UTG raise 2.5, HJ fold, CO call"), "UTG raise 2.5, CO call");
    // JSON com as chaves do formato da tabela (camelCase), nada a mais
    let v = serde_json::to_value(&t).unwrap();
    let chaves = |x: &serde_json::Value| -> Vec<String> { x.as_object().unwrap().keys().cloned().collect() };
    assert_eq!(chaves(&v), ["formato", "nos", "premissas"]);
    assert_eq!(
        chaves(&v["premissas"]),
        ["ante", "exploitabilityBb100", "fonte", "rake", "realizacao", "stackBb", "versaoSolver"]
    );
    assert_eq!(chaves(&v["nos"][0]), ["acoes", "freqTotal", "id", "jogador", "linha", "maos"]);
    assert_eq!(chaves(&v["nos"][0]["maos"]["AA"]), ["chegada", "evBb", "freq"]);
    assert_eq!(chaves(&v["nos"][0]["acoes"][0]), ["id", "rotulo"]);
    assert_eq!(chaves(&v["nos"][0]["acoes"][2]), ["id", "rotulo", "valorBb"]);
}

fn pasta(nome: &str) -> PathBuf {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(nome);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn situacao_com_preflop() {
    let seis = arvore("6max.json");
    let r6 = constante(&seis, 1.0, 1.0);
    let f6 = folhas(&seis, &solucao(&seis, uniforme(&seis), &r6));
    let dir = pasta("situacao-preflop");
    std::fs::write(dir.join("6max-folhas.json"), serde_json::to_string(&f6).unwrap()).unwrap();
    let base = json!({
        "id": "teste", "trilha": "teste", "nivel": 4, "conceitos": ["c-bet"],
        "formato": "6max", "oop": "BB", "ip": "BTN", "historico": [],
        "pote_bb": 5.5, "stack_bb": 97.5, "board": "Kh7d2c",
        "ranges_preflop": { "formato": "6max", "linha": "BTN raise 2.5, BB call" },
        "ranges_provisorios": true,
        "explicacao": "Teste."
    });
    let ler = |v: &serde_json::Value| {
        let c = dir.join("s.json");
        std::fs::write(&c, v.to_string()).unwrap();
        ler_situacao_com(&c, &dir)
    };
    let s = ler(&base).unwrap();
    assert!(!s.ranges_provisorios);
    let [o, i] = range_da_linha(&f6, "BTN raise 2.5, BB call").unwrap();
    assert_eq!((s.ranges.oop.as_str(), s.ranges.ip.as_str()), (o.as_str(), i.as_str()));
    // os dois campos juntos
    let mut v = base.clone();
    v["ranges"] = json!({ "oop": "QQ", "ip": "KK" });
    assert!(ler(&v).unwrap_err().contains("juntos"));
    // nenhum dos dois
    let mut v = base.clone();
    v.as_object_mut().unwrap().remove("ranges_preflop");
    assert!(ler(&v).unwrap_err().contains("falta ranges"));
    // linha que não existe: sugere as mais próximas
    let mut v = base.clone();
    v["ranges_preflop"]["linha"] = json!("BTN raise 3.0, BB call");
    let e = ler(&v).unwrap_err();
    assert!(e.starts_with("situação teste: ") && e.contains("\"BTN raise 2.5, BB call\""), "{e}");
    // posições trocadas
    let mut v = base.clone();
    v["oop"] = json!("BTN");
    v["ip"] = json!("BB");
    assert!(ler(&v).unwrap_err().contains("fora de posição"));
    // formato diferente
    let mut v = base.clone();
    v["ranges_preflop"]["formato"] = json!("9max");
    assert!(ler(&v).unwrap_err().contains("difere"));
}

/// Além dos curados, os nós depois de um open e um call (squeeze, e o SB e o BB nessa linha) em
/// que a linha chega com alcance ≥ 3%; os squeezes curados abaixo de 3% saem.
#[test]
fn squeezes_pelo_alcance() {
    let a = arvore("6max.json");
    let curados: Vec<usize> = gerar_curados(&a).iter().map(|id| achar_id(&a, id).unwrap()).collect();
    let e = uniforme(&a);
    // uniforme: o alcance da linha é o produto de 1/(nº de ações) de cada nó do caminho
    let sq = achar_no(&a, "HJ raise 2.5, CO call", "BTN").unwrap();
    assert!(eh_open_e_call(&a, sq));
    assert!(!eh_open_e_call(&a, achar_no(&a, "HJ raise 2.5", "CO").unwrap()));
    assert!(!eh_open_e_call(&a, achar_no(&a, "HJ raise 2.5, CO raise 8.5", "HJ").unwrap()));
    let na = |linha: &str, quem: &str| a.nos[achar_no(&a, linha, quem).unwrap()].acoes.len() as f64;
    let esperado = 1.0 / (na("", "UTG") * na("", "HJ") * na("HJ raise 2.5", "CO"));
    assert!((alcance_da_linha(&a, &e, sq) - esperado).abs() < 1e-6, "{} {esperado}", alcance_da_linha(&a, &e, sq));
    // o BTN nunca paga o open do CO: as linhas "CO raise 2.5, BTN call" somem, curadas ou não
    let mut e2 = e.clone();
    let btn = achar_no(&a, "CO raise 2.5", "BTN").unwrap();
    let k_call = a.nos[btn].acoes.iter().position(|x| a.rotulo(*x) == "call").unwrap();
    let nb = a.nos[btn].acoes.len();
    for h in 0..169 {
        for k in 0..nb {
            e2.por_no[btn][k * 169 + h] = if k == k_call { 0.0 } else { 1.0 / (nb - 1) as f32 };
        }
    }
    let sb = achar_no(&a, "CO raise 2.5, BTN call", "SB").unwrap();
    let bb = achar_no(&a, "CO raise 2.5, BTN call", "BB").unwrap();
    assert!(curados.contains(&sb) && curados.contains(&bb));
    let nos = nos_a_exportar(&a, &e2, &curados);
    assert!(!nos.contains(&sb) && !nos.contains(&bb), "squeeze curado abaixo de 3% fica de fora");
    // todo nó exportado que é open e call passa de 3%, e todo open e call acima de 3% está lá
    for i in 0..a.nos.len() {
        if eh_open_e_call(&a, i) {
            let x = alcance_da_linha(&a, &e2, i);
            assert_eq!(nos.contains(&i), x >= ALCANCE_MIN_SQUEEZE, "{}: {x}", a.id(i));
        }
    }
    // os outros curados continuam, na ordem
    let resto: Vec<usize> = curados.iter().copied().filter(|i| !eh_open_e_call(&a, *i)).collect();
    assert_eq!(&nos[..resto.len()], &resto[..]);
    // com o BTN pagando sempre, o SB e o BB depois de "CO raise 2.5, BTN call" voltam
    let mut e3 = e.clone();
    let co = achar_no(&a, "", "CO").unwrap();
    for (no, quer) in [(co, "raise 2.5"), (btn, "call")] {
        let k = a.nos[no].acoes.iter().position(|x| a.rotulo(*x) == quer).unwrap();
        for h in 0..169 {
            for j in 0..a.nos[no].acoes.len() {
                e3.por_no[no][j * 169 + h] = if j == k { 1.0 } else { 0.0 };
            }
        }
    }
    let nos = nos_a_exportar(&a, &e3, &curados);
    assert!(nos.contains(&sb) && nos.contains(&bb));
}

/// O `formato` da tabela é o nome do arquivo (cenário de isolamento incluído) e os ids acompanham.
#[test]
fn formato_e_o_nome_do_arquivo() {
    let a = arvore("teste-hu-20bb.json");
    let r = constante(&a, 1.0, 1.0);
    let sol = solucao(&a, uniforme(&a), &r);
    let nos: Vec<usize> = gerar_curados(&a).iter().take(3).map(|id| achar_id(&a, id).unwrap()).collect();
    let t = tabela(&a, &sol, hu(), None, &nos, "teste", None).unwrap();
    assert_eq!(t.formato, "hu-20bb");
    let ids: Vec<String> = t.nos.iter().map(|n| n.id.clone()).collect();
    let u = com_nome_do_arquivo(t.clone(), "hu-20bb-iso");
    assert_eq!(u.formato, "hu-20bb-iso");
    for (n, id) in u.nos.iter().zip(&ids) {
        assert_eq!(n.id, id.replacen("hu-20bb:", "hu-20bb-iso:", 1));
    }
    assert_eq!(com_nome_do_arquivo(t.clone(), "hu-20bb"), t, "no formato base nada muda");
}
