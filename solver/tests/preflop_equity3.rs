//! Equity a 3 jogadores por Monte Carlo.

use solver_learnpoker::preflop::classes::classe;
use solver_learnpoker::preflop::equity3::{
    calcular_trios, caminho_equity3, equity3_exata, equity3_trio, erro_padrao, idx, ler_equity3, trios_ordenados,
};

fn c(nome: &str) -> usize {
    classe(nome).unwrap()
}

#[test]
fn soma_um() {
    let lista = trios_ordenados();
    let passo = lista.len() / 1000;
    let amostra: Vec<_> = lista.iter().step_by(passo).take(1000).copied().collect();
    assert_eq!(amostra.len(), 1000);
    for (&(a, b, cc), (e, t)) in amostra.iter().zip(calcular_trios(&amostra, 200, 7)) {
        let s: f64 = e.iter().sum();
        assert!((s - 1.0).abs() <= 1e-6, "{a} {b} {cc}: {s}");
        assert!(e.iter().all(|&x| (0.0..=1.0).contains(&x)));
        let _ = t;
    }
}

#[test]
fn confere_enumeracao() {
    let n = 20_000;
    for (a, b, cc) in [("AA", "KK", "QQ"), ("AKs", "76s", "22")] {
        let (mc, t) = equity3_trio(c(a), c(b), c(cc), n, 12345);
        let exata = equity3_exata(c(a), c(b), c(cc));
        println!("{a} {b} {cc}: MC {mc:?} exata {exata:?} ({t} trios)");
        for k in 0..3 {
            let ep = erro_padrao(exata[k], u64::from(n));
            assert!((mc[k] - exata[k]).abs() <= 3.0 * ep, "{a} {b} {cc} [{k}]: MC {} exata {} (3 EP = {})", mc[k], exata[k], 3.0 * ep);
        }
    }
    // trios de combos possíveis: AA, KK, QQ não colidem (6^3); AA, AA, AA não existe
    assert_eq!(equity3_trio(c("AA"), c("KK"), c("QQ"), 1, 0).1, 216);
    assert_eq!(equity3_trio(c("AA"), c("AA"), c("AA"), 1, 0).1, 0);
    assert_eq!(equity3_trio(c("AA"), c("AA"), c("KK"), 1, 0).1, 6 * 6);
}

#[test]
fn deterministico() {
    let lista: Vec<_> = trios_ordenados().into_iter().step_by(150).collect();
    let a = calcular_trios(&lista, 200, 99);
    let um = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let b = um.install(|| calcular_trios(&lista, 200, 99));
    assert_eq!(a, b);
    let outra = calcular_trios(&lista[..50], 200, 100);
    assert_ne!(&a[..50], &outra[..]);
}

#[test]
fn simetria() {
    // classe repetida: as duas posições com a mesma classe ficam iguais
    let (e, _) = equity3_trio(c("KK"), c("KK"), c("AKs"), 2000, 1);
    assert_eq!(e[0], e[1]);
    let (e, _) = equity3_trio(c("AA"), c("72o"), c("AA"), 2000, 1);
    assert_eq!(e[0], e[2]);
}

/// Precisa da tabela gravada por `preflop-equity --tres`.
#[test]
fn tabela_gravada() {
    let t = ler_equity3(&caminho_equity3()).unwrap_or_else(|e| panic!("{e}: rode `preflop-equity --tres`"));
    let (aa, kk, qq) = (c("AA"), c("KK"), c("QQ"));
    let perms = [(aa, kk, qq, [0, 1, 2]), (kk, aa, qq, [1, 0, 2]), (qq, kk, aa, [2, 1, 0]), (kk, qq, aa, [1, 2, 0])];
    let base = t.eq[idx(aa, kk, qq)];
    for (x, y, z, p) in perms {
        let e = t.eq[idx(x, y, z)];
        for k in 0..3 {
            assert_eq!(e[k], base[p[k]]);
        }
        assert_eq!(t.trios[idx(x, y, z)], 216);
    }
    for k in (0..t.eq.len()).step_by(997) {
        let s: f32 = t.eq[k].iter().sum();
        assert!((s - 1.0).abs() < 1e-5);
    }
    println!("amostras {} semente {}", t.amostras, t.semente);
}
