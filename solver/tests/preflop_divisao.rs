//! Divisão conservativa do R na folha de flop (26/12/2026): cada par (ou trio) de mãos leva
//! `ρ · pote` no total, qualquer que seja o R e o range; com R = 1 e ρ = 1 a folha é a equity pura
//! de antes; e a soma dos EVs de um pré-flop resolvido com R longe de 1 fecha no menos rake.

use solver_learnpoker::preflop::arvore::{achar_folha, ler_config, montar_arvore, Arvore, Tipo};
use solver_learnpoker::preflop::cfr::{resolver, valores, JogoAbstrato};
use solver_learnpoker::preflop::classes::{classe, CLASSES};
use solver_learnpoker::preflop::equity::{caminho_equity_hu, ler_equity_hu, EquityHu};
use solver_learnpoker::preflop::equity3::{caminho_equity3, idx, ler_equity3, Equity3};
use solver_learnpoker::preflop::exportar::ev_por_posicao;
use solver_learnpoker::preflop::folhas::{constante, prior, Realizacao};
use solver_learnpoker::preflop::jogo::{prob_folhas, uniforme, JogoPreflop};
use solver_learnpoker::preflop::pontofixo::{excesso_realizacao, lacuna_conservacao_com, rake_esperado, SolucaoPreflop};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

const N: usize = 169;

fn arvore(nome: &str) -> Arvore {
    let caminho = Path::new(env!("CARGO_MANIFEST_DIR")).join("preflop/config").join(nome);
    montar_arvore(&ler_config(&caminho).unwrap()).unwrap()
}

fn hu() -> &'static EquityHu {
    static T: OnceLock<EquityHu> = OnceLock::new();
    T.get_or_init(|| ler_equity_hu(&caminho_equity_hu()).expect("rode `preflop-equity`"))
}

fn tres() -> &'static Equity3 {
    static T: OnceLock<Equity3> = OnceLock::new();
    T.get_or_init(|| ler_equity3(&caminho_equity3()).expect("rode `preflop-equity --tres`"))
}

fn c(nome: &str) -> usize {
    classe(nome).unwrap()
}

/// R longe de 1 nos dois lados, variando por classe: OOP em torno de 1,8 e IP em torno de 0,4
/// (dentro de [0, 2], o limite de `juntar`), e ρ em todas as famílias.
fn r_extremo(a: &Arvore, rho: f64) -> Realizacao {
    let mut r = constante(a, 1.0, 1.0);
    for (k, (fam, [oop, ip])) in r.por_familia.iter_mut().enumerate() {
        for h in 0..N {
            let x = ((h * 7 + k * 13) % 23) as f64 / 22.0; // de 0 a 1
            oop[h] = 1.6 + 0.4 * x;
            ip[h] = 0.2 + 0.4 * (1.0 - x);
        }
        let _ = fam;
    }
    r.rho = r.por_familia.keys().map(|f| (f.clone(), rho)).collect();
    r
}

/// Um alcance que depende da classe (nenhum zero), para a conta não ficar simétrica.
fn alcance(semente: usize) -> Vec<f64> {
    (0..N).map(|h| 0.05 + 0.95 * (((h + 3) * (semente + 5) % 31) as f64 / 30.0)).collect()
}

/// A soma, sobre os jogadores da folha, de `Σ_h prior(h) π_p(h) · valor_p(h)` (o valor da folha
/// no motor, sem o fator dos que deram fold), e a probabilidade conjunta da folha vista do
/// jogador `p0` com os mesmos alcances (de `valor_folha` com ρ = 0: `−inv · S1`).
fn soma_da_folha(j: &JogoPreflop, folha: usize, alc: &[Vec<f64>]) -> f64 {
    let Tipo::Flop { jogadores, .. } = &j.arvore.folhas[folha].tipo else { panic!() };
    let pr = prior();
    let mut total = 0.0;
    for &p in jogadores {
        let mut out = vec![0.0; N];
        j.valor_folha(folha, p, alc, &mut out);
        total += (0..N).map(|h| pr[h] * alc[p][h] * out[h]).sum::<f64>();
    }
    total
}

/// A probabilidade conjunta dos alcances na folha (com o card removal do modelo), vista do
/// primeiro jogador: `Σ_h prior(h) π_0(h) S1(h)`, com `S1` tirado de `valor_folha` com ρ = 0.
fn prob_conjunta(a: &Arvore, folha: usize, alc: &[Vec<f64>]) -> f64 {
    let mut r0 = constante(a, 1.0, 1.0);
    r0.rho = r0.por_familia.keys().map(|f| (f.clone(), 0.0)).collect();
    let j0 = JogoPreflop::novo(a, hu(), Some(tres()), &r0).unwrap();
    let f = &a.folhas[folha];
    let Tipo::Flop { jogadores, .. } = &f.tipo else { panic!() };
    let p = jogadores[0];
    let inv = f64::from(f.investido[p]) / 10.0;
    let mut out = vec![0.0; N];
    j0.valor_folha(folha, p, alc, &mut out);
    let pr = prior();
    (0..N).map(|h| pr[h] * alc[p][h] * (-out[h] / inv)).sum()
}

/// Flop a 2 com R de 1,6 a 2,0 OOP e de 0,2 a 0,6 IP: o par AA contra KK leva ρ · pote, e com os
/// ranges inteiros a soma dos dois é `(ρ · pote − investido) ·` a probabilidade da folha. Com o R
/// aplicado a cada lado sozinho (antes) a soma passaria do pote líquido.
#[test]
fn soma_zero_menos_rake_a_2() {
    let a = arvore("6max.json");
    let rho = 0.88;
    let r = r_extremo(&a, rho);
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let folha = achar_folha(&a, "UTG raise 2.5, BB call").unwrap();
    let f = &a.folhas[folha];
    let pote = f64::from(f.pote) / 10.0;
    assert!((j.rho_folha(folha) - rho).abs() < 1e-15);
    // um par: as duas partes somam ρ · pote
    let mut alc = vec![vec![1.0; N]; 6];
    let mut so = |p: usize, m: &str| {
        alc[p] = vec![0.0; N];
        alc[p][c(m)] = 1.0;
    };
    so(0, "KK");
    so(5, "AA");
    let q = j.condicional();
    let parte = |p: usize, m: &str, o: &str, alc: &[Vec<f64>]| {
        let mut out = vec![0.0; N];
        j.valor_folha(folha, p, alc, &mut out);
        let h = c(m);
        out[h] / q[h * N + c(o)] + f64::from(f.investido[p]) / 10.0
    };
    let (pk, pa) = (parte(0, "KK", "AA", &alc), parte(5, "AA", "KK", &alc));
    println!("KK (UTG, IP) {pk:.6} + AA (BB, OOP) {pa:.6} = {:.6}, ρ · pote = {:.6}", pk + pa, rho * pote);
    assert!((pk + pa - rho * pote).abs() < 1e-9);
    // a forma da divisão: R_h e / (R_h e + R_v (1 − e))
    let e = hu().eq_f64(c("AA"), c("KK"));
    let (ra, rk) = (r.por_familia["F1"][0][c("AA")], r.por_familia["F1"][1][c("KK")]);
    let esperado = rho * pote * ra * e / (ra * e + rk * (1.0 - e));
    assert!((pa - esperado).abs() < 1e-9, "{pa} contra {esperado}");
    let independente = pote * (ra * e + rk * (1.0 - e));
    assert!(independente > rho * pote, "o exemplo tem de ser um em que o R independente cria valor: {independente}");
    // os ranges inteiros
    let mut alc = vec![vec![1.0; N]; 6];
    alc[0] = alcance(1);
    alc[5] = alcance(2);
    let total = soma_da_folha(&j, folha, &alc);
    let pc = prob_conjunta(&a, folha, &alc);
    let inv: f64 = (f64::from(f.investido[0]) + f64::from(f.investido[5])) / 10.0;
    let esperado = (rho * pote - inv) * pc;
    println!("flop a 2: soma {total:.12}, esperado {esperado:.12} (probabilidade {pc:.6})");
    assert!((total - esperado).abs() < 1e-12, "{total} contra {esperado}");
}

/// Flop a 3 com o mesmo R extremo: o trio AA, KK, QQ leva ρ · pote, e com os ranges inteiros a
/// soma dos três é `(ρ · pote − investido) ·` a probabilidade da folha.
#[test]
fn soma_zero_menos_rake_a_3() {
    let a = arvore("6max.json");
    let rho = 0.9;
    let r = r_extremo(&a, rho);
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let folha = achar_folha(&a, "UTG raise 2.5, HJ call, BB call").unwrap();
    let f = &a.folhas[folha];
    let Tipo::Flop { jogadores, realizacao, .. } = &f.tipo else { panic!() };
    // na ordem do pós-flop (a de `jogadores` e de `realizacao`): BB, UTG, HJ
    assert_eq!(jogadores, &vec![5, 0, 1]);
    let pote = f64::from(f.pote) / 10.0;
    // um trio, na mesma ordem
    let maos = [(5usize, "QQ"), (0, "AA"), (1, "KK")];
    let mut alc = vec![vec![1.0; N]; 6];
    for (p, m) in maos {
        alc[p] = vec![0.0; N];
        alc[p][c(m)] = 1.0;
    }
    let mut soma = 0.0;
    for (i, &(p, m)) in maos.iter().enumerate() {
        let outros: Vec<usize> = maos.iter().filter(|(x, _)| *x != p).map(|(_, n)| c(n)).collect();
        let t = f64::from(tres().trios[idx(c(m), outros[0], outros[1])]);
        let total: f64 = (0..N * N).map(|k| f64::from(tres().trios[c(m) * N * N + k])).sum();
        let mut out = vec![0.0; N];
        j.valor_folha(folha, p, &alc, &mut out);
        let parte = out[c(m)] / (t / total) + f64::from(f.investido[p]) / 10.0;
        // a forma da divisão: R_i e_i / Σ R_j e_j
        let e = tres().eq[idx(c(m), outros[0], outros[1])];
        let rr: Vec<f64> = (0..3).map(|k| {
            let (fam, papel) = &realizacao[k];
            r.por_familia[fam][*papel][c(maos[k].1)]
        }).collect();
        let outros_i: Vec<usize> = (0..3).filter(|&k| k != i).collect();
        let den = rr[i] * f64::from(e[0]) + rr[outros_i[0]] * f64::from(e[1]) + rr[outros_i[1]] * f64::from(e[2]);
        let esperado = rho * pote * rr[i] * f64::from(e[0]) / den;
        assert!((parte - esperado).abs() < 1e-5, "{m}: {parte} contra {esperado}");
        soma += parte;
    }
    println!("trio: soma das partes {soma:.6}, ρ · pote = {:.6}", rho * pote);
    assert!((soma - rho * pote).abs() < 1e-5, "{soma}");
    // os ranges inteiros
    let mut alc = vec![vec![1.0; N]; 6];
    for (k, &p) in jogadores.iter().enumerate() {
        alc[p] = alcance(k + 1);
    }
    let total = soma_da_folha(&j, folha, &alc);
    let pc = prob_conjunta(&a, folha, &alc);
    let inv: f64 = jogadores.iter().map(|&p| f64::from(f.investido[p]) / 10.0).sum();
    let esperado = (rho * pote - inv) * pc;
    println!("flop a 3: soma {total:.10}, esperado {esperado:.10} (probabilidade {pc:.6})");
    // f32 nas tabelas a 3 (t3 e a equity): a simetria da conjunta fecha a uns 1e-7 relativos
    assert!((total - esperado).abs() < 1e-6 * esperado.abs().max(1e-3), "{total} contra {esperado}");
}

/// Com R = 1 (e ρ = 1) o jogo é o de antes da divisão conservativa: os valores da raiz com uma
/// estratégia que depende da mão são os medidos com o código de antes (commit 8222954, em
/// 26/12/2026), e a folha de flop a 2 é `pote · eq − investido`.
#[test]
fn r_um_reproduz_o_valor_antigo() {
    let antigos: [(&str, &[f64]); 3] = [
        ("teste-hu-20bb.json", &[-0.16043029245903118, 0.11278226039745479]),
        ("teste-3max-100bb.json", &[0.23354223140791386, -0.1696375377176321, -0.10257521271843832]),
        (
            "6max.json",
            &[
                -0.028497703903599143,
                0.03288824654752092,
                0.09223092449195228,
                0.15010038539185605,
                -0.16642796834246248,
                -0.3545554130675818,
            ],
        ),
    ];
    for (nome, v_antigo) in antigos {
        let a = arvore(nome);
        let r = constante(&a, 1.0, 1.0);
        let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
        let mut e = uniforme(&a);
        for (i, no) in a.nos.iter().enumerate() {
            let na = no.acoes.len();
            for h in 0..N {
                let x = (h as f32 + 0.5) / N as f32;
                for k in 0..na {
                    e.por_no[i][k * N + h] = if k == 0 { x } else { (1.0 - x) / (na - 1) as f32 };
                }
            }
        }
        let v = valores(&j, &e);
        for (p, (x, y)) in v.iter().zip(v_antigo).enumerate() {
            println!("{nome} jogador {p}: {x:.15} (antes {y:.15}, diferença {:.1e})", x - y);
            // o flop a 3 usava t3 · e em f32 numa tabela só; agora multiplica as duas em f64
            assert!((x - y).abs() < 1e-9, "{nome} jogador {p}: {x} contra {y}");
        }
    }
    // a folha de flop a 2, classe a classe
    let a = arvore("6max.json");
    let r = constante(&a, 1.0, 1.0);
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let folha = achar_folha(&a, "UTG raise 2.5, BB call").unwrap();
    let f = &a.folhas[folha];
    let (pote, inv) = (f64::from(f.pote) / 10.0, f64::from(f.investido[0]) / 10.0);
    let mut alc = vec![vec![1.0; N]; 6];
    alc[5] = alcance(3);
    let mut out = vec![0.0; N];
    j.valor_folha(folha, 0, &alc, &mut out);
    let q = j.condicional();
    for h in 0..N {
        let a_h: f64 = (0..N).map(|v| q[h * N + v] * hu().eq_f64(h, v) * alc[5][v]).sum();
        let b_h: f64 = (0..N).map(|v| q[h * N + v] * alc[5][v]).sum();
        let antes = pote * a_h - inv * b_h;
        assert!((out[h] - antes).abs() < 1e-12, "classe {h}: {} contra {antes}", out[h]);
    }
}

/// De ponta a ponta no heads-up (card removal exato): o pré-flop resolvido com o R extremo e
/// ρ = 0,88 tem a soma dos EVs por posição ≤ 0 (o rake), e a soma mais o rake esperado (o
/// excesso de realização) fica abaixo de 1e-6 bb por mão, também no `EvPosicao` exportado.
#[test]
fn ponta_a_ponta_heads_up() {
    let a = arvore("teste-hu-20bb.json");
    let r = r_extremo(&a, 0.88);
    let j = JogoPreflop::novo(&a, hu(), None, &r).unwrap();
    let (e, rel) = resolver(&j, 400, 0.0, &[]);
    println!("hu-20bb com R extremo: {} iterações, {:.3} bb/100", rel.iteracoes, rel.soma_bb100);
    let v = valores(&j, &e);
    let soma: f64 = v.iter().sum();
    let p = prob_folhas(&j, &e);
    let rake = rake_esperado(&j, &p);
    let rake_pos: f64 = a
        .folhas
        .iter()
        .zip(&p)
        .filter(|(f, _)| matches!(f.tipo, Tipo::Flop { .. }))
        .map(|(f, pr)| pr * 0.12 * f64::from(f.pote) / 10.0)
        .sum();
    println!("EV SB {:+.4}, BB {:+.4}, soma {soma:+.6} bb/mão; rake esperado {rake:.6} (pós-flop {rake_pos:.6})", v[0], v[1]);
    assert!(rake_pos > 0.01, "o spot tem de ver o flop com frequência: {rake_pos}");
    assert!(soma <= 0.0, "com rake a soma dos EVs não pode ser positiva: {soma}");
    assert!((soma + rake).abs() < 1e-6, "excesso {:.3e} bb por mão", soma + rake);
    let lac = lacuna_conservacao_com(&a, hu(), None, &e, &r, true).unwrap();
    assert!((lac / 100.0).abs() < 1e-6, "lacuna com o R {lac} bb/100");
    // o excesso de realização (a lacuna com o R menos a com R = 1, da mesma estratégia)
    let (lac_r, lac_r1) = excesso_realizacao(&a, hu(), None, &e, &r).unwrap();
    assert_eq!(lac_r, lac);
    assert!(((lac_r - lac_r1) / 100.0).abs() < 1e-6, "excesso {} bb/100", lac_r - lac_r1);
    // o arquivo de EV por posição
    let sol = SolucaoPreflop {
        formato: a.config.formato.clone(),
        rodada: 1,
        hash: "x".into(),
        hash_config: "cfg".into(),
        amortecida: false,
        iteracoes: rel.iteracoes,
        soma_bb100: rel.soma_bb100,
        ganho_br_bb100: vec![],
        lacuna_conservacao_bb100: lac,
        lacuna_r1_bb100: lac_r1,
        excesso_realizacao_bb100: lac - lac_r1,
        realizacao: BTreeMap::new(),
        r_familias: r.por_familia.clone(),
        rho_familias: r.rho.clone(),
        m_multiway: r.m_multiway,
        mudanca: None,
        convergiu: None,
        rodada_base: None,
        conjunto_flops: None,
        nos: (0..a.nos.len()).map(|i| a.id(i)).collect(),
        estrategia: e.por_no.clone(),
    };
    let ev = ev_por_posicao(&a, &sol, hu(), None).unwrap();
    println!("{ev:?}");
    assert_eq!(ev.excesso_realizacao_bb100, 0.0);
    assert_eq!(ev.lacuna_com_r_bb100, 0.0);
    assert!(ev.ev_bb100.iter().map(|(_, x)| x).sum::<f64>() <= 0.05, "{:?}", ev.ev_bb100);
}

/// O ramo do denominador zero: com R = 0 dos dois lados (AA nos dois papéis, e as classes com
/// `h % 11 == 0` OOP contra `v % 13 == 0` IP) o par divide `ρ · pote` pela equity pura; com R = 0
/// de um lado só, o outro leva tudo. Em todos os 169 × 169 pares possíveis as duas partes somam
/// `ρ · pote`.
#[test]
fn denominador_zero_a_2() {
    let a = arvore("6max.json");
    let rho = 0.9;
    let mut r = r_extremo(&a, rho);
    for [oop, ip] in r.por_familia.values_mut() {
        for h in 0..N {
            if h % 11 == 0 {
                oop[h] = 0.0;
            }
            if h % 13 == 0 {
                ip[h] = 0.0;
            }
        }
        oop[c("AA")] = 0.0;
        ip[c("AA")] = 0.0;
    }
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let folha = achar_folha(&a, "UTG raise 2.5, BB call").unwrap();
    let f = &a.folhas[folha];
    let pote = f64::from(f.pote) / 10.0;
    let (bb, utg) = (5usize, 0usize); // F1: BB OOP (papel 0), UTG IP (papel 1)
    let (r_bb, r_utg) = (&r.por_familia["F1"][0], &r.por_familia["F1"][1]);
    let q = j.condicional();
    // parte[p][h][v]: a parte de h (do jogador p) contra v, de uma chamada por mão do adversário
    let partes = |p: usize, o: usize| -> Vec<Vec<f64>> {
        let inv = f64::from(f.investido[p]) / 10.0;
        (0..N)
            .map(|v| {
                let mut alc = vec![vec![1.0; N]; 6];
                alc[o] = vec![0.0; N];
                alc[o][v] = 1.0;
                let mut out = vec![0.0; N];
                j.valor_folha(folha, p, &alc, &mut out);
                (0..N).map(|h| if q[h * N + v] > 0.0 { out[h] / q[h * N + v] + inv } else { f64::NAN }).collect()
            })
            .collect()
    };
    let p_bb = partes(bb, utg); // p_bb[v][h]: BB com h contra UTG com v
    let p_utg = partes(utg, bb); // p_utg[h][v]: UTG com v contra BB com h
    let (mut pares, mut zeros) = (0, 0);
    for h in 0..N {
        for v in 0..N {
            if q[h * N + v] <= 0.0 {
                continue;
            }
            let (x, y) = (p_bb[v][h], p_utg[h][v]);
            assert!((x + y - rho * pote).abs() < 1e-9, "BB {} contra UTG {}: {x} + {y}", CLASSES[h], CLASSES[v]);
            pares += 1;
            let e = hu().eq_f64(h, v);
            if r_bb[h] == 0.0 && r_utg[v] == 0.0 {
                zeros += 1;
                assert!((x - rho * pote * e).abs() < 1e-9, "{} contra {}: {x} contra a equity pura {}", CLASSES[h], CLASSES[v], rho * pote * e);
            } else if r_bb[h] == 0.0 && e < 1.0 {
                assert!(x.abs() < 1e-12, "R = 0 só de um lado: {} leva {x}", CLASSES[h]);
            }
        }
    }
    println!("{pares} pares, {zeros} com R = 0 dos dois lados");
    assert!(zeros > 100, "{zeros}");
    // AA contra AA: R = 0 dos dois lados e equity 0,5
    let aa = c("AA");
    assert!((p_bb[aa][aa] - rho * pote * 0.5).abs() < 1e-9, "{}", p_bb[aa][aa]);
    assert!((p_utg[aa][aa] - rho * pote * 0.5).abs() < 1e-9, "{}", p_utg[aa][aa]);
}

/// O denominador zero a 3: com R = 0 nas três mãos do trio (nos papéis da folha) cada uma leva
/// `ρ · pote` vezes a equity a 3 pura, e as três somam `ρ · pote`.
#[test]
fn denominador_zero_a_3() {
    let a = arvore("6max.json");
    let rho = 0.9;
    let mut r = r_extremo(&a, rho);
    let folha = achar_folha(&a, "UTG raise 2.5, HJ call, BB call").unwrap();
    let f = &a.folhas[folha];
    let Tipo::Flop { jogadores, realizacao, .. } = &f.tipo else { panic!() };
    let maos = [(5usize, "AA"), (0, "KK"), (1, "72o")];
    assert_eq!(jogadores, &vec![5, 0, 1]);
    for (k, (fam, papel)) in realizacao.iter().enumerate() {
        r.por_familia.get_mut(fam).unwrap()[*papel][c(maos[k].1)] = 0.0;
    }
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let pote = f64::from(f.pote) / 10.0;
    let mut alc = vec![vec![1.0; N]; 6];
    for (p, m) in maos {
        alc[p] = vec![0.0; N];
        alc[p][c(m)] = 1.0;
    }
    let mut soma = 0.0;
    for &(p, m) in &maos {
        let outros: Vec<usize> = maos.iter().filter(|(x, _)| *x != p).map(|(_, n)| c(n)).collect();
        let i = idx(c(m), outros[0], outros[1]);
        let t = f64::from(tres().trios[i]);
        assert!(t > 0.0, "o trio tem de ser possível");
        let total: f64 = (0..N * N).map(|k| f64::from(tres().trios[c(m) * N * N + k])).sum();
        let mut out = vec![0.0; N];
        j.valor_folha(folha, p, &alc, &mut out);
        let parte = out[c(m)] / (t / total) + f64::from(f.investido[p]) / 10.0;
        let esperado = rho * pote * f64::from(tres().eq[i][0]);
        println!("{m}: parte {parte:.6}, equity pura · ρ · pote {esperado:.6}");
        assert!((parte - esperado).abs() < 1e-5, "{m}: {parte} contra {esperado}");
        soma += parte;
    }
    assert!((soma - rho * pote).abs() < 1e-5, "{soma}");
}

/// R e ρ inválidos são recusados ao montar o jogo (o R negativo ou NaN, o ρ fora de [0, 1] ou NaN).
#[test]
fn r_e_rho_invalidos() {
    let a = arvore("teste-hu-20bb.json");
    let fam = constante(&a, 1.0, 1.0).por_familia.keys().next().unwrap().clone();
    let com_r = |x: f64| {
        let mut r = constante(&a, 1.0, 1.0);
        r.por_familia.get_mut(&fam).unwrap()[1][7] = x;
        r
    };
    let com_rho = |x: f64| {
        let mut r = constante(&a, 1.0, 1.0);
        r.rho.insert(fam.clone(), x);
        r
    };
    for (nome, r) in [("R -0,1", com_r(-0.1)), ("R NaN", com_r(f64::NAN)), ("R infinito", com_r(f64::INFINITY))] {
        let e = JogoPreflop::novo(&a, hu(), None, &r).err().unwrap_or_else(|| panic!("{nome} passou"));
        assert!(e.contains("finitos e não negativos"), "{nome}: {e}");
    }
    for (nome, r) in [("ρ 1,1", com_rho(1.1)), ("ρ -0,01", com_rho(-0.01)), ("ρ NaN", com_rho(f64::NAN))] {
        let e = JogoPreflop::novo(&a, hu(), None, &r).err().unwrap_or_else(|| panic!("{nome} passou"));
        assert!(e.contains("fora de [0, 1]"), "{nome}: {e}");
    }
    // um R com menos de 169 valores
    let mut r = constante(&a, 1.0, 1.0);
    r.por_familia.get_mut(&fam).unwrap()[0].pop();
    assert!(JogoPreflop::novo(&a, hu(), None, &r).is_err());
    // os limites passam: R = 0 e ρ em 0 e em 1
    assert!(JogoPreflop::novo(&a, hu(), None, &com_r(0.0)).is_ok());
    assert!(JogoPreflop::novo(&a, hu(), None, &com_rho(0.0)).is_ok());
    assert!(JogoPreflop::novo(&a, hu(), None, &com_rho(1.0)).is_ok());
}
