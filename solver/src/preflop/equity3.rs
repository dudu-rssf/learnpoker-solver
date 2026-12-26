//! Equity a 3 jogadores no pré-flop por Monte Carlo, sobre as 169 classes.
//!
//! Para cada trio de classes (a <= b <= c), sorteia um trio de combos sem carta repetida
//! (uniforme entre todos os trios possíveis) e um board de 5 cartas das 46 que sobram; quem
//! empata divide. A semente de cada trio sai da semente geral e do índice do trio, então o
//! resultado não depende da ordem em que as threads trabalham. Junto vai a contagem exata dos
//! trios de combos sem carta repetida (o card removal entre os três).

use super::avaliador::forca_bruta;
use super::classes::{combos, N_CLASSES};
use super::equity::{fnv1a64, gravar_atomico, pasta_dados};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

const MAGICO_3: &[u8; 8] = b"LPEQ3_01";
const N3: usize = N_CLASSES * N_CLASSES * N_CLASSES;

/// `eq[idx(a, b, c)][k]`: parte do pote do jogador `k` (0 com a, 1 com b, 2 com c).
/// `trios[idx(a, b, c)]`: trios de combos sem carta repetida (0 quando não existe nenhum, e aí a
/// equity fica em 1/3 para cada um, sem uso).
#[derive(Debug, Clone, PartialEq)]
pub struct Equity3 {
    pub eq: Vec<[f32; 3]>,
    pub trios: Vec<u16>,
    pub amostras: u32,
    pub semente: u64,
}

#[inline]
pub fn idx(a: usize, b: usize, c: usize) -> usize {
    (a * N_CLASSES + b) * N_CLASSES + c
}

/// splitmix64 (Steele, Lea e Flood, 2014), escrito aqui para não ter dependência.
#[derive(Debug, Clone)]
pub struct SplitMix64(pub u64);

impl SplitMix64 {
    #[inline]
    pub fn proximo(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Inteiro em [0, n) (multiplicação de 32 bits; o viés é de n / 2^32, desprezível aqui).
    #[inline]
    pub fn abaixo(&mut self, n: u32) -> u32 {
        (((self.proximo() >> 32) * u64::from(n)) >> 32) as u32
    }
}

/// Erro padrão de uma proporção p com n amostras.
pub fn erro_padrao(p: f64, n: u64) -> f64 {
    (p * (1.0 - p) / n as f64).sqrt()
}

fn mascara(c: (u8, u8)) -> u64 {
    (1u64 << c.0) | (1u64 << c.1)
}

/// Os trios de combos sem carta repetida das três classes.
fn trios_validos(a: usize, b: usize, c: usize) -> Vec<[(u8, u8); 3]> {
    let (ca, cb, cc) = (combos(a), combos(b), combos(c));
    let mut v = Vec::new();
    for &x in &ca {
        for &y in &cb {
            if mascara(x) & mascara(y) != 0 {
                continue;
            }
            for &z in &cc {
                if (mascara(x) | mascara(y)) & mascara(z) == 0 {
                    v.push([x, y, z]);
                }
            }
        }
    }
    v
}

#[inline]
fn partes(maos: &[(u8, u8); 3], board: &[usize; 5], soma: &mut [f64; 3]) {
    let f = |m: (u8, u8)| {
        forca_bruta([m.0 as usize, m.1 as usize, board[0], board[1], board[2], board[3], board[4]])
    };
    let v = [f(maos[0]), f(maos[1]), f(maos[2])];
    let max = v[0].max(v[1]).max(v[2]);
    let k = v.iter().filter(|&&x| x == max).count() as f64;
    for i in 0..3 {
        if v[i] == max {
            soma[i] += 1.0 / k;
        }
    }
}

/// Simetria entre classes iguais: a mesma classe em dois lugares recebe a média dos dois.
fn simetrizar(a: usize, b: usize, c: usize, e: &mut [f64; 3]) {
    if a == b && b == c {
        *e = [1.0 / 3.0; 3];
    } else if a == b {
        let m = 0.5 * (e[0] + e[1]);
        e[0] = m;
        e[1] = m;
    } else if b == c {
        let m = 0.5 * (e[1] + e[2]);
        e[1] = m;
        e[2] = m;
    } else if a == c {
        let m = 0.5 * (e[0] + e[2]);
        e[0] = m;
        e[2] = m;
    }
}

/// Monte Carlo de um trio de classes: (parte de cada um, trios de combos possíveis).
pub fn equity3_trio(a: usize, b: usize, c: usize, amostras: u32, semente: u64) -> ([f64; 3], u16) {
    let validos = trios_validos(a, b, c);
    if validos.is_empty() {
        return ([1.0 / 3.0; 3], 0);
    }
    let mut rng = SplitMix64(semente ^ (idx(a, b, c) as u64).wrapping_mul(0xD1B5_4A32_D192_ED03));
    let mut soma = [0f64; 3];
    for _ in 0..amostras {
        let maos = &validos[rng.abaixo(validos.len() as u32) as usize];
        let mut usadas = mascara(maos[0]) | mascara(maos[1]) | mascara(maos[2]);
        let mut board = [0usize; 5];
        for carta in &mut board {
            loop {
                let x = rng.abaixo(52);
                if usadas & (1u64 << x) == 0 {
                    usadas |= 1u64 << x;
                    *carta = x as usize;
                    break;
                }
            }
        }
        partes(maos, &board, &mut soma);
    }
    let mut e = soma.map(|s| s / f64::from(amostras));
    simetrizar(a, b, c, &mut e);
    (e, validos.len() as u16)
}

/// Enumeração exata de um trio de classes (todos os trios de combos e os C(46, 5) boards).
/// Lenta (segundos a minutos): só para conferir o Monte Carlo.
pub fn equity3_exata(a: usize, b: usize, c: usize) -> [f64; 3] {
    let validos = trios_validos(a, b, c);
    let somas: Vec<[f64; 3]> = validos
        .par_iter()
        .map(|maos| {
            let usadas = mascara(maos[0]) | mascara(maos[1]) | mascara(maos[2]);
            let vivas: Vec<usize> = (0..52).filter(|&x| usadas & (1u64 << x) == 0).collect();
            let n = vivas.len();
            let mut soma = [0f64; 3];
            let mut total = 0f64;
            for i in 0..n - 4 {
                for j in i + 1..n - 3 {
                    for k in j + 1..n - 2 {
                        for l in k + 1..n - 1 {
                            for m in l + 1..n {
                                partes(maos, &[vivas[i], vivas[j], vivas[k], vivas[l], vivas[m]], &mut soma);
                                total += 1.0;
                            }
                        }
                    }
                }
            }
            soma.map(|s| s / total)
        })
        .collect();
    let mut e = [0f64; 3];
    for s in &somas {
        for i in 0..3 {
            e[i] += s[i] / somas.len() as f64;
        }
    }
    e
}

/// Os trios ordenados a <= b <= c (818.805).
pub fn trios_ordenados() -> Vec<(usize, usize, usize)> {
    let mut v = Vec::with_capacity(818_805);
    for a in 0..N_CLASSES {
        for b in a..N_CLASSES {
            for c in b..N_CLASSES {
                v.push((a, b, c));
            }
        }
    }
    v
}

/// Monte Carlo de uma lista de trios ordenados, em paralelo (o resultado não depende das threads).
pub fn calcular_trios(lista: &[(usize, usize, usize)], amostras: u32, semente: u64) -> Vec<([f64; 3], u16)> {
    lista.par_iter().map(|&(a, b, c)| equity3_trio(a, b, c, amostras, semente)).collect()
}

/// A tabela inteira (169^3, preenchida pelas permutações dos trios ordenados).
pub fn calcular_equity3(amostras: u32, semente: u64) -> Equity3 {
    let lista = trios_ordenados();
    let valores = calcular_trios(&lista, amostras, semente);
    let mut eq = vec![[0f32; 3]; N3];
    let mut trios = vec![0u16; N3];
    for (&(a, b, c), (e, t)) in lista.iter().zip(&valores) {
        let cl = [a, b, c];
        for p in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            let i = idx(cl[p[0]], cl[p[1]], cl[p[2]]);
            eq[i] = [e[p[0]] as f32, e[p[1]] as f32, e[p[2]] as f32];
            trios[i] = *t;
        }
    }
    Equity3 { eq, trios, amostras, semente }
}

impl Equity3 {
    fn corpo(&self) -> Vec<u8> {
        let mut c = Vec::with_capacity(16 + N3 * 14);
        c.extend_from_slice(&(N_CLASSES as u32).to_le_bytes());
        c.extend_from_slice(&self.amostras.to_le_bytes());
        c.extend_from_slice(&self.semente.to_le_bytes());
        for e in &self.eq {
            for x in e {
                c.extend_from_slice(&x.to_le_bytes());
            }
        }
        for t in &self.trios {
            c.extend_from_slice(&t.to_le_bytes());
        }
        c
    }

    /// Os bytes do arquivo (cabeçalho, corpo e hash).
    pub fn bytes(&self) -> Vec<u8> {
        let corpo = self.corpo();
        let mut d = MAGICO_3.to_vec();
        d.extend_from_slice(&corpo);
        d.extend_from_slice(&fnv1a64(&corpo).to_le_bytes());
        d
    }

    pub fn gravar(&self, caminho: &Path) -> Result<(), String> {
        gravar_atomico(caminho, &self.bytes())
    }
}

pub fn ler_equity3(caminho: &Path) -> Result<Equity3, String> {
    let d = std::fs::read(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    let tam = 8 + 16 + N3 * 12 + N3 * 2 + 8;
    if d.len() != tam || &d[..8] != MAGICO_3 {
        return Err(format!("{}: arquivo de equity a 3 inválido", caminho.display()));
    }
    let corpo = &d[8..tam - 8];
    if fnv1a64(corpo) != u64::from_le_bytes(d[tam - 8..].try_into().unwrap()) {
        return Err(format!("{}: hash não confere", caminho.display()));
    }
    let u32_em = |i: usize| u32::from_le_bytes(corpo[i..i + 4].try_into().unwrap());
    let amostras = u32_em(4);
    let semente = u64::from_le_bytes(corpo[8..16].try_into().unwrap());
    let f = |i: usize| f32::from_le_bytes(corpo[i..i + 4].try_into().unwrap());
    let base = 16;
    let eq = (0..N3).map(|k| [f(base + 12 * k), f(base + 12 * k + 4), f(base + 12 * k + 8)]).collect();
    let base = 16 + 12 * N3;
    let trios = (0..N3).map(|k| u16::from_le_bytes(corpo[base + 2 * k..base + 2 * k + 2].try_into().unwrap())).collect();
    Ok(Equity3 { eq, trios, amostras, semente })
}

pub fn caminho_equity3() -> PathBuf {
    pasta_dados().join("equity-3.bin")
}
