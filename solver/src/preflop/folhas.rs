//! Valor das folhas do pré-flop: fold, all-in e flop a 2 ou a 3 jogadores, com rake e realização.
//!
//! Valor para o jogador i com a classe a, em bb: o que leva do pote menos o que pôs.
//! - Fold: quem fica leva o pote, sem rake.
//! - All-in: `eq · (pote − min(taxa · pote, teto))`, com a equity heads-up ou, a 3, a do trio.
//! - Flop a 2, divisão conservativa por par de mãos (h, v): `ρ · pote · R_h(h) e / (R_h(h) e + R_v(v) (1 − e))`,
//!   com `e` a equity heads-up de h contra v e `ρ` a fração do pote que os jogadores levam juntos
//!   depois do rake pós-flop (medida no spot da família). As duas partes de cada par somam
//!   `ρ · pote` qualquer que seja o range: o R só decide a proporção entre os jogadores.
//! - Flop a 3: o mesmo com as três partes, `ρ · pote · R_h e_h / (R_h e_h + R_v e_v + R_w e_w)`
//!   (o `m_multiway` multiplicaria os três R e se cancela: não tem mais efeito).
//! - Com o denominador zero (ninguém realiza nada), a divisão é pela equity pura. Com R = 1 e
//!   ρ = 1 a folha é a equity pura, o valor de antes sem R.

use super::arvore::{Arvore, Config, Tipo};
use super::classes::{n_combos, N_CLASSES};
use std::collections::BTreeMap;

/// Fatores de realização por família de spot: `[OOP, IP]`, 169 classes cada.
#[derive(Debug, Clone, PartialEq)]
pub struct Realizacao {
    pub por_familia: BTreeMap<String, [Vec<f64>; 2]>,
    /// ρ de cada família: a fração do pote que os dois jogadores levam juntos no spot medido
    /// (`realizacao::juntar`); o resto é o rake pós-flop. Família fora do mapa: ρ = 1, sem rake
    /// pós-flop (o R constante dos testes; a semente tem `RHO_SEMENTE`).
    pub rho: BTreeMap<String, f64>,
    /// Sem efeito desde a divisão conservativa (multiplicaria os três R do pote a 3, que se
    /// cancelam na divisão); fica no hash e na solução pela compatibilidade.
    pub m_multiway: f64,
}

impl Realizacao {
    /// O ρ da família (1 se ela não tem ρ medido).
    pub fn rho(&self, familia: &str) -> f64 {
        self.rho.get(familia).copied().unwrap_or(1.0)
    }
}

/// ρ da semente: 0,925, o total que a semente de antes da divisão conservativa (cada lado com o
/// próprio R, OOP 0,85 e IP 1,0) dava a um pote de equity meio a meio, `(0,85 + 1,0) / 2`. Perto
/// do medido na rodada 0 do 6-max (0,88 a 0,94). Com ρ = 1 a rodada 0 não teria rake pós-flop,
/// e o cenário de isolamento passava a preferir o limp com AA (teste `iso_ganha_com_premium`).
pub const RHO_SEMENTE: f64 = 0.925;

/// Semente: IP 1,0 e OOP 0,85 em todas as famílias da árvore; m = 1,0 e ρ = `RHO_SEMENTE`.
pub fn semente(a: &Arvore) -> Realizacao {
    let mut r = constante(a, 0.85, 1.0);
    r.rho = r.por_familia.keys().map(|f| (f.clone(), RHO_SEMENTE)).collect();
    r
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
    Realizacao { por_familia, rho: BTreeMap::new(), m_multiway: 1.0 }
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
