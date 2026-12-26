//! Valor das folhas do pré-flop: fold sem rake, all-in com teto, flop com R, removal,
//! conservação e pote a 3.

use solver_learnpoker::preflop::arvore::{achar_folha, ler_config, montar_arvore, Arvore};
use solver_learnpoker::preflop::cfr::{valores, JogoAbstrato};
use solver_learnpoker::preflop::classes::classe;
use solver_learnpoker::preflop::equity::{caminho_equity_hu, ler_equity_hu, EquityHu};
use solver_learnpoker::preflop::equity3::{caminho_equity3, idx, ler_equity3, Equity3};
use solver_learnpoker::preflop::folhas::{alcance_condicional, constante, rake_allin, semente};
use solver_learnpoker::preflop::jogo::{prob_folhas, uniforme, JogoPreflop};
use std::path::Path;
use std::sync::OnceLock;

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

/// Alcance com uma classe só.
fn so(nome: &str) -> Vec<f64> {
    let mut v = vec![0.0; 169];
    v[c(nome)] = 1.0;
    v
}

/// Valor da folha para o jogador com a classe `mao`, dado que os outros têm as classes dos
/// alcances (divide pela probabilidade condicional deles, para tirar o card removal da conta).
fn valor(j: &JogoPreflop, folha: usize, jogador: usize, mao: &str, alc: &[Vec<f64>]) -> f64 {
    let mut out = vec![0.0; 169];
    j.valor_folha(folha, jogador, alc, &mut out);
    let q = j.condicional();
    let h = c(mao);
    let f = &j.arvore.folhas[folha];
    let norma: f64 = match &f.tipo {
        solver_learnpoker::preflop::arvore::Tipo::Fold { .. } => 1.0,
        _ => {
            let outros: Vec<usize> = (0..alc.len()).filter(|&p| p != jogador && f.investido[p] == f.investido[jogador]).collect();
            outros.iter().map(|&p| (0..169).map(|v| q[h * 169 + v] * alc[p][v]).sum::<f64>()).product()
        }
    };
    out[h] / norma
}

#[test]
fn fold_sem_rake() {
    let a = arvore("6max.json");
    let r = semente(&a);
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let f = achar_folha(&a, "UTG raise 2.5").unwrap();
    let alc = vec![vec![1.0; 169]; 6];
    assert!((valor(&j, f, 0, "72o", &alc) - 1.5).abs() < 1e-12);
    // quem deu fold perde o que pôs: o motor usa o investido do nó
    let sb = achar_folha(&a, "UTG raise 2.5").unwrap();
    assert_eq!(a.folhas[sb].investido[4], 5);
    assert_eq!(a.folhas[sb].investido[5], 10);
    let no_sb = solver_learnpoker::preflop::arvore::achar_no(&a, "UTG raise 2.5", "SB").unwrap();
    assert_eq!(j.no(no_sb).investido, 0.5);
    let no_bb = solver_learnpoker::preflop::arvore::achar_no(&a, "UTG raise 2.5", "BB").unwrap();
    assert_eq!(j.no(no_bb).investido, 1.0);
}

#[test]
fn allin_com_teto() {
    let a = arvore("6max.json");
    let r = semente(&a);
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let f = achar_folha(&a, "CO raise 2.5, BTN raise 8.5, CO raise 23.0, BTN allin, CO call").unwrap();
    assert_eq!(rake_allin(&a.config, a.folhas[f].pote), 30.0);
    let mut alc = vec![vec![1.0; 169]; 6];
    alc[2] = so("AA");
    alc[3] = so("AA");
    // parte de cada um: (201,5 − 3) / 2 = 99,25; o valor é a parte menos os 100 postos
    let v = valor(&j, f, 2, "AA", &alc);
    assert!((v - (99.25 - 100.0)).abs() < 1e-5, "{v}");
    // sem teto: 5% de um pote pequeno
    assert!((rake_allin(&a.config, 200) - 10.0).abs() < 1e-12);
}

#[test]
fn flop_r_um() {
    let a = arvore("6max.json");
    let r = constante(&a, 1.0, 1.0);
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let f = achar_folha(&a, "UTG raise 2.5, BB call").unwrap();
    let mut alc = vec![vec![1.0; 169]; 6];
    alc[5] = so("AA");
    // parte 5,5 / 2 = 2,75, menos os 2,5 postos
    let v = valor(&j, f, 0, "AA", &alc);
    assert!((v - (2.75 - 2.5)).abs() < 1e-6, "{v}");
    // R entra na proporção entre os dois (divisão conservativa, 26/12/2026; antes multiplicava a
    // parte, 0,8 · 2,75): AA com R 0,8 contra AA com R 1 leva 5,5 · 0,8 · 0,5 / (0,8 · 0,5 + 1 · 0,5)
    let mut r2 = constante(&a, 1.0, 1.0);
    r2.por_familia.get_mut("F1").unwrap()[1][c("AA")] = 0.8;
    let j2 = JogoPreflop::novo(&a, hu(), Some(tres()), &r2).unwrap();
    let v = valor(&j2, f, 0, "AA", &alc);
    assert!((v - (5.5 * 0.4 / 0.9 - 2.5)).abs() < 1e-6, "{v}");
    // e o BB leva o resto do pote
    let mut alc_bb = vec![vec![1.0; 169]; 6];
    alc_bb[0] = so("AA");
    let v_bb = valor(&j2, f, 5, "AA", &alc_bb);
    assert!((v + 2.5 + v_bb + 2.5 - 5.5).abs() < 1e-6, "{v} + {v_bb}");
    // ρ (o rake pós-flop do spot) tira do total: 0,9 · 5,5 dividido na mesma proporção
    r2.rho.insert("F1".into(), 0.9);
    let j3 = JogoPreflop::novo(&a, hu(), Some(tres()), &r2).unwrap();
    let v = valor(&j3, f, 0, "AA", &alc);
    assert!((v - (0.9 * 5.5 * 0.4 / 0.9 - 2.5)).abs() < 1e-6, "{v}");
}

#[test]
fn removal() {
    let mut alc = vec![0.0; 169];
    alc[c("AA")] = 1.0;
    alc[c("KK")] = 1.0;
    let d = alcance_condicional(&hu().pares, c("AA"), &alc);
    assert!((d[c("AA")] - 1.0 / 7.0).abs() < 1e-9);
    assert!((d[c("KK")] - 6.0 / 7.0).abs() < 1e-9);
    // a matriz condicional do jogo soma 1 em cada linha
    let a = arvore("teste-hu-20bb.json");
    let r = constante(&a, 1.0, 1.0);
    let j = JogoPreflop::novo(&a, hu(), None, &r).unwrap();
    for h in 0..169 {
        let s: f64 = j.condicional()[h * 169..(h + 1) * 169].iter().sum();
        assert!((s - 1.0).abs() < 1e-12);
    }
}

/// Com R = 1, a soma dos EVs da raiz é menos o rake esperado dos all-ins (só eles pagam rake).
#[test]
fn conservacao() {
    for nome in ["teste-hu-20bb.json", "teste-hu-pushfold-10bb.json"] {
        let a = arvore(nome);
        let r = constante(&a, 1.0, 1.0);
        let j = JogoPreflop::novo(&a, hu(), None, &r).unwrap();
        let e = uniforme(&a);
        let v = valores(&j, &e);
        let p = prob_folhas(&j, &e);
        let rake: f64 = a
            .folhas
            .iter()
            .zip(&p)
            .filter(|(f, _)| matches!(f.tipo, solver_learnpoker::preflop::arvore::Tipo::AllIn { .. }))
            .map(|(f, pr)| pr * rake_allin(&a.config, f.pote) / 10.0)
            .sum();
        let soma: f64 = v.iter().sum();
        println!("{nome}: soma {soma:.9}, rake esperado {rake:.9}");
        assert!((soma + rake).abs() < 1e-6, "{nome}: {soma} contra {}", -rake);
        // a estratégia é f32: 1/3 em f32 não soma 1 exato
        assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-6);
    }
    // no 6-max o card removal entre adversários é aproximado: a soma fica perto, não igual
    let a = arvore("6max.json");
    let r = constante(&a, 1.0, 1.0);
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let e = uniforme(&a);
    let soma: f64 = valores(&j, &e).iter().sum();
    let p = prob_folhas(&j, &e);
    let rake: f64 = a
        .folhas
        .iter()
        .zip(&p)
        .filter(|(f, _)| matches!(f.tipo, solver_learnpoker::preflop::arvore::Tipo::AllIn { .. }))
        .map(|(f, pr)| pr * rake_allin(&a.config, f.pote) / 10.0)
        .sum();
    println!("6max uniforme: soma {soma:.6}, rake esperado {rake:.6}, diferença {:.2e}", soma + rake);
    assert!((soma + rake).abs() < 1e-6, "6max: {soma} contra {}", -rake);
    // com a estratégia dependendo da mão, o card removal aos pares deixa uma diferença pequena
    let mut e = uniforme(&a);
    for (i, no) in a.nos.iter().enumerate() {
        let na = no.acoes.len();
        for h in 0..169 {
            let x = (h as f32 + 0.5) / 169.0;
            for k in 0..na {
                e.por_no[i][k * 169 + h] = if k == 0 { x } else { (1.0 - x) / (na - 1) as f32 };
            }
        }
    }
    let soma: f64 = valores(&j, &e).iter().sum();
    let p = prob_folhas(&j, &e);
    let rake: f64 = a
        .folhas
        .iter()
        .zip(&p)
        .filter(|(f, _)| matches!(f.tipo, solver_learnpoker::preflop::arvore::Tipo::AllIn { .. }))
        .map(|(f, pr)| pr * rake_allin(&a.config, f.pote) / 10.0)
        .sum();
    // medido em 25/12/2026 com esta estratégia artificial (fold crescente com a classe em todos
    // os nós): -0,195 bb por mão com o bunching aos pares (o protótipo em Python dá o mesmo,
    // -0,19515) e -0,074 sem ele. Com cinco que deram fold e ranges assim correlacionados a
    // superposição aos pares corrige demais; com a estratégia da rodada 0 a lacuna fica em
    // 0,002 bb por mão (medido em 25/12/2026).
    println!("6max dependente da mão: soma {soma:.6}, rake esperado {rake:.6}, diferença {:.2e}", soma + rake);
    assert!((soma + rake).abs() < 0.25, "6max: {soma} contra {}", -rake);
}

/// Parte do pote no flop a 3: com ρ = 1 e ρ = 0 separa a parte do que o jogador pôs
/// (`valor = ρ · pote · S2 − investido · S1`; até 26/12/2026 era com R = 0, que agora divide pela
/// equity pura).
fn parte3(a: &Arvore, folha: usize, jogador: usize, mao: &str, alc: &[Vec<f64>], m: f64) -> f64 {
    let mut r1 = constante(a, 1.0, 1.0);
    r1.m_multiway = m;
    let mut r0 = constante(a, 1.0, 1.0);
    r0.rho = r0.por_familia.keys().map(|f| (f.clone(), 0.0)).collect();
    let j1 = JogoPreflop::novo(a, hu(), Some(tres()), &r1).unwrap();
    let j0 = JogoPreflop::novo(a, hu(), Some(tres()), &r0).unwrap();
    let (mut o1, mut o0) = (vec![0.0; 169], vec![0.0; 169]);
    j1.valor_folha(folha, jogador, alc, &mut o1);
    j0.valor_folha(folha, jogador, alc, &mut o0);
    let h = c(mao);
    let inv = f64::from(a.folhas[folha].investido[jogador]) / 10.0;
    let s1 = -o0[h] / inv;
    (o1[h] - o0[h]) / s1
}

#[test]
fn tres_jogadores() {
    let a = arvore("6max.json");
    let f = achar_folha(&a, "UTG raise 2.5, HJ call, BB call").unwrap();
    let maos = [(0, "AA"), (1, "KK"), (5, "QQ")];
    let mut alc = vec![vec![1.0; 169]; 6];
    for (p, m) in maos {
        alc[p] = so(m);
    }
    let mut soma_partes = 0.0;
    for (p, m) in maos {
        let parte = parte3(&a, f, p, m, &alc, 1.0);
        soma_partes += parte;
        // a parte é o pote vezes a equity a 3 da tabela
        let outros: Vec<usize> = maos.iter().filter(|(q, _)| *q != p).map(|(_, n)| c(n)).collect();
        let e = f64::from(tres().eq[idx(c(m), outros[0], outros[1])][0]);
        assert!((parte - 8.0 * e).abs() < 1e-4, "{m}: {parte} contra {}", 8.0 * e);
    }
    assert!((soma_partes - 8.0).abs() < 1e-4, "{soma_partes}");
    // m multiplicava a parte; com a divisão conservativa (26/12/2026) ele multiplicaria os três R
    // e se cancela: a parte não muda
    let v1 = parte3(&a, f, 0, "AA", &alc, 1.0);
    let v2 = parte3(&a, f, 0, "AA", &alc, 0.9);
    assert!((v2 - v1).abs() < 1e-9);
}

/// As duas trocas do card removal dos que deram fold não fecham a soma no 6-max
/// (a premissa de que alguma delas fecharia a soma estava errada); ficam só como experimento.
#[test]
fn variantes_de_removal() {
    let a = arvore("6max.json");
    let r = constante(&a, 1.0, 1.0);
    let mut e = uniforme(&a);
    for (i, no) in a.nos.iter().enumerate() {
        let na = no.acoes.len();
        for h in 0..169 {
            let x = (h as f32 + 0.5) / 169.0;
            for k in 0..na {
                e.por_no[i][k * 169 + h] = if k == 0 { x } else { (1.0 - x) / (na - 1) as f32 };
            }
        }
    }
    for (fold, heroi) in [(false, false), (true, false), (true, true)] {
        let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap().sem_removal(fold, heroi);
        let soma: f64 = valores(&j, &e).iter().sum();
        let p = prob_folhas(&j, &e);
        let rake: f64 = a
            .folhas
            .iter()
            .zip(&p)
            .filter(|(f, _)| matches!(f.tipo, solver_learnpoker::preflop::arvore::Tipo::AllIn { .. }))
            .map(|(f, pr)| pr * rake_allin(&a.config, f.pote) / 10.0)
            .sum();
        println!("sem removal no fold {fold}, no fold do herói {heroi}: diferença {:+.4} bb por mão", soma + rake);
        assert!((soma + rake).abs() > 1e-3, "esta variante fecharia a soma: rever a decisão do card removal");
    }
}
