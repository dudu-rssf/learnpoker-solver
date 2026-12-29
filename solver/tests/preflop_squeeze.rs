//! Cenários de squeeze contra um cold caller declarado: trava do perfil, nós exportados e EV.

use solver_learnpoker::preflop::arvore::{achar_no, ler_config, montar_arvore, Arvore};
use solver_learnpoker::preflop::cfr::{ev_por_acao, resolver};
use solver_learnpoker::preflop::classes::classe;
use solver_learnpoker::preflop::equity::{caminho_equity_hu, ler_equity_hu, EquityHu};
use solver_learnpoker::preflop::equity3::{caminho_equity3, ler_equity3, Equity3};
use solver_learnpoker::preflop::exportar::{coldcaller_da_config, com_nome_do_arquivo, nos_squeeze, tabela};
use solver_learnpoker::preflop::folhas::semente;
use solver_learnpoker::preflop::jogo::{no_coldcaller, pesos_do_range, travas, JogoPreflop};
use solver_learnpoker::preflop::pontofixo::SolucaoPreflop;
use std::collections::BTreeMap;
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
fn arvore_squeeze() {
    let a = arvore("6max-squeeze-CO.json");
    // a árvore é a do 6-max
    assert_eq!(a.nos.len(), arvore("6max.json").nos.len());
    let i = no_coldcaller(&a).unwrap();
    assert_eq!(a.id(i), "6max:HJ raise 2.5|CO");
    let ids: Vec<String> = nos_squeeze(&a).iter().map(|&j| a.id(j)).collect();
    assert_eq!(ids, ["6max:HJ raise 2.5, CO call|BTN", "6max:HJ raise 2.5, CO call|SB", "6max:HJ raise 2.5, CO call|BB"]);
    let b = arvore("6max-squeeze-BTN.json");
    let ids: Vec<String> = nos_squeeze(&b).iter().map(|&j| b.id(j)).collect();
    assert_eq!(ids, ["6max:CO raise 2.5, BTN call|SB", "6max:CO raise 2.5, BTN call|BB"]);
    // a trava: call com o peso do range, fold no resto, 3-bet nunca
    let c = config("6max-squeeze-CO.json");
    let w = pesos_do_range(&c.coldcaller.as_ref().unwrap().range).unwrap();
    let t = travas(&a).unwrap();
    let tr = t.iter().find(|x| x.no == i).expect("trava do cold caller");
    let rot = a.rotulos(i);
    let (kf, kc) = (rot.iter().position(|x| x == "fold").unwrap(), rot.iter().position(|x| x == "call").unwrap());
    for h in 0..169 {
        assert!((tr.estrategia[kc * 169 + h] - w[h] as f32).abs() < 1e-6);
        assert!((tr.estrategia[kf * 169 + h] - (1.0 - w[h] as f32)).abs() < 1e-6);
    }
    let (jj, qq, aks) = (classe("JJ").unwrap(), classe("QQ").unwrap(), classe("AKs").unwrap());
    assert_eq!((w[jj], w[qq], w[aks]), (1.0, 0.0, 0.0), "o perfil paga JJ e não paga QQ nem AKs");
    // config errada: quem paga antes de quem abre, ou o BB
    for (abre, paga) in [("CO", "HJ"), ("CO", "BB")] {
        let mut c = config("6max-squeeze-CO.json");
        let cc = c.coldcaller.as_mut().unwrap();
        cc.abre = abre.into();
        cc.posicao = paga.into();
        assert!(no_coldcaller(&montar_arvore(&c).unwrap()).is_err(), "{abre} {paga}");
    }
}

/// Resolve o cenário: a trava segura o cold caller, e o BTN com AA prefere o squeeze ao call.
#[test]
fn squeeze_contra_o_perfil() {
    let a = arvore("6max-squeeze-CO.json");
    let r = semente(&a);
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let t = travas(&a).unwrap();
    let (e, rel) = resolver(&j, 300, 0.5, &t);
    println!("{} iterações, {:.3} bb/100", rel.iteracoes, rel.soma_bb100);
    for tr in &t {
        for (k, x) in tr.estrategia.iter().enumerate() {
            assert!((e.por_no[tr.no][k] - x).abs() < 1e-6, "a trava {} mudou", a.id(tr.no));
        }
    }
    let btn = achar_no(&a, "HJ raise 2.5, CO call", "BTN").unwrap();
    let ev = ev_por_acao(&j, &e, btn);
    let rot = a.rotulos(btn);
    let k = |r: &str| rot.iter().position(|x| x.starts_with(r)).unwrap();
    let aa = classe("AA").unwrap();
    let (sq, call) = (ev[k("raise")][aa], ev[k("call")][aa]);
    println!("BTN AA: squeeze {sq:.2} bb, call {call:.2} bb");
    assert!(sq > call && sq > 0.0, "squeeze {sq} call {call}");
    // a tabela do cenário: só os nós depois do cold call, com o perfil nas premissas
    let sol = SolucaoPreflop {
        formato: a.config.formato.clone(),
        rodada: 0,
        hash: "x".into(),
        hash_config: "cfg".into(),
        amortecida: false,
        iteracoes: rel.iteracoes,
        soma_bb100: rel.soma_bb100,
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
        nos: (0..a.nos.len()).map(|x| a.id(x)).collect(),
        estrategia: e.por_no.clone(),
    };
    let t = tabela(&a, &sol, hu(), Some(tres()), &nos_squeeze(&a), "teste", None).unwrap();
    let mut tab = com_nome_do_arquivo(t, "6max-squeeze-CO");
    tab.premissas.coldcaller = coldcaller_da_config(&a);
    assert_eq!(tab.formato, "6max-squeeze-CO");
    let ids: Vec<&str> = tab.nos.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(
        ids,
        ["6max-squeeze-CO:HJ raise 2.5, CO call|BTN", "6max-squeeze-CO:HJ raise 2.5, CO call|SB", "6max-squeeze-CO:HJ raise 2.5, CO call|BB"]
    );
    let cc = tab.premissas.coldcaller.as_ref().unwrap();
    assert_eq!((cc.abre.as_str(), cc.posicao.as_str()), ("HJ", "CO"));
    let v = serde_json::to_value(&tab).unwrap();
    assert!(v["premissas"]["coldcaller"]["range"].as_str().unwrap().starts_with("JJ-22"));
    assert!(v["premissas"].get("limper").is_none());
}
