//! Classes de mão, combos sem carta repetida e equity heads-up exata do pré-flop.

use solver_learnpoker::preflop::classes::{classe, classe_do_combo, combos, CLASSES};
use solver_learnpoker::preflop::equity::{
    caminho_equity_hu, carta, contar_pares, equity_combo, ler_equity_hu,
};

#[test]
fn classes_169() {
    assert_eq!(CLASSES.len(), 169);
    assert_eq!(CLASSES[0], "AA");
    assert_eq!(CLASSES[1], "AKs");
    assert_eq!(CLASSES[13], "AKo");
    assert_eq!(CLASSES[14], "KK");
    assert_eq!(CLASSES[168], "22");
    let mut total = 0;
    for (c, nome) in CLASSES.iter().enumerate() {
        let n = combos(c).len();
        let esperado = if nome.len() == 2 { 6 } else if nome.ends_with('s') { 4 } else { 12 };
        assert_eq!(n, esperado, "{nome}");
        for &(a, b) in &combos(c) {
            assert_ne!(a, b);
            assert_eq!(classe_do_combo(a, b), c, "{nome}");
            assert_eq!(classe_do_combo(b, a), c, "{nome}");
        }
        assert_eq!(classe(nome), Some(c));
        total += n;
    }
    assert_eq!(total, 1326);
    // todos os 1326 combos aparecem uma vez só
    let mut vistos = vec![false; 52 * 52];
    for c in 0..169 {
        for (a, b) in combos(c) {
            let k = (a.max(b) as usize) * 52 + a.min(b) as usize;
            assert!(!vistos[k]);
            vistos[k] = true;
        }
    }
    assert_eq!(classe("AKx"), None);
}

#[test]
fn pares_sem_conflito() {
    let pares = contar_pares();
    let p = |a: &str, b: &str| pares[classe(a).unwrap() * 169 + classe(b).unwrap()];
    assert_eq!(p("AA", "AA"), 6);
    assert_eq!(p("AA", "KK"), 36);
    assert_eq!(p("AKs", "AKs"), 12);
    assert_eq!(p("AKs", "AA"), 12);
    assert_eq!(p("AKo", "AA"), 36);
    assert_eq!(p("AKo", "AKo"), 84);
    assert_eq!(p("72o", "AA"), 72);
    for a in 0..169 {
        let soma: u32 = (0..169).map(|b| u32::from(pares[a * 169 + b])).sum();
        assert_eq!(soma, combos(a).len() as u32 * 1225, "{}", CLASSES[a]);
        for b in 0..169 {
            assert_eq!(pares[a * 169 + b], pares[b * 169 + a]);
        }
    }
}

/// Precisa da tabela gravada por `cargo run --release --bin preflop-equity`.
#[test]
fn equity_simetrica() {
    let caminho = caminho_equity_hu();
    let t = ler_equity_hu(&caminho).unwrap_or_else(|e| {
        panic!("{e}: rode `cargo run --release --bin preflop-equity` antes deste teste")
    });
    assert_eq!(t.pares, contar_pares());
    for a in 0..169 {
        for b in 0..169 {
            let s = f64::from(t.eq[a * 169 + b]) + f64::from(t.eq[b * 169 + a]);
            assert!((s - 1.0).abs() <= 1e-6, "{} x {}: {s}", CLASSES[a], CLASSES[b]);
        }
    }
    let aa = classe("AA").unwrap();
    assert!((f64::from(t.eq[aa * 169 + aa]) - 0.5).abs() <= 1e-6);
    // conferências conhecidas (sem conta de livro: AA contra KK fica perto de 82%)
    let kk = classe("KK").unwrap();
    let e = f64::from(t.eq[aa * 169 + kk]);
    assert!(e > 0.80 && e < 0.84, "AA x KK {e}");
}

#[test]
fn confere_com_app() {
    let texto = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dados/equity-app.json"))
        .expect("falta tests/dados/equity-app.json (gerado por uma implementação independente da equity)");
    let casos: Vec<serde_json::Value> = serde_json::from_str(&texto).unwrap();
    assert_eq!(casos.len(), 20);
    for caso in casos {
        let h = caso["heroi"].as_str().unwrap();
        let v = caso["vilao"].as_str().unwrap();
        let esperado = caso["equity"].as_f64().unwrap();
        let par = |s: &str| (carta(&s[0..2]).unwrap(), carta(&s[2..4]).unwrap());
        let e = equity_combo(par(h), par(v));
        assert!((e - esperado).abs() <= 1e-6, "{h} x {v}: rust {e}, app {esperado}");
    }
}
