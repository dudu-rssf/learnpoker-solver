//! Equity heads-up exata do pré-flop entre as 169 classes, com a contagem de pares de combos
//! sem carta repetida (o card removal exato no heads-up).

use super::avaliador::forca_bruta;
use super::classes::{combos, N_CLASSES};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MAGICO_HU: &[u8; 8] = b"LPEQHU01";

/// `pares[a * 169 + b]`: pares ordenados (combo de a, combo de b) sem carta em comum.
/// `eq[a * 169 + b]`: equity média de a contra b sobre esses pares (vitória + metade do empate).
#[derive(Debug, Clone, PartialEq)]
pub struct EquityHu {
    pub pares: Vec<u16>,
    pub eq: Vec<f32>,
}

/// Carta no formato "Ah", "Td", "2c".
pub fn carta(s: &str) -> Result<u8, String> {
    let mut it = s.chars();
    let (r, n) = (it.next(), it.next());
    if it.next().is_some() {
        return Err(format!("carta \"{s}\" inválida"));
    }
    let rank = match r {
        Some(c @ '2'..='9') => c as u8 - b'2',
        Some('T') => 8,
        Some('J') => 9,
        Some('Q') => 10,
        Some('K') => 11,
        Some('A') => 12,
        _ => return Err(format!("carta \"{s}\" inválida")),
    };
    let naipe = match n {
        Some('c') => 0,
        Some('d') => 1,
        Some('h') => 2,
        Some('s') => 3,
        _ => return Err(format!("carta \"{s}\" inválida")),
    };
    Ok(4 * rank + naipe)
}

/// Texto da carta ("Ah").
pub fn texto_carta(c: u8) -> String {
    let r = b"23456789TJQKA"[(c / 4) as usize] as char;
    let n = b"cdhs"[(c % 4) as usize] as char;
    format!("{r}{n}")
}

fn conflita(h: (u8, u8), v: (u8, u8)) -> bool {
    h.0 == v.0 || h.0 == v.1 || h.1 == v.0 || h.1 == v.1
}

/// Matriz 169 x 169 dos pares de combos sem carta repetida.
pub fn contar_pares() -> Vec<u16> {
    let todos: Vec<Vec<(u8, u8)>> = (0..N_CLASSES).map(combos).collect();
    let mut pares = vec![0u16; N_CLASSES * N_CLASSES];
    for a in 0..N_CLASSES {
        for b in 0..N_CLASSES {
            let n = todos[a]
                .iter()
                .map(|&h| todos[b].iter().filter(|&&v| !conflita(h, v)).count())
                .sum::<usize>();
            pares[a * N_CLASSES + b] = n as u16;
        }
    }
    pares
}

/// Equity exata de um combo contra outro, sem board: enumera os C(48, 5) boards.
pub fn equity_combo(h: (u8, u8), v: (u8, u8)) -> f64 {
    assert!(!conflita(h, v) && h.0 != h.1 && v.0 != v.1, "cartas repetidas");
    let vivas: Vec<usize> = (0..52u8)
        .filter(|&c| c != h.0 && c != h.1 && c != v.0 && c != v.1)
        .map(usize::from)
        .collect();
    let n = vivas.len();
    let (h0, h1, v0, v1) = (h.0 as usize, h.1 as usize, v.0 as usize, v.1 as usize);
    let (mut vit, mut emp, mut total) = (0u64, 0u64, 0u64);
    for a in 0..n - 4 {
        for b in a + 1..n - 3 {
            for c in b + 1..n - 2 {
                for d in c + 1..n - 1 {
                    for e in d + 1..n {
                        let bd = [vivas[a], vivas[b], vivas[c], vivas[d], vivas[e]];
                        let fh = forca_bruta([h0, h1, bd[0], bd[1], bd[2], bd[3], bd[4]]);
                        let fv = forca_bruta([v0, v1, bd[0], bd[1], bd[2], bd[3], bd[4]]);
                        total += 1;
                        if fh > fv {
                            vit += 1;
                        } else if fh == fv {
                            emp += 1;
                        }
                    }
                }
            }
        }
    }
    (vit as f64 + 0.5 * emp as f64) / total as f64
}

/// As 24 permutações dos naipes.
fn permutacoes() -> Vec<[u8; 4]> {
    let mut v = Vec::with_capacity(24);
    for a in 0..4u8 {
        for b in 0..4u8 {
            for c in 0..4u8 {
                for d in 0..4u8 {
                    if a != b && a != c && a != d && b != c && b != d && c != d {
                        v.push([a, b, c, d]);
                    }
                }
            }
        }
    }
    v
}

fn ordenar(a: u8, b: u8) -> (u8, u8) {
    if a > b {
        (a, b)
    } else {
        (b, a)
    }
}

fn chave(h: (u8, u8), v: (u8, u8)) -> u32 {
    (u32::from(h.0) << 18) | (u32::from(h.1) << 12) | (u32::from(v.0) << 6) | u32::from(v.1)
}

fn de_chave(k: u32) -> ((u8, u8), (u8, u8)) {
    let c = |s: u32| ((k >> s) & 63) as u8;
    ((c(18), c(12)), (c(6), c(0)))
}

/// Representante canônico do confronto pelo isomorfismo de naipe e pela troca herói/vilão:
/// (chave, trocado). Com `trocado`, a equity do herói é 1 menos a da chave.
fn canonico(h: (u8, u8), v: (u8, u8), perms: &[[u8; 4]]) -> (u32, bool) {
    let mut melhor = (u32::MAX, false);
    for p in perms {
        let m = |c: u8| 4 * (c / 4) + p[(c % 4) as usize];
        let hh = ordenar(m(h.0), m(h.1));
        let vv = ordenar(m(v.0), m(v.1));
        for (k, trocado) in [(chave(hh, vv), false), (chave(vv, hh), true)] {
            if k < melhor.0 {
                melhor = (k, trocado);
            }
        }
    }
    melhor
}

/// Calcula a tabela inteira por enumeração exata (uns minutos com todos os núcleos).
/// `progresso` recebe (feitos, total) de vez em quando.
pub fn calcular_equity_hu(progresso: &(dyn Fn(usize, usize) + Sync)) -> EquityHu {
    let perms = permutacoes();
    let todos: Vec<Vec<(u8, u8)>> = (0..N_CLASSES).map(combos).collect();
    // 1. os confrontos canônicos que aparecem
    let mut chaves = Vec::new();
    for a in 0..N_CLASSES {
        for b in a..N_CLASSES {
            for &h in &todos[a] {
                for &v in &todos[b] {
                    if !conflita(h, v) {
                        chaves.push(canonico(h, v, &perms).0);
                    }
                }
            }
        }
    }
    chaves.sort_unstable();
    chaves.dedup();
    // 2. equity de cada um, em paralelo (cada valor é independente: a ordem não muda nada)
    let total = chaves.len();
    let feitos = std::sync::atomic::AtomicUsize::new(0);
    let valores: Vec<f64> = chaves
        .par_iter()
        .map(|&k| {
            let (h, v) = de_chave(k);
            let e = equity_combo(h, v);
            let f = feitos.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if f % 500 == 0 {
                progresso(f, total);
            }
            e
        })
        .collect();
    let mapa: HashMap<u32, f64> = chaves.into_iter().zip(valores).collect();
    // 3. média por par de classes, na ordem fixa dos combos
    let pares = contar_pares();
    let mut eq = vec![0f32; N_CLASSES * N_CLASSES];
    for a in 0..N_CLASSES {
        for b in a..N_CLASSES {
            let (mut soma, mut n) = (0f64, 0u32);
            for &h in &todos[a] {
                for &v in &todos[b] {
                    if !conflita(h, v) {
                        let (k, trocado) = canonico(h, v, &perms);
                        let e = mapa[&k];
                        soma += if trocado { 1.0 - e } else { e };
                        n += 1;
                    }
                }
            }
            let m = if a == b { 0.5 } else { soma / f64::from(n) };
            eq[a * N_CLASSES + b] = m as f32;
            eq[b * N_CLASSES + a] = (1.0 - m) as f32;
        }
    }
    EquityHu { pares, eq }
}

/// FNV-1a de 64 bits.
pub fn fnv1a64(dados: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in dados {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Grava via `.tmp` e renomeação: um arquivo pela metade nunca fica com o nome final.
pub fn gravar_atomico(caminho: &Path, dados: &[u8]) -> Result<(), String> {
    if let Some(pasta) = caminho.parent() {
        std::fs::create_dir_all(pasta).map_err(|e| format!("{}: {e}", pasta.display()))?;
    }
    let tmp = caminho.with_extension("tmp");
    std::fs::write(&tmp, dados).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, caminho).map_err(|e| format!("{}: {e}", caminho.display()))
}

impl EquityHu {
    /// Equity de a contra b em f64 com `eq(a, b) + eq(b, a) = 1` exato (o f32 gravado perde o
    /// último bit de um dos lados).
    #[inline]
    pub fn eq_f64(&self, a: usize, b: usize) -> f64 {
        if a < b {
            f64::from(self.eq[a * N_CLASSES + b])
        } else if a > b {
            1.0 - f64::from(self.eq[b * N_CLASSES + a])
        } else {
            0.5
        }
    }

    pub fn gravar(&self, caminho: &Path) -> Result<(), String> {
        let mut corpo = Vec::with_capacity(4 + self.pares.len() * 6);
        corpo.extend_from_slice(&(N_CLASSES as u32).to_le_bytes());
        for p in &self.pares {
            corpo.extend_from_slice(&p.to_le_bytes());
        }
        for e in &self.eq {
            corpo.extend_from_slice(&e.to_le_bytes());
        }
        let mut dados = MAGICO_HU.to_vec();
        dados.extend_from_slice(&corpo);
        dados.extend_from_slice(&fnv1a64(&corpo).to_le_bytes());
        gravar_atomico(caminho, &dados)
    }
}

/// Lê a tabela e confere o cabeçalho e o hash.
pub fn ler_equity_hu(caminho: &Path) -> Result<EquityHu, String> {
    let dados = std::fs::read(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    let n2 = N_CLASSES * N_CLASSES;
    let esperado = 8 + 4 + n2 * 2 + n2 * 4 + 8;
    if dados.len() != esperado || &dados[..8] != MAGICO_HU {
        return Err(format!("{}: arquivo de equity inválido", caminho.display()));
    }
    let corpo = &dados[8..esperado - 8];
    let hash = u64::from_le_bytes(dados[esperado - 8..].try_into().unwrap());
    if fnv1a64(corpo) != hash {
        return Err(format!("{}: hash não confere", caminho.display()));
    }
    let mut pares = Vec::with_capacity(n2);
    let mut eq = Vec::with_capacity(n2);
    let base = 4;
    for i in 0..n2 {
        pares.push(u16::from_le_bytes(corpo[base + 2 * i..base + 2 * i + 2].try_into().unwrap()));
    }
    let base = 4 + 2 * n2;
    for i in 0..n2 {
        eq.push(f32::from_le_bytes(corpo[base + 4 * i..base + 4 * i + 4].try_into().unwrap()));
    }
    Ok(EquityHu { pares, eq })
}

/// Onde o `preflop-equity` grava a tabela heads-up.
pub fn caminho_equity_hu() -> PathBuf {
    pasta_dados().join("equity-hu.bin")
}

/// `solver/preflop/dados` (fora do git).
pub fn pasta_dados() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("preflop").join("dados")
}
