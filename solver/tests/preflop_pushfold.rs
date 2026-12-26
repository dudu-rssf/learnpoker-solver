//! Teste de resposta conhecida do motor (sem ferramenta paga): push/fold heads-up, SB contra BB,
//! sem rake e sem ante, a 10 bb e a 15 bb.
//!
//! Referência mão a mão: `tests/dados/hu-pushfold-exato.json`, o equilíbrio do mesmo jogo
//! resolvido por um CFR+ independente em numpy (`preflop/validacao/pushfold.py`, 30.000
//! iterações, sobre a mesma `equity-hu.bin`; o sha256 dela está na fixture). Para cada mão, a
//! frequência de push (ou call) do motor tem de estar a até 0,05 da fixture, ou a mão tem de ser
//! indiferente (EV do push ou do call a até 0,01 bb do fold no motor ou na fixture): é uma mista,
//! e dois solves podem misturar diferente. O EV de cada mão em relação ao fold (o do call dado
//! que o BB está no nó) fica a até 0,02 bb do da fixture, e a porcentagem do range (por combos), a
//! até 0,5 p.p.
//!
//! Referência publicada (só os agregados): o equilíbrio de Nash do HoldemResources.net,
//! "HeadsUp Push/Fold Nash Equilibrium", aba "No Ante" (https://www.holdemresources.net/hune,
//! lida em 25/12/2026). A porcentagem dos combos que a tabela da página manda empurrar ou pagar,
//! calculada por nós com a regra dela (o SB empurra se o limite da mão passa do stack, o BB paga
//! se o stack não passa do limite): push 58,1% e call 37,3% a 10 bb; push 45,7% e call 28,8% a
//! 15 bb. A página diz que a tabela simplifica o equilíbrio (estratégias puras, sem as mistas),
//! então a tolerância contra ela é de 1 p.p.
//!
//! O motor roda com alvo de 0,001 bb/100 e tem de chegar a 0,01 bb/100 (a precisão do
//! `pushfold_10bb` de `preflop_cfr.rs`).
//!
//! Precisa da tabela de equity heads-up (`preflop/dados/equity-hu.bin`, `cargo run --release
//! --bin preflop-equity`, uns 23 min com todos os núcleos).
//!
//! O push/fold a 3 (BTN, SB e BB) é conferido contra o jogo exato a 3 jogadores em
//! `preflop_bunching.rs` (equilíbrio resolvido por nós, não um publicado).

use solver_learnpoker::preflop::arvore::{achar_no, ler_config, montar_arvore, Arvore, Config};
use solver_learnpoker::preflop::cfr::{ev_por_acao, resolver};
use solver_learnpoker::preflop::classes::{n_combos, CLASSES};
use solver_learnpoker::preflop::equity::{caminho_equity_hu, ler_equity_hu, EquityHu};
use solver_learnpoker::preflop::folhas::constante;
use solver_learnpoker::preflop::jogo::JogoPreflop;
use std::path::Path;
use std::sync::OnceLock;

/// Agregados da tabela do HoldemResources.net (% dos combos), por stack: (stack, push do SB, call do BB).
const HRC_PCT: [(f64, f64, f64); 2] = [(10.0, 58.1, 37.3), (15.0, 45.7, 28.8)];

const TOL_FREQ: f64 = 0.05;
const TOL_EV_INDIFERENTE: f64 = 0.01;
const TOL_EV: f64 = 0.02;
const TOL_RANGE_FIXTURE: f64 = 0.5;
const TOL_RANGE_HRC: f64 = 1.0;
const ALVO_BB100: f64 = 0.001;
const PRECISAO_BB100: f64 = 0.01;

fn hu() -> &'static EquityHu {
    static T: OnceLock<EquityHu> = OnceLock::new();
    T.get_or_init(|| ler_equity_hu(&caminho_equity_hu()).expect("rode `cargo run --release --bin preflop-equity`"))
}

fn fixture() -> &'static serde_json::Value {
    static T: OnceLock<serde_json::Value> = OnceLock::new();
    T.get_or_init(|| {
        let caminho = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dados/hu-pushfold-exato.json");
        serde_json::from_str(&std::fs::read_to_string(caminho).unwrap()).unwrap()
    })
}

fn vetor(v: &serde_json::Value) -> Vec<f64> {
    let x: Vec<f64> = v.as_array().expect("vetor na fixture").iter().map(|x| x.as_f64().unwrap()).collect();
    assert_eq!(x.len(), 169);
    x
}

/// A config de push/fold de 10 bb com o stack (e todos os tamanhos) trocado.
fn config(stack: f64) -> Config {
    let caminho = Path::new(env!("CARGO_MANIFEST_DIR")).join("preflop/config/teste-hu-pushfold-10bb.json");
    let mut c = ler_config(&caminho).unwrap();
    c.formato = format!("hu-pushfold-{stack}bb");
    c.stack_bb = stack;
    let t = &mut c.tamanhos;
    for x in [
        &mut t.open, &mut t.open_sb, &mut t.tres_ip, &mut t.tres_oop, &mut t.tres_bb_vs_sb, &mut t.quatro,
        &mut t.quatro_vs_squeeze, &mut t.bvb_limp_raise, &mut t.bvb_tres_limp, &mut t.bvb_quatro_limp,
        &mut t.bvb_quatro_raise,
    ] {
        *x = stack;
    }
    assert_eq!(c.rake.taxa, 0.0);
    c
}

fn pct(freq: &[f64]) -> f64 {
    100.0 * (0..169).map(|h| n_combos(h) as f64 * freq[h]).sum::<f64>() / 1326.0
}

/// Compara uma decisão (push do SB ou call do BB) com a fixture e com o agregado do HRC; devolve
/// as falhas.
fn conferir(nome: &str, stack: f64, freq: &[f64], ev: &[f64], fx_freq: &[f64], fx_ev: &[f64], hrc: f64) -> Vec<String> {
    let (mut erradas, mut mistas, mut pior_ev) = (Vec::new(), Vec::new(), (0.0_f64, ""));
    for h in 0..169 {
        if ev[h].is_finite() && (ev[h] - fx_ev[h]).abs() > pior_ev.0 {
            pior_ev = ((ev[h] - fx_ev[h]).abs(), CLASSES[h]);
        }
        if (freq[h] - fx_freq[h]).abs() > TOL_FREQ {
            let texto = format!("{} (freq {:.3} contra {:.3}, EV {:+.4} contra {:+.4} bb)", CLASSES[h], freq[h], fx_freq[h], ev[h], fx_ev[h]);
            if ev[h].abs() <= TOL_EV_INDIFERENTE || fx_ev[h].abs() <= TOL_EV_INDIFERENTE {
                mistas.push(texto);
            } else {
                erradas.push(texto);
            }
        }
    }
    let (nosso, fx) = (pct(freq), pct(fx_freq));
    println!(
        "  {nome}: motor {nosso:.2}%, fixture {fx:.2}%, HRC {hrc:.1}% dos combos; maior diferença de EV {:.4} bb ({}); mistas: {mistas:?}; fora: {erradas:?}",
        pior_ev.0, pior_ev.1
    );
    let mut falhas = Vec::new();
    if !erradas.is_empty() {
        falhas.push(format!("{nome} a {stack} bb, fora da fixture: {erradas:?}"));
    }
    if pior_ev.0 > TOL_EV {
        falhas.push(format!("{nome} a {stack} bb: EV de {} a {:.4} bb da fixture", pior_ev.1, pior_ev.0));
    }
    if (nosso - fx).abs() > TOL_RANGE_FIXTURE {
        falhas.push(format!("{nome} a {stack} bb: {nosso:.2}% contra {fx:.2}% da fixture"));
    }
    if (nosso - hrc).abs() > TOL_RANGE_HRC {
        falhas.push(format!("{nome} a {stack} bb: {nosso:.2}% contra {hrc:.1}% do HRC"));
    }
    falhas
}

fn resolver_stack(stack: f64) {
    let a: Arvore = montar_arvore(&config(stack)).unwrap();
    assert_eq!(a.rotulos(0), ["fold".to_string(), format!("allin {stack:.1}")]);
    let bb = achar_no(&a, "SB allin", "BB").unwrap();
    assert_eq!(a.rotulos(bb), ["fold", "call"]);
    let r = constante(&a, 1.0, 1.0); // sem folha de flop: não é usado
    let j = JogoPreflop::novo(&a, hu(), None, &r).unwrap();
    let (e, rel) = resolver(&j, 200_000, ALVO_BB100, &[]);
    println!("{stack} bb: {} iterações, {:.5} bb/100, {:.1} s", rel.iteracoes, rel.soma_bb100, rel.segundos);
    assert!(rel.soma_bb100 <= PRECISAO_BB100, "{rel:?}");
    let push: Vec<f64> = (0..169).map(|h| f64::from(e.por_no[0][169 + h])).collect();
    let call: Vec<f64> = (0..169).map(|h| f64::from(e.por_no[bb][169 + h])).collect();
    let (ev_sb, ev_bb) = (ev_por_acao(&j, &e, 0), ev_por_acao(&j, &e, bb));
    assert!(ev_sb[0].iter().chain(&ev_bb[0]).all(|&x| x == 0.0), "EV do fold deveria ser 0");
    let fx = &fixture()["stacks"][format!("{stack}")];
    assert!(fx.is_object(), "a fixture não tem o stack {stack}");
    let &(_, hrc_push, hrc_call) = HRC_PCT.iter().find(|x| x.0 == stack).unwrap();
    let mut falhas = conferir("push do SB", stack, &push, &ev_sb[1], &vetor(&fx["push"]), &vetor(&fx["ev_push"]), hrc_push);
    falhas.extend(conferir("call do BB", stack, &call, &ev_bb[1], &vetor(&fx["call"]), &vetor(&fx["ev_call"]), hrc_call));
    assert!(falhas.is_empty(), "{falhas:#?}");
}

/// A fixture tem os dois stacks, os quatro vetores e as classes na ordem do motor.
#[test]
fn fixture_bem_formada() {
    let f = fixture();
    let classes: Vec<&str> = f["classes"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert_eq!(classes, CLASSES);
    assert_eq!(f["equity_hu_sha256"].as_str().unwrap().len(), 64);
    for s in ["10", "15"] {
        let x = &f["stacks"][s];
        for k in ["push", "call", "ev_push", "ev_call"] {
            vetor(&x[k]);
        }
        assert!((pct(&vetor(&x["push"])) - x["push_pct"].as_f64().unwrap()).abs() < 1e-3);
        assert!((pct(&vetor(&x["call"])) - x["call_pct"].as_f64().unwrap()).abs() < 1e-3);
    }
}

#[test]
fn nash_pushfold_10bb() {
    resolver_stack(10.0);
}

#[test]
fn nash_pushfold_15bb() {
    resolver_stack(15.0);
}
