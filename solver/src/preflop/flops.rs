//! Flops canônicos (isomorfismo de naipe), subconjunto ponderado e equity de range contra
//! range num flop.

use super::avaliador::forca_bruta;
use super::equity::texto_carta;
use rayon::prelude::*;
use std::collections::BTreeMap;

/// Total de flops: C(52, 3).
pub const TOTAL_FLOPS: u32 = 22_100;

fn perms() -> Vec<[u8; 4]> {
    let mut v = Vec::new();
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

fn desc(mut f: [u8; 3]) -> [u8; 3] {
    f.sort_unstable_by(|a, b| b.cmp(a));
    f
}

/// Os 1755 flops canônicos (cartas da maior para a menor) com o número de flops de cada um
/// (os pesos somam 22.100). Ordem: crescente pelo representante.
pub fn flops_canonicos() -> Vec<([u8; 3], u32)> {
    let ps = perms();
    let mut mapa: BTreeMap<[u8; 3], u32> = BTreeMap::new();
    for a in 0..52u8 {
        for b in a + 1..52 {
            for c in b + 1..52 {
                let canon = ps
                    .iter()
                    .map(|p| desc([a, b, c].map(|x| 4 * (x / 4) + p[(x % 4) as usize])))
                    .min()
                    .unwrap();
                *mapa.entry(canon).or_insert(0) += 1;
            }
        }
    }
    mapa.into_iter().collect()
}

/// Texto do flop ("Kh7d2c").
pub fn texto_flop(f: &[u8; 3]) -> String {
    f.iter().map(|&c| texto_carta(c)).collect()
}

/// Chave de textura: naipes (rainbow, two-tone, monotone), par (sem, par, trinca), carta alta,
/// conexão (distância entre a maior e a menor sem par, com o A valendo 1 no wheel), meio, baixa.
fn textura(f: &[u8; 3]) -> (u8, u8, std::cmp::Reverse<u8>, u8, std::cmp::Reverse<u8>, std::cmp::Reverse<u8>) {
    let naipes = {
        let mut s = [f[0] % 4, f[1] % 4, f[2] % 4];
        s.sort_unstable();
        let distintos = 1 + u8::from(s[1] != s[0]) + u8::from(s[2] != s[1]);
        3 - distintos // 0 rainbow, 1 two-tone, 2 monotone
    };
    let r = [f[0] / 4, f[1] / 4, f[2] / 4]; // já em ordem decrescente
    let par = if r[0] == r[1] && r[1] == r[2] {
        2
    } else if r[0] == r[1] || r[1] == r[2] {
        1
    } else {
        0
    };
    let conexao = if par == 0 {
        let normal = r[0] - r[2];
        // wheel: A (12) como -1
        let wheel = if r[0] == 12 { r[1] + 1 } else { u8::MAX };
        normal.min(wheel)
    } else {
        0
    };
    use std::cmp::Reverse;
    (naipes, par, Reverse(r[0]), conexao, Reverse(r[1]), Reverse(r[2]))
}

/// Subconjunto estratificado de `n` flops: os canônicos em ordem de textura (naipes, par,
/// carta alta, conexão) cortados em `n` blocos de mesmo peso; cada bloco é representado pelo
/// flop do meio do bloco, com o peso do bloco (22.100 / n). Determinístico.
pub fn subconjunto(n: usize) -> Vec<([u8; 3], f64)> {
    let mut todos = flops_canonicos();
    todos.sort_by_key(|(f, _)| (textura(f), *f));
    let bloco = f64::from(TOTAL_FLOPS) / n as f64;
    let mut out = Vec::with_capacity(n);
    let mut acumulado = 0f64;
    let mut k = 0;
    for (f, w) in &todos {
        let fim = acumulado + f64::from(*w);
        while k < n && (k as f64 + 0.5) * bloco < fim {
            out.push((*f, bloco));
            k += 1;
        }
        acumulado = fim;
    }
    out
}

/// Equity do range 1 contra o range 2 no flop, enumerando turn e river, com card removal.
/// Ranges como (carta, carta, peso).
pub fn equity_no_flop(r1: &[(u8, u8, f64)], r2: &[(u8, u8, f64)], flop: [u8; 3]) -> f64 {
    let morto = (1u64 << flop[0]) | (1u64 << flop[1]) | (1u64 << flop[2]);
    let livre = |&&(a, b, w): &&(u8, u8, f64)| w > 0.0 && morto & ((1u64 << a) | (1u64 << b)) == 0;
    let h1: Vec<(u8, u8, f64)> = r1.iter().filter(livre).copied().collect();
    let h2: Vec<(u8, u8, f64)> = r2.iter().filter(livre).copied().collect();
    let cartas: Vec<u8> = (0..52u8).filter(|&c| morto & (1u64 << c) == 0).collect();
    let mut runouts = Vec::new();
    for i in 0..cartas.len() {
        for j in i + 1..cartas.len() {
            runouts.push((cartas[i], cartas[j]));
        }
    }
    let partes: Vec<(f64, f64)> = runouts
        .par_iter()
        .map(|&(t, r)| {
            let m = morto | (1u64 << t) | (1u64 << r);
            let board = [flop[0] as usize, flop[1] as usize, flop[2] as usize, t as usize, r as usize];
            let forca = |&(a, b, _): &(u8, u8, f64)| {
                forca_bruta([a as usize, b as usize, board[0], board[1], board[2], board[3], board[4]])
            };
            let ok = |&&(a, b, _): &&(u8, u8, f64)| m & ((1u64 << a) | (1u64 << b)) == 0;
            let mut a: Vec<(i32, (u8, u8, f64))> = h1.iter().filter(ok).map(|x| (forca(x), *x)).collect();
            let mut v: Vec<(i32, (u8, u8, f64))> = h2.iter().filter(ok).map(|x| (forca(x), *x)).collect();
            a.sort_by_key(|x| x.0);
            v.sort_by_key(|x| x.0);
            // mesmos combos nos dois ranges: peso do vilão por combo, para tirar o próprio
            let mut peso_v = vec![0f64; 52 * 52];
            let (mut tot, mut tot_c) = (0f64, [0f64; 52]);
            for &(_, (x, y, w)) in &v {
                peso_v[x as usize * 52 + y as usize] += w;
                peso_v[y as usize * 52 + x as usize] += w;
                tot += w;
                tot_c[x as usize] += w;
                tot_c[y as usize] += w;
            }
            let (mut menor, mut menor_c) = (0f64, [0f64; 52]);
            let (mut num, mut den) = (0f64, 0f64);
            let mut iv = 0;
            let mut ia = 0;
            while ia < a.len() {
                let s = a[ia].0;
                while iv < v.len() && v[iv].0 < s {
                    let (_, (x, y, w)) = v[iv];
                    menor += w;
                    menor_c[x as usize] += w;
                    menor_c[y as usize] += w;
                    iv += 1;
                }
                // empates com a mesma força
                let (mut igual, mut igual_c) = (0f64, [0f64; 52]);
                let mut jv = iv;
                while jv < v.len() && v[jv].0 == s {
                    let (_, (x, y, w)) = v[jv];
                    igual += w;
                    igual_c[x as usize] += w;
                    igual_c[y as usize] += w;
                    jv += 1;
                }
                while ia < a.len() && a[ia].0 == s {
                    let (_, (x, y, w)) = a[ia];
                    let (xu, yu) = (x as usize, y as usize);
                    let proprio = peso_v[xu * 52 + yu];
                    let ganha = menor - menor_c[xu] - menor_c[yu];
                    let empata = igual - igual_c[xu] - igual_c[yu] + proprio;
                    let compat = tot - tot_c[xu] - tot_c[yu] + proprio;
                    num += w * (ganha + 0.5 * empata);
                    den += w * compat;
                    ia += 1;
                }
            }
            (num, den)
        })
        .collect();
    // soma na ordem fixa dos runouts: o mesmo resultado com qualquer número de threads
    let (num, den) = partes.iter().fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
    num / den
}

/// Combos de um range no formato do postflop-solver, com o peso de cada um.
pub fn combos_do_range(texto: &str) -> Result<Vec<(u8, u8, f64)>, String> {
    let r: postflop_solver::Range = texto.parse()?;
    let mut v = Vec::new();
    for a in 0..52u8 {
        for b in 0..a {
            let w = r.get_weight_by_cards(a, b);
            if w > 0.0 {
                v.push((a, b, f64::from(w)));
            }
        }
    }
    Ok(v)
}
