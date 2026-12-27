//! Motor DCFR: Kuhn poker (valor conhecido), push/fold heads-up a 10 bb, determinismo e travas.

use solver_learnpoker::preflop::cfr::{
    ev_por_acao, melhor_resposta, melhor_resposta_com, resolver, valores, FilhoJ, JogoAbstrato, NoView, Trava,
};
use solver_learnpoker::preflop::classes::{classe, n_combos};
use solver_learnpoker::preflop::equity::{caminho_equity_hu, ler_equity_hu, EquityHu};

// ---------- Kuhn poker: J, Q, K; ante 1; aposta 1 ----------

struct Kuhn {
    nos: Vec<(usize, Vec<FilhoJ>, Option<usize>, f64)>,
    prior: Vec<f64>,
    q: Vec<f64>,
}

/// Folhas: (pote, vencedor por fold ou None no showdown, investido de cada um).
const FOLHAS_KUHN: [(f64, Option<usize>, [f64; 2]); 5] = [
    (2.0, None, [1.0, 1.0]),    // check, check
    (3.0, Some(1), [1.0, 2.0]), // check, bet, fold
    (4.0, None, [2.0, 2.0]),    // check, bet, call
    (3.0, Some(0), [2.0, 1.0]), // bet, fold
    (4.0, None, [2.0, 2.0]),    // bet, call
];

fn kuhn() -> Kuhn {
    use FilhoJ::{Folha as L, No as N};
    let nos = vec![
        (0, vec![N(1), N(3)], None, 1.0),    // P1: check, bet
        (1, vec![L(0), N(2)], None, 1.0),    // P2 depois do check: check, bet
        (0, vec![L(1), L(2)], Some(0), 1.0), // P1 depois de check, bet: fold, call
        (1, vec![L(3), L(4)], Some(0), 1.0), // P2 depois do bet: fold, call
    ];
    let mut q = vec![0.5; 9];
    for h in 0..3 {
        q[h * 3 + h] = 0.0;
    }
    Kuhn { nos, prior: vec![1.0 / 3.0; 3], q }
}

impl JogoAbstrato for Kuhn {
    fn n_jogadores(&self) -> usize {
        2
    }
    fn n_maos(&self) -> usize {
        3
    }
    fn n_nos(&self) -> usize {
        self.nos.len()
    }
    fn raiz(&self) -> FilhoJ {
        FilhoJ::No(0)
    }
    fn no(&self, i: usize) -> NoView<'_> {
        let (j, f, fold, inv) = &self.nos[i];
        NoView { jogador: *j, filhos: f, fold: *fold, investido: *inv }
    }
    fn prior(&self, _: usize) -> &[f64] {
        &self.prior
    }
    fn condicional(&self) -> &[f64] {
        &self.q
    }
    fn valor_folha(&self, folha: usize, jogador: usize, alc: &[Vec<f64>], saida: &mut [f64]) {
        let (pote, vencedor, inv) = FOLHAS_KUHN[folha];
        let outro = 1 - jogador;
        for h in 0..3 {
            saida[h] = match vencedor {
                Some(v) => {
                    assert_eq!(v, jogador, "o motor só chama a folha com o herói na mão");
                    pote - inv[jogador]
                }
                None => (0..3)
                    .map(|v| {
                        let ganha = if h > v { pote } else { 0.0 };
                        self.q[h * 3 + v] * alc[outro][v] * (ganha - inv[jogador])
                    })
                    .sum(),
            };
        }
    }
}

#[test]
fn kuhn_valor() {
    let k = kuhn();
    let (e, rel) = resolver(&k, 10_000, 0.0, &[]);
    let v = valores(&k, &e);
    println!("Kuhn: valor P1 {:.5}, exploitability {:?}", v[0], rel.ganho_br_por_jogador_bb100);
    assert!((v[0] + 1.0 / 18.0).abs() <= 0.002, "valor do P1 {}", v[0]);
    assert!((v[0] + v[1]).abs() <= 1e-12);
    let expl = melhor_resposta(&k, &e, 0) + melhor_resposta(&k, &e, 1);
    assert!(expl <= 0.001, "exploitability {expl}");
    assert!((rel.soma_bb100 / 100.0 - expl).abs() < 1e-9);
    // com o K, o P2 sempre paga o bet; com o J, nunca
    let paga = |h: usize| e.por_no[3][3 + h];
    assert!(paga(2) > 0.999 && paga(0) < 0.001, "{:?}", e.por_no[3]);
}

#[test]
fn deterministico() {
    let k = kuhn();
    let (a, _) = resolver(&k, 500, 0.0, &[]);
    let (b, _) = resolver(&k, 500, 0.0, &[]);
    assert_eq!(a, b);
    let t = tabela();
    let p = PushFold::novo(&t);
    let (a, _) = resolver(&p, 300, 0.0, &[]);
    let um = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let (b, _) = um.install(|| resolver(&p, 300, 0.0, &[]));
    assert_eq!(a, b);
}

#[test]
fn trava_respeitada() {
    let k = kuhn();
    // P2 sempre paga o bet (não é o equilíbrio: com o J, pagar perde)
    let trava = Trava { no: 3, estrategia: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0] };
    let (e, rel) = resolver(&k, 5_000, 0.0, std::slice::from_ref(&trava));
    assert_eq!(e.por_no[3], trava.estrategia);
    // contra quem sempre paga, o P1 não blefa com o J e aposta o K
    assert!(e.por_no[0][3] < 0.01, "J aposta {}", e.por_no[0][3]);
    assert!(e.por_no[0][3 + 2] > 0.99, "K aposta {}", e.por_no[0][3 + 2]);
    // o ganho do P2 ignora o nó travado; sem a trava a melhor resposta dele ganha mais
    let com = melhor_resposta_com(&k, &e, 1, std::slice::from_ref(&trava));
    let sem = melhor_resposta(&k, &e, 1);
    assert!((rel.ganho_br_por_jogador_bb100[1] / 100.0 - com).abs() < 1e-12);
    assert!(sem > com + 0.01, "sem trava {sem}, com trava {com}");
}

// ---------- Push/fold heads-up a 10 bb, sem rake ----------

fn tabela() -> EquityHu {
    ler_equity_hu(&caminho_equity_hu()).unwrap_or_else(|e| panic!("{e}: rode `preflop-equity`"))
}

struct PushFold<'a> {
    t: &'a EquityHu,
    prior: Vec<f64>,
    q: Vec<f64>,
    nos: Vec<(usize, Vec<FilhoJ>, Option<usize>, f64)>,
}

impl<'a> PushFold<'a> {
    fn novo(t: &'a EquityHu) -> Self {
        use FilhoJ::{Folha as L, No as N};
        let prior = (0..169).map(|h| n_combos(h) as f64 / 1326.0).collect();
        let mut q = vec![0.0; 169 * 169];
        for h in 0..169 {
            for v in 0..169 {
                q[h * 169 + v] = f64::from(t.pares[h * 169 + v]) / (n_combos(h) as f64 * 1225.0);
            }
        }
        let nos = vec![(0, vec![L(0), N(1)], Some(0), 0.5), (1, vec![L(1), L(2)], Some(0), 1.0)];
        PushFold { t, prior, q, nos }
    }
}

impl JogoAbstrato for PushFold<'_> {
    fn n_jogadores(&self) -> usize {
        2
    }
    fn n_maos(&self) -> usize {
        169
    }
    fn n_nos(&self) -> usize {
        2
    }
    fn raiz(&self) -> FilhoJ {
        FilhoJ::No(0)
    }
    fn no(&self, i: usize) -> NoView<'_> {
        let (j, f, fold, inv) = &self.nos[i];
        NoView { jogador: *j, filhos: f, fold: *fold, investido: *inv }
    }
    fn prior(&self, _: usize) -> &[f64] {
        &self.prior
    }
    fn condicional(&self) -> &[f64] {
        &self.q
    }
    fn valor_folha(&self, folha: usize, jogador: usize, alc: &[Vec<f64>], saida: &mut [f64]) {
        match folha {
            0 => saida.iter_mut().for_each(|s| *s = 0.5), // SB fold: o BB leva 1,5 e pôs 1
            1 => saida.iter_mut().for_each(|s| *s = 1.0), // BB fold: o SB leva 11 e pôs 10
            _ => {
                let outro = 1 - jogador;
                for h in 0..169 {
                    saida[h] = (0..169)
                        .map(|v| self.q[h * 169 + v] * alc[outro][v] * (20.0 * self.t.eq_f64(h, v) - 10.0))
                        .sum();
                }
            }
        }
    }
}

#[test]
fn pushfold_10bb() {
    let t = tabela();
    let p = PushFold::novo(&t);
    let (e, rel) = resolver(&p, 20_000, 0.01, &[]);
    println!("push/fold: {} iterações, {:.4} bb/100, {:.1} s", rel.iteracoes, rel.soma_bb100, rel.segundos);
    assert!(rel.soma_bb100 <= 0.01, "{rel:?}");
    let aa = classe("AA").unwrap();
    assert!(e.por_no[0][169 + aa] >= 0.999);
    assert!(e.por_no[1][169 + aa] >= 0.999);
    let v = valores(&p, &e);
    assert!((v[0] + v[1]).abs() <= 1e-9, "{v:?}");
    // EV em relação ao fold: AA no SB ganha com o all-in; 72o perde
    let ev = ev_por_acao(&p, &e, 0);
    assert_eq!(ev[0][aa], 0.0);
    // AA contra o range de call do BB: uns 3,5 bb acima do fold
    assert!(ev[1][aa] > 3.0, "{}", ev[1][aa]);
    let s = classe("72o").unwrap();
    println!("SB 72o: push {:.3} (freq {:.3})", ev[1][s], e.por_no[0][169 + s]);
}

// ---------- Nó fora do caminho: a ameaça congelada (defeito da rodada 2 do 6-max, 26/12/2026) ----------

/// Três jogadores, uma mão cada, soma zero. A abre ou desiste; contra o open, B dá 3-bet ou fold;
/// contra o 3-bet, C dá o "lock" (cold 4-bet que tira A da mão, como no 6-max, onde o opener
/// só tem fold contra o cold 4-bet) ou fold; sem o lock, A paga ou desiste.
/// Com B e C uniformes (o começo do DCFR), o open de A perde (−0,75), A para de abrir na
/// iteração 1 e, sem alcance de A, os nós de B e C nunca mais aprendem. Mas o lock é bom para C
/// (+8) e, com ele, o 3-bet é ruim para B (−2 contra 0): a resposta racional de B é fold, e aí o
/// open de A vale +1.
struct Ameaca {
    nos: Vec<(usize, Vec<FilhoJ>, Option<usize>, f64)>,
}

/// Valor de cada folha para [A, B, C].
const FOLHAS_AMEACA: [[f64; 3]; 5] = [
    [0.0, 0.0, 0.0],   // A desiste antes do open
    [1.0, 0.0, -1.0],  // open, B fold
    [-6.0, -2.0, 8.0], // open, 3-bet, lock de C
    [-1.0, 2.0, -1.0], // open, 3-bet, C fold, A fold
    [3.0, -2.0, -1.0], // open, 3-bet, C fold, A paga
];

fn ameaca() -> Ameaca {
    use FilhoJ::{Folha as L, No as N};
    Ameaca {
        nos: vec![
            (0, vec![L(0), N(1)], None, 0.0), // A: desiste, open
            (1, vec![L(1), N(2)], None, 0.0), // B: fold, 3-bet
            (2, vec![N(3), L(2)], None, 0.0), // C: fold, lock
            (0, vec![L(3), L(4)], None, 0.0), // A: fold, call
        ],
    }
}

impl JogoAbstrato for Ameaca {
    fn n_jogadores(&self) -> usize {
        3
    }
    fn n_maos(&self) -> usize {
        1
    }
    fn n_nos(&self) -> usize {
        self.nos.len()
    }
    fn raiz(&self) -> FilhoJ {
        FilhoJ::No(0)
    }
    fn no(&self, i: usize) -> NoView<'_> {
        let (j, f, fold, inv) = &self.nos[i];
        NoView { jogador: *j, filhos: f, fold: *fold, investido: *inv }
    }
    fn prior(&self, _: usize) -> &[f64] {
        &[1.0]
    }
    fn condicional(&self) -> &[f64] {
        &[1.0]
    }
    fn valor_folha(&self, folha: usize, jogador: usize, alc: &[Vec<f64>], saida: &mut [f64]) {
        // o valor esperado pesa o alcance dos outros (um só "combo" de cada)
        let peso: f64 = (0..3).filter(|&p| p != jogador).map(|p| alc[p][0]).product();
        saida[0] = peso * FOLHAS_AMEACA[folha][jogador];
    }
}

/// Um nó que fica sem alcance (A deixou de abrir com todo o range) continua aprendendo: senão a
/// ameaça do começo congela e A nunca mais abre (no 6-max, o HJ com 0% de open e 50 bb/100 de
/// exploitability na rodada 2).
#[test]
fn no_fora_do_caminho_continua_aprendendo() {
    let g = ameaca();
    let (e, rel) = resolver(&g, 2_000, 0.0, &[]);
    println!("ameaça: open de A {:.4}, 3-bet de B {:.4}, lock de C {:.4}, {:?}", e.por_no[0][1], e.por_no[1][1], e.por_no[2][1], rel.ganho_br_por_jogador_bb100);
    assert!(e.por_no[0][1] > 0.99, "A não volta a abrir: {:?}", e.por_no);
    assert!(e.por_no[1][1] < 0.01, "B segue com o 3-bet que só se sustenta fora do caminho: {:?}", e.por_no);
    assert!(e.por_no[2][1] > 0.99, "C não aprendeu o lock: {:?}", e.por_no);
    let v = valores(&g, &e);
    assert!((v[0] - 1.0).abs() < 0.01, "valor de A {v:?}");
    assert!(rel.soma_bb100 < 1.0, "{rel:?}");
}
