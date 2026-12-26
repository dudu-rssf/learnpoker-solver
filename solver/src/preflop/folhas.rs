//! Valor das folhas do pré-flop: fold, all-in e flop a 2 ou a 3 jogadores, com rake e realização.
//!
//! Valor para o jogador i com a classe a, em bb: o que leva do pote menos o que pôs.
//! - Fold: quem fica leva o pote, sem rake.
//! - All-in: `eq · (pote − min(taxa · pote, teto))`, com a equity heads-up ou, a 3, a do trio.
//! - Flop a 2: `pote · eq_hu · R[família][papel][a]` (o rake já está em R).
//! - Flop a 3: `pote · eq3 · R_equiv · m` (R do par heads-up equivalente vezes `m_multiway`).

use super::arvore::{Arvore, Config, Tipo};
use super::classes::{n_combos, N_CLASSES};
use std::collections::BTreeMap;

/// Fatores de realização por família de spot: `[OOP, IP]`, 169 classes cada.
#[derive(Debug, Clone, PartialEq)]
pub struct Realizacao {
    pub por_familia: BTreeMap<String, [Vec<f64>; 2]>,
    pub m_multiway: f64,
}

/// Semente: IP 1,0 e OOP 0,85 em todas as famílias da árvore; m = 1,0.
pub fn semente(a: &Arvore) -> Realizacao {
    constante(a, 0.85, 1.0)
}

/// R constante (OOP, IP) em todas as famílias que aparecem na árvore.
pub fn constante(a: &Arvore, oop: f64, ip: f64) -> Realizacao {
    let mut por_familia = BTreeMap::new();
    for f in &a.folhas {
        if let Tipo::Flop { realizacao, .. } = &f.tipo {
            for (fam, _) in realizacao {
                por_familia.entry(fam.clone()).or_insert_with(|| [vec![oop; N_CLASSES], vec![ip; N_CLASSES]]);
            }
        }
    }
    Realizacao { por_familia, m_multiway: 1.0 }
}

/// Rake de um all-in pré-flop (fichas): taxa do pote, no máximo o teto.
pub fn rake_allin(c: &Config, pote: i32) -> f64 {
    let teto = c.rake.teto_bb * 10.0;
    (c.rake.taxa * f64::from(pote)).min(teto)
}

/// Prior de cada classe: combos / 1326.
pub fn prior() -> Vec<f64> {
    (0..N_CLASSES).map(|h| n_combos(h) as f64 / 1326.0).collect()
}

/// `q[h * 169 + v]`: probabilidade da classe v do adversário dada a classe h do herói,
/// sem carta repetida: `pares[h][v] / (combos(h) · 1225)`.
pub fn condicional(pares: &[u16]) -> Vec<f64> {
    let mut q = vec![0.0; N_CLASSES * N_CLASSES];
    for h in 0..N_CLASSES {
        for v in 0..N_CLASSES {
            q[h * N_CLASSES + v] = f64::from(pares[h * N_CLASSES + v]) / (n_combos(h) as f64 * 1225.0);
        }
    }
    q
}

/// Distribuição da classe do adversário dada a classe `heroi`, com o alcance dele
/// (`alcance_adv[v]`, peso de cada classe no range): normalizada para somar 1.
pub fn alcance_condicional(pares: &[u16], heroi: usize, alcance_adv: &[f64]) -> Vec<f64> {
    let mut d: Vec<f64> = (0..N_CLASSES).map(|v| f64::from(pares[heroi * N_CLASSES + v]) * alcance_adv[v]).collect();
    let s: f64 = d.iter().sum();
    if s > 0.0 {
        d.iter_mut().for_each(|x| *x /= s);
    }
    d
}
