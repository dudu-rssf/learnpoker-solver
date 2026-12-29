//! Cenários de isolar limpers : árvore, perfil travado do limper e EV do iso.

use solver_learnpoker::preflop::arvore::{achar_no, ler_config, montar_arvore, Arvore};
use solver_learnpoker::preflop::cfr::{ev_por_acao, melhor_resposta, melhor_resposta_com, resolver};
use solver_learnpoker::preflop::classes::classe;
use solver_learnpoker::preflop::equity::{caminho_equity_hu, ler_equity_hu, EquityHu};
use solver_learnpoker::preflop::equity3::{caminho_equity3, ler_equity3, Equity3};
use solver_learnpoker::preflop::exportar::{limper_da_config, nos_iso, tabela};
use solver_learnpoker::preflop::pontofixo::SolucaoPreflop;
use std::collections::BTreeMap;
use solver_learnpoker::preflop::folhas::semente;
use solver_learnpoker::preflop::jogo::{nos_contra_iso, pesos_do_range, travas, JogoPreflop};
use std::path::Path;
use std::sync::OnceLock;

fn config(nome: &str) -> solver_learnpoker::preflop::arvore::Config {
    ler_config(&Path::new(env!("CARGO_MANIFEST_DIR")).join("preflop/config").join(nome)).unwrap()
}

fn arvore(nome: &str) -> Arvore {
    montar_arvore(&config(nome)).unwrap()
}

fn hu() -> &'static EquityHu {
    static T: OnceLock<EquityHu> = OnceLock::new();
    T.get_or_init(|| ler_equity_hu(&caminho_equity_hu()).expect("rode `preflop-equity`"))
}

fn tres() -> &'static Equity3 {
    static T: OnceLock<Equity3> = OnceLock::new();
    T.get_or_init(|| ler_equity3(&caminho_equity3()).expect("rode `preflop-equity --tres`"))
}

#[test]
fn arvore_iso() {
    let a = arvore("6max-iso-HJ.json");
    let rot = |linha: &str, p: &str| a.rotulos(achar_no(&a, linha, p).unwrap());
    assert_eq!(rot("", "HJ"), ["fold", "limp 1.0", "raise 2.5"]);
    // iso de 4 bb em posição, 5 bb dos blinds; 1 bb a mais por limper
    assert_eq!(rot("HJ limp", "CO"), ["fold", "limp 1.0", "raise 4.0"]);
    assert_eq!(rot("HJ limp", "SB"), ["fold", "limp 1.0", "raise 5.0"]);
    assert_eq!(rot("HJ limp", "BB"), ["check", "raise 5.0"]);
    assert_eq!(rot("HJ limp, CO limp", "BTN"), ["fold", "raise 5.0"]);
    assert_eq!(rot("HJ limp, SB limp", "BB"), ["check", "raise 6.0"]);
    assert_eq!(rot("HJ limp, BTN raise 4.0", "HJ"), ["fold", "call", "raise 13.0"]);
    // o resto da árvore é a do 6-max: o UTG abre igual
    assert_eq!(rot("", "UTG"), ["fold", "raise 2.5"]);
    assert_eq!(nos_iso(&a).len(), 4);
    assert_eq!(nos_contra_iso(&a).len(), 4);
    for nome in ["6max-iso-CO.json", "9max-iso-MP.json"] {
        let a = arvore(nome);
        assert!(!nos_iso(&a).is_empty());
    }
    // config errada
    let mut c = config("6max-iso-HJ.json");
    c.limper.as_mut().unwrap().posicao = "BB".into();
    assert!(montar_arvore(&c).unwrap_err().contains("blind"));
    let mut c = config("6max-iso-HJ.json");
    c.tamanhos.iso = None;
    assert!(montar_arvore(&c).unwrap_err().contains("iso"));
    let mut c = config("6max-iso-HJ.json");
    c.limp_so_sb = true;
    assert!(montar_arvore(&c).is_err());
}

struct Solucao {
    a: Arvore,
    e: solver_learnpoker::preflop::cfr::Estrategia,
    rel: solver_learnpoker::preflop::cfr::Relatorio,
    t: Vec<solver_learnpoker::preflop::cfr::Trava>,
}

fn solucao() -> &'static Solucao {
    static S: OnceLock<Solucao> = OnceLock::new();
    S.get_or_init(|| {
        let a = arvore("6max-iso-HJ.json");
        let t = travas(&a).unwrap();
        let r = Box::leak(Box::new(semente(&a)));
        let a2: &'static Arvore = Box::leak(Box::new(a.clone()));
        let j = JogoPreflop::novo(a2, hu(), Some(tres()), r).unwrap();
        let (e, rel) = resolver(&j, 5000, 0.5, &t);
        println!("iso HJ: {} iterações, {:.1} s, soma {:.3} bb/100", rel.iteracoes, rel.segundos, rel.soma_bb100);
        Solucao { a, e, rel, t }
    })
}

#[test]
fn trava_mantem_limper() {
    let s = solucao();
    let a = &s.a;
    let w = pesos_do_range(&a.config.limper.as_ref().unwrap().range).unwrap();
    let raiz_hj = achar_no(a, "", "HJ").unwrap();
    for h in 0..169 {
        // fold, limp, raise
        assert!((f64::from(s.e.por_no[raiz_hj][169 + h]) - w[h]).abs() < 1e-6);
        assert_eq!(s.e.por_no[raiz_hj][2 * 169 + h], 0.0);
    }
    assert_eq!(w[classe("55").unwrap()], 1.0);
    assert_eq!(w[classe("AA").unwrap()], 0.0);
    // contra o isolamento, paga sempre
    let i = achar_no(a, "HJ limp, BTN raise 4.0", "HJ").unwrap();
    assert!(s.e.por_no[i][169..2 * 169].iter().all(|&x| x == 1.0));
    // os nós travados são estes cinco
    assert_eq!(s.t.len(), 5);
}

#[test]
fn iso_ganha_com_premium() {
    let s = solucao();
    let a = &s.a;
    let r = semente(a);
    let j = JogoPreflop::novo(a, hu(), Some(tres()), &r).unwrap();
    for pos in ["CO", "BTN"] {
        let no = achar_no(a, "HJ limp", pos).unwrap();
        let ev = ev_por_acao(&j, &s.e, no);
        // fold, limp, raise 4.0
        for mao in ["AA", "AKs"] {
            let h = classe(mao).unwrap();
            println!("{pos} {mao}: limp {:+.2} bb, iso {:+.2} bb", ev[1][h], ev[2][h]);
            assert!(ev[2][h] > 0.0 && ev[2][h] > ev[1][h], "{pos} {mao}: limp {}, iso {}", ev[1][h], ev[2][h]);
        }
    }
}

#[test]
fn exploitability_sem_travados() {
    let s = solucao();
    let a = &s.a;
    let r = semente(a);
    let j = JogoPreflop::novo(a, hu(), Some(tres()), &r).unwrap();
    assert!(s.rel.soma_bb100 <= 0.5, "{}", s.rel.soma_bb100);
    let hj = a.posicao("HJ").unwrap();
    // o ganho do HJ com as travas ignora os nós travados; sem elas, o perfil é explorável
    let com = melhor_resposta_com(&j, &s.e, hj, &s.t);
    let sem = melhor_resposta(&j, &s.e, hj);
    println!("HJ: ganho de melhor resposta {:.3} bb/100 com as travas, {:.3} sem", 100.0 * com, 100.0 * sem);
    assert!(sem > com + 0.001, "o perfil travado deveria ser explorável: {sem} contra {com}");
}

#[test]
fn tabela_iso() {
    let s = solucao();
    let a = &s.a;
    let r = semente(a);
    let sol = SolucaoPreflop {
        formato: a.config.formato.clone(),
        rodada: 0,
        hash: "x".into(),
        hash_config: "cfg".into(),
        amortecida: false,
        iteracoes: s.rel.iteracoes,
        soma_bb100: s.rel.soma_bb100,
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
        estrategia: s.e.por_no.clone(),
    };
    let t = tabela(a, &sol, hu(), Some(tres()), &nos_iso(a), "teste", limper_da_config(a)).unwrap();
    let ids: Vec<&str> = t.nos.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["6max:HJ limp|CO", "6max:HJ limp|BTN", "6max:HJ limp|SB", "6max:HJ limp|BB"]);
    let l = t.premissas.limper.as_ref().unwrap();
    assert_eq!(l.posicao, "HJ");
    assert!(l.range.starts_with("99-22"));
    let co = &t.nos[0];
    let rot: Vec<&str> = co.acoes.iter().map(|x| x.rotulo.as_str()).collect();
    assert_eq!(rot, ["Fold", "Limp", "Raise 4 bb"]);
    assert_eq!(co.acoes[2].id, "raise-4");
    // o CO chega com tudo (ninguém antes dele agiu além do limper)
    assert!(co.maos.values().all(|m| m.chegada == Some(1.0)));
    let destino = Path::new(env!("CARGO_TARGET_TMPDIR")).join("6max-iso-HJ.json");
    std::fs::write(&destino, serde_json::to_string(&t).unwrap()).unwrap();
}

/// Um cenário resolve só a rodada 0 dele com o R final da mesa, e as tabelas dizem a rodada desse
/// R (o `rodada` dos fatores do final/ da mesa) e o hash da config do cenário; final/ com rodadas
/// misturadas é recusado.
#[test]
fn cenario_diz_a_rodada_da_mesa() {
    use solver_learnpoker::preflop::exportar::ev_por_posicao;
    use solver_learnpoker::preflop::pontofixo::{familias_da_arvore, ler_solucao, rodar, ParametrosLaco};
    use solver_learnpoker::preflop::realizacao::FatoresFamilia;
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cenario-rodada");
    let _ = std::fs::remove_dir_all(&dir);
    let config = raiz.join("preflop/config/6max-iso-HJ.json");
    let a = arvore("6max-iso-HJ.json");
    let final_mesa = dir.join("realizacao/6max/final");
    let gravar_com = |rodada: u32, outra: Option<&str>, rho: Option<f64>| {
        std::fs::create_dir_all(&final_mesa).unwrap();
        for fam in familias_da_arvore(&a) {
            let f = FatoresFamilia {
                familia: fam.clone(),
                r: [vec![0.85; 169], vec![1.0; 169]],
                parte_media: [vec![0.0; 169], vec![0.0; 169]],
                eq_flops: [vec![0.0; 169], vec![0.0; 169]],
                n_flops: 15,
                exploitability_media_pct: 0.5,
                rho,
                avisos: vec![],
                fonte: Some("solver".into()),
                hash_config: Some("mesa".into()),
                rodada: Some(if Some(fam.as_str()) == outra { rodada + 1 } else { rodada }),
            };
            std::fs::write(final_mesa.join(format!("{fam}.json")), serde_json::to_string(&f).unwrap()).unwrap();
        }
    };
    let gravar = |rodada: u32, outra: Option<&str>| gravar_com(rodada, outra, Some(0.9));
    gravar(2, None);
    let mut p = ParametrosLaco::producao(config.clone(), raiz, "6max");
    p.ate_rodada = 0;
    p.max_iter = 20;
    p.base = vec![final_mesa.clone()];
    p.pasta_saida = dir.join("saida");
    p.pasta_realizacao = dir.join("realizacao/6max-iso-HJ");
    let res = rodar(&p, hu(), Some(tres()), &mut |_| {}).unwrap();
    let sol = ler_solucao(&res.final_).unwrap();
    assert_eq!(sol.rodada, 0);
    assert_eq!(sol.rodada_base, Some(2));
    assert_eq!(sol.rodada_da_tabela(), 2);
    assert_ne!(sol.hash_config, "mesa", "o hash é o da config do cenário");
    let ev = ev_por_posicao(&a, &sol, hu(), Some(tres())).unwrap();
    assert_eq!((ev.fonte.as_str(), ev.rodada, ev.hash_config.as_str()), ("solver", 2, sol.hash_config.as_str()));
    let j: serde_json::Value = serde_json::to_value(&ev).unwrap();
    assert_eq!((j["fonte"].as_str(), j["rodada"].as_u64(), j["hashConfig"].as_str()), (Some("solver"), Some(2), Some(sol.hash_config.as_str())));
    // a mesa convergiu numa rodada nova com o mesmo R (final/ diz 3): a solução do cenário vem do
    // cache (mesmo hash), mas tem de dizer a rodada nova, no resultado e no arquivo
    gravar(3, None);
    let res3 = rodar(&p, hu(), Some(tres()), &mut |_| {}).unwrap();
    assert_eq!(res3.solves_preflop, 0, "com o mesmo R a solução vem do cache");
    let sol3 = ler_solucao(&res3.final_).unwrap();
    assert_eq!((sol3.hash.as_str(), sol3.rodada_base), (sol.hash.as_str(), Some(3)));
    assert_eq!(sol3.rodada_da_tabela(), 3);
    let r0 = ler_solucao(&dir.join("saida/6max-iso-HJ-r0.json")).unwrap();
    assert_eq!(r0.rodada_base, Some(3));
    // rodadas misturadas no final/ da mesa: erro
    let fam = familias_da_arvore(&a)[0].clone();
    gravar(2, Some(&fam));
    let erro = rodar(&p, hu(), Some(tres()), &mut |_| {}).unwrap_err();
    assert!(erro.contains("mistura rodadas"), "{erro}");
    // o alarme de conservação também vale para o cenário (só a rodada 0): os dois números ficam
    // na solução e no EV por posição, e com o teto abaixo de qualquer excesso sai o aviso
    // a diferença é feita antes de gravar e os três números são lidos de volta do JSON um a um: o
    // último bit pode não fechar (0,3504336917377532 contra 0,35043369173775324)
    assert!((sol.excesso_realizacao_bb100 - (sol.lacuna_conservacao_bb100 - sol.lacuna_r1_bb100)).abs() < 1e-12);
    assert!(sol.excesso_realizacao_bb100.abs() < 1.0, "{}", sol.excesso_realizacao_bb100);
    assert!(res.avisos.iter().all(|a| !a.contains("excesso")), "{:?}", res.avisos);
    assert!((ev.excesso_realizacao_bb100 - (ev.lacuna_com_r_bb100 - ev.lacuna_conservacao_bb100)).abs() < 0.011, "{ev:?}");
    gravar(3, None);
    let mut q = p.clone();
    q.max_excesso_bb100 = -1.0;
    let alarme = rodar(&q, hu(), Some(tres()), &mut |_| {}).unwrap();
    assert_eq!(alarme.solves_preflop, 0);
    assert!(alarme.avisos.iter().any(|a| a.starts_with("r0: excesso de realização")), "{:?}", alarme.avisos);
    // fatores da mesa sem ρ (medidos antes da divisão conservativa): recusados
    gravar_com(3, None, None);
    let erro = rodar(&p, hu(), Some(tres()), &mut |_| {}).unwrap_err();
    assert!(erro.contains("não têm ρ"), "{erro}");
}
