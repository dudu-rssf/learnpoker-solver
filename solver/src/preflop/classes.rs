//! As 169 classes de mão do pré-flop.
//!
//! Índice `13 * i + j` com as ranks A, K, ..., 2 (i = 0 é o A): `i == j` par, `i < j` suited,
//! `i > j` offsuit. A mesma ordem do app (`CLASSES[0] = "AA"`, `[1] = "AKs"`, `[13] = "AKo"`).
//! Carta como no postflop-solver: `4 * rank + naipe`, rank 0 = 2, ..., 12 = A.

pub const N_CLASSES: usize = 169;
/// Tabela escrita por extenso; conferida no teste `classes_169`.
pub const CLASSES: [&str; 169] = 
    [
        "AA", "AKs", "AQs", "AJs", "ATs", "A9s", "A8s", "A7s", "A6s", "A5s", "A4s", "A3s", "A2s",
        "AKo", "KK", "KQs", "KJs", "KTs", "K9s", "K8s", "K7s", "K6s", "K5s", "K4s", "K3s", "K2s",
        "AQo", "KQo", "QQ", "QJs", "QTs", "Q9s", "Q8s", "Q7s", "Q6s", "Q5s", "Q4s", "Q3s", "Q2s",
        "AJo", "KJo", "QJo", "JJ", "JTs", "J9s", "J8s", "J7s", "J6s", "J5s", "J4s", "J3s", "J2s",
        "ATo", "KTo", "QTo", "JTo", "TT", "T9s", "T8s", "T7s", "T6s", "T5s", "T4s", "T3s", "T2s",
        "A9o", "K9o", "Q9o", "J9o", "T9o", "99", "98s", "97s", "96s", "95s", "94s", "93s", "92s",
        "A8o", "K8o", "Q8o", "J8o", "T8o", "98o", "88", "87s", "86s", "85s", "84s", "83s", "82s",
        "A7o", "K7o", "Q7o", "J7o", "T7o", "97o", "87o", "77", "76s", "75s", "74s", "73s", "72s",
        "A6o", "K6o", "Q6o", "J6o", "T6o", "96o", "86o", "76o", "66", "65s", "64s", "63s", "62s",
        "A5o", "K5o", "Q5o", "J5o", "T5o", "95o", "85o", "75o", "65o", "55", "54s", "53s", "52s",
        "A4o", "K4o", "Q4o", "J4o", "T4o", "94o", "84o", "74o", "64o", "54o", "44", "43s", "42s",
        "A3o", "K3o", "Q3o", "J3o", "T3o", "93o", "83o", "73o", "63o", "53o", "43o", "33", "32s",
        "A2o", "K2o", "Q2o", "J2o", "T2o", "92o", "82o", "72o", "62o", "52o", "42o", "32o", "22",
    ];

/// Rank no postflop-solver (0 = 2, 12 = A) da linha ou coluna `i` da grade.
#[inline]
fn rank(i: usize) -> u8 {
    12 - i as u8
}

/// Os combos da classe, cada um com a carta maior primeiro (6 no par, 4 no suited, 12 no offsuit).
pub fn combos(classe: usize) -> Vec<(u8, u8)> {
    let (i, j) = (classe / 13, classe % 13);
    let mut v = Vec::with_capacity(12);
    if i == j {
        let r = rank(i);
        for s1 in (0..4u8).rev() {
            for s2 in (0..s1).rev() {
                v.push((4 * r + s1, 4 * r + s2));
            }
        }
    } else if i < j {
        let (alta, baixa) = (rank(i), rank(j));
        for s in (0..4u8).rev() {
            v.push((4 * alta + s, 4 * baixa + s));
        }
    } else {
        let (alta, baixa) = (rank(j), rank(i));
        for s1 in (0..4u8).rev() {
            for s2 in (0..4u8).rev() {
                if s1 != s2 {
                    v.push((4 * alta + s1, 4 * baixa + s2));
                }
            }
        }
    }
    v
}

/// A classe de um combo, em qualquer ordem das cartas.
pub fn classe_do_combo(c1: u8, c2: u8) -> usize {
    let (r1, r2) = ((c1 / 4) as usize, (c2 / 4) as usize);
    let (alta, baixa) = if r1 >= r2 { (r1, r2) } else { (r2, r1) };
    let (i, j) = (12 - alta, 12 - baixa);
    if alta == baixa {
        13 * i + i
    } else if c1 % 4 == c2 % 4 {
        13 * i + j
    } else {
        13 * j + i
    }
}

/// O índice da classe pelo nome ("AKs", "72o", "TT").
pub fn classe(nome: &str) -> Option<usize> {
    CLASSES.iter().position(|c| *c == nome)
}

/// Combos da classe: 6, 4 ou 12.
pub fn n_combos(classe: usize) -> usize {
    let (i, j) = (classe / 13, classe % 13);
    if i == j {
        6
    } else if i < j {
        4
    } else {
        12
    }
}
