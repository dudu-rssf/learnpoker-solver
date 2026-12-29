//! Flops canônicos (isomorfismo de naipe), subconjunto ponderado e equity de range contra
//! range num flop.

use super::avaliador::forca_bruta;
use super::equity::{carta, fnv1a64, texto_carta};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::Path;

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

/// Contagem por posto (2..A) das cartas dos flops, contando o par duas vezes e a trinca três.
pub fn contagem_por_posto(flops: &[[u8; 3]]) -> [u32; 13] {
    let mut c = [0u32; 13];
    for f in flops {
        for &x in f {
            c[(x / 4) as usize] += 1;
        }
    }
    c
}

/// Subconjunto de `n` flops estratificado como o `subconjunto` (os mesmos `n` blocos de mesmo
/// peso na ordem de textura, cada um com peso 22.100 / n) e equilibrado por posto: cada posto
/// A..2 aparece o mesmo número de vezes nas 3n cartas, com diferença máxima de 1 (exata quando
/// `n` é múltiplo de 13; contando o par duas vezes).
///
/// Em vez do flop do meio, cada bloco fica com um flop do próprio bloco que tenha os mesmos
/// naipes (rainbow, two-tone, monotone) e o mesmo par (sem, par, trinca) do flop do meio, então
/// a cobertura desses dois eixos é idêntica à do `subconjunto`. A escolha é gulosa na ordem dos
/// blocos (o candidato que mais aproxima a contagem por posto da meta 3n/13, desempate pelo mais
/// perto do meio do bloco) e depois melhorada por trocas de um bloco por vez até não haver
/// melhora em (desvio por posto, distância ao meio). Determinístico.
pub fn subconjunto_equilibrado(n: usize) -> Vec<([u8; 3], f64)> {
    if n == 0 {
        return Vec::new();
    }
    let mut todos = flops_canonicos();
    todos.sort_by_key(|(f, _)| (textura(f), *f));
    let bloco = f64::from(TOTAL_FLOPS) / n as f64;
    // intervalo de peso acumulado de cada flop
    let mut ini = Vec::with_capacity(todos.len());
    let mut acumulado = 0f64;
    for (_, w) in &todos {
        ini.push(acumulado);
        acumulado += f64::from(*w);
    }
    let fim = |i: usize| ini[i] + f64::from(todos[i].1);
    let eixo = |f: &[u8; 3]| {
        let t = textura(f);
        (t.0, t.1)
    };
    // flop do meio de cada bloco (o mesmo do `subconjunto`) e candidatos do bloco
    let mut meio = Vec::with_capacity(n);
    let mut candidatos: Vec<Vec<usize>> = Vec::with_capacity(n);
    for k in 0..n {
        let alvo = (k as f64 + 0.5) * bloco;
        let m = (0..todos.len()).find(|&i| alvo < fim(i)).unwrap_or(todos.len() - 1);
        let (a, b) = (k as f64 * bloco, (k as f64 + 1.0) * bloco);
        let e = eixo(&todos[m].0);
        let c: Vec<usize> = (0..todos.len())
            .filter(|&i| ini[i] < b && fim(i) > a && eixo(&todos[i].0) == e)
            .collect();
        meio.push(m);
        candidatos.push(c);
    }
    let postos = |i: usize| todos[i].0.map(|x| (x / 4) as usize);
    // desvio inteiro: soma de (13·c − 3n)² sobre os postos
    let meta = 3 * n as i64;
    let desvio = |c: &[i64; 13]| c.iter().map(|&x| (13 * x - meta).pow(2)).sum::<i64>();
    let minimo = {
        let r = meta % 13;
        r * (13 - r).pow(2) + (13 - r) * r * r
    };
    let dist = |k: usize, i: usize| (i as i64 - meio[k] as i64).abs();
    let mut usado = vec![false; todos.len()];
    let mut cont = [0i64; 13];
    let mut escolha = vec![usize::MAX; n];
    // passo guloso na ordem dos blocos; o custo olha só o posto (a meta é a final)
    for k in 0..n {
        let mut melhor: Option<(i64, i64, usize)> = None;
        for &i in &candidatos[k] {
            if usado[i] {
                continue;
            }
            let mut c = cont;
            for p in postos(i) {
                c[p] += 1;
            }
            // excesso sobre a meta pesa; abaixo dela ainda não (os blocos seguintes completam)
            let custo: i64 = c.iter().map(|&x| (13 * x - meta).max(0).pow(2)).sum();
            let chave = (custo, dist(k, i), i);
            if melhor.is_none_or(|m| chave < m) {
                melhor = Some(chave);
            }
        }
        let i = melhor.map(|m| m.2).unwrap_or(meio[k]);
        escolha[k] = i;
        usado[i] = true;
        for p in postos(i) {
            cont[p] += 1;
        }
    }
    // melhora local: troca o flop de um bloco (ou de dois blocos ao mesmo tempo, quando a troca
    // de um só não basta) se baixar (desvio por posto, distância ao meio)
    let soma = |c: &mut [i64; 13], i: usize, s: i64| {
        for p in postos(i) {
            c[p] += s;
        }
    };
    loop {
        let mut mudou = false;
        for k in 0..n {
            let atual = escolha[k];
            let mut base = cont;
            soma(&mut base, atual, -1);
            let chave_de = |i: usize| {
                let mut c = base;
                soma(&mut c, i, 1);
                (desvio(&c), dist(k, i))
            };
            let mut melhor = (chave_de(atual), atual);
            for &i in &candidatos[k] {
                if !usado[i] && chave_de(i) < melhor.0 {
                    melhor = (chave_de(i), i);
                }
            }
            if melhor.1 != atual {
                let i = melhor.1;
                usado[atual] = false;
                usado[i] = true;
                escolha[k] = i;
                cont = base;
                soma(&mut cont, i, 1);
                mudou = true;
            }
        }
        // com o desvio no mínimo possível (postos com q ou q + 1 cartas), a troca dupla só
        // aproximaria do meio: para aqui
        if mudou {
            continue;
        }
        if desvio(&cont) == minimo {
            break;
        }
        // troca dupla: a melhor sobre todos os pares de blocos
        let chave_atual = (desvio(&cont), (0..n).map(|k| dist(k, escolha[k])).sum::<i64>());
        let mut melhor: Option<((i64, i64), usize, usize, usize, usize)> = None;
        for k1 in 0..n {
            for k2 in k1 + 1..n {
                let (a1, a2) = (escolha[k1], escolha[k2]);
                let mut base = cont;
                soma(&mut base, a1, -1);
                soma(&mut base, a2, -1);
                let resto = chave_atual.1 - dist(k1, a1) - dist(k2, a2);
                for &i1 in &candidatos[k1] {
                    if usado[i1] && i1 != a1 {
                        continue;
                    }
                    let mut c1 = base;
                    soma(&mut c1, i1, 1);
                    for &i2 in &candidatos[k2] {
                        if (usado[i2] && i2 != a2) || i2 == i1 {
                            continue;
                        }
                        let mut c = c1;
                        soma(&mut c, i2, 1);
                        let ch = (desvio(&c), resto + dist(k1, i1) + dist(k2, i2));
                        if ch < chave_atual && melhor.is_none_or(|m| ch < m.0) {
                            melhor = Some((ch, k1, i1, k2, i2));
                        }
                    }
                }
            }
        }
        let Some((_, k1, i1, k2, i2)) = melhor else { break };
        for k in [k1, k2] {
            usado[escolha[k]] = false;
            soma(&mut cont, escolha[k], -1);
        }
        for (k, i) in [(k1, i1), (k2, i2)] {
            usado[i] = true;
            escolha[k] = i;
            soma(&mut cont, i, 1);
        }
    }
    escolha.into_iter().map(|i| (todos[i].0, bloco)).collect()
}

/// O conjunto de flops da produção: o nome e o arquivo (`src/preflop/<nome>.json`, lista de
/// `{"flop": "AcKd7h", "peso": 850.0}`, pesos somando 22.100). O arquivo fica em `src/` de
/// propósito: entra no binário (`include_str!`) e no hash do código do crate
/// (`nuvem/estado.sh codigo`, que lê `src/`), então trocar o conjunto, ou mexer no arquivo, muda o
/// código e o estado de uma rodada feita com outro conjunto é recusado.
///
/// O flops-26 (29/12/2026): cada posto 6 vezes nas 78 cartas e pesos desiguais (383 a 1.390,
/// tamanho efetivo 23,9), escolhidos por otimização fora do crate para o set de cada par, o par de
/// kicker, o overpair, o top pair, a textura de naipe, o pareamento, a carta alta e a conexão
/// ficarem perto dos 22.100 flops. O `subconjunto_equilibrado(26)`, de pesos iguais, deixava o set
/// de cinco pares a 2,4 pontos do real (os postos que aparecem num flop pareado ficam em 5 flops em
/// vez de 6) e o par de kicker do A8s a 4,4. O teste `conjunto_da_producao` fixa esses critérios.
pub const NOME_PRODUCAO: &str = "flops-26";
const JSON_PRODUCAO: &str = include_str!("flops-26.json");

/// Lê um flop no formato de `texto_flop` ("Kh7d2c": três cartas distintas, da maior para a menor).
/// Recusa outra ordem: o texto dá o nome dos brutos (`realizacao::caminho_bruto`).
pub fn ler_flop(t: &str) -> Result<[u8; 3], String> {
    if t.len() != 6 || !t.is_ascii() {
        return Err(format!("flop \"{t}\" inválido"));
    }
    let mut f = [carta(&t[0..2])?, carta(&t[2..4])?, carta(&t[4..6])?];
    f.sort_unstable_by(|a, b| b.cmp(a));
    if f[0] == f[1] || f[1] == f[2] {
        return Err(format!("flop \"{t}\" com carta repetida"));
    }
    if texto_flop(&f) != t {
        return Err(format!("flop \"{t}\" fora da ordem: escreva {}", texto_flop(&f)));
    }
    Ok(f)
}

/// Lê um conjunto no formato de `flops-N.json`. Recusa flop repetido (inclusive o mesmo a menos de
/// naipe), peso que não é positivo e pesos que não somam 22.100.
pub fn conjunto_do_json(texto: &str) -> Result<Vec<([u8; 3], f64)>, String> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Item {
        flop: String,
        peso: f64,
    }
    let itens: Vec<Item> = serde_json::from_str(texto).map_err(|e| e.to_string())?;
    let canon = |f: &[u8; 3]| {
        let mut c: Vec<[u8; 3]> = Vec::new();
        for p in perms() {
            c.push(desc(f.map(|x| 4 * (x / 4) + p[(x % 4) as usize])));
        }
        c.into_iter().min().unwrap()
    };
    let mut vistos = std::collections::BTreeSet::new();
    let mut out = Vec::with_capacity(itens.len());
    for it in itens {
        let f = ler_flop(&it.flop)?;
        if !(it.peso.is_finite() && it.peso > 0.0) {
            return Err(format!("{}: peso {} inválido", it.flop, it.peso));
        }
        if !vistos.insert(canon(&f)) {
            return Err(format!("{}: flop repetido (a menos de naipe)", it.flop));
        }
        out.push((f, it.peso));
    }
    let soma: f64 = out.iter().map(|x| x.1).sum();
    if (soma - f64::from(TOTAL_FLOPS)).abs() > 1e-6 {
        return Err(format!("os pesos somam {soma}, não {TOTAL_FLOPS}"));
    }
    Ok(out)
}

/// O conjunto de um arquivo `flops-N.json`.
pub fn ler_conjunto(caminho: &Path) -> Result<Vec<([u8; 3], f64)>, String> {
    let texto = std::fs::read_to_string(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    conjunto_do_json(&texto).map_err(|e| format!("{}: {e}", caminho.display()))
}

/// O conjunto da produção (`NOME_PRODUCAO`).
pub fn flops_producao() -> Vec<([u8; 3], f64)> {
    conjunto_do_json(JSON_PRODUCAO).unwrap_or_else(|e| panic!("{NOME_PRODUCAO}.json: {e}"))
}

/// Impressão de um conjunto (os flops na ordem e os pesos, bit a bit), 16 dígitos hex: entra no hash
/// da config do laço (`pontofixo::rodar`) e vai na solução, junto com o nome.
pub fn impressao_conjunto(flops: &[([u8; 3], f64)]) -> String {
    let texto: Vec<String> = flops.iter().map(|(f, w)| format!("{}:{:016x}", texto_flop(f), w.to_bits())).collect();
    format!("{:016x}", fnv1a64(texto.join(",").as_bytes()))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn eixo(f: &[u8; 3]) -> (u8, u8) {
        let t = textura(f);
        (t.0, t.1)
    }

    /// Contagem por posto, pesos, determinismo e cobertura de texturas contra o `subconjunto`.
    fn confere(n: usize, exigir_medias: bool) {
        let s = subconjunto_equilibrado(n);
        assert_eq!(s.len(), n);
        assert!((s.iter().map(|x| x.1).sum::<f64>() - f64::from(TOTAL_FLOPS)).abs() < 1e-9);
        assert!(s.iter().all(|x| (x.1 - f64::from(TOTAL_FLOPS) / n as f64).abs() < 1e-12));
        let fl: Vec<[u8; 3]> = s.iter().map(|x| x.0).collect();
        let mut distintos = fl.clone();
        distintos.sort_unstable();
        distintos.dedup();
        assert_eq!(distintos.len(), n, "flop repetido");
        // todo flop é o representante canônico
        let canon: std::collections::BTreeSet<[u8; 3]> = flops_canonicos().into_iter().map(|x| x.0).collect();
        assert!(fl.iter().all(|f| canon.contains(f)));
        // contagem por posto: diferença máxima de 1, exata quando n é múltiplo de 13
        let c = contagem_por_posto(&fl);
        let (min, max) = (*c.iter().min().unwrap(), *c.iter().max().unwrap());
        assert!(max - min <= 1, "{n} flops: contagem {c:?}");
        if n % 13 == 0 {
            assert!(c.iter().all(|&x| x as usize == 3 * n / 13), "{n} flops: contagem {c:?}");
        }
        // determinismo
        assert_eq!(s, subconjunto_equilibrado(n));
        // cobertura: bloco a bloco, os mesmos naipes e o mesmo par do subconjunto antigo
        let antigo = subconjunto(n);
        for (k, (novo, velho)) in s.iter().zip(&antigo).enumerate() {
            assert_eq!(eixo(&novo.0), eixo(&velho.0), "bloco {k}: {} contra {}", texto_flop(&novo.0), texto_flop(&velho.0));
        }
        // médias ponderadas de carta alta, carta do meio, carta baixa e conexão
        let media = |v: &[([u8; 3], f64)]| {
            let tot: f64 = v.iter().map(|x| x.1).sum();
            let mut m = [0f64; 4];
            for (f, w) in v {
                let t = textura(f);
                let x = [f64::from(f[0] / 4), f64::from(f[1] / 4), f64::from(f[2] / 4), f64::from(t.3)];
                for j in 0..4 {
                    m[j] += w * x[j] / tot;
                }
            }
            m
        };
        let pop: Vec<([u8; 3], f64)> = flops_canonicos().into_iter().map(|(f, w)| (f, f64::from(w))).collect();
        let (mp, ma, mn) = (media(&pop), media(&antigo), media(&s));
        println!("{n}: médias (alta, meio, baixa, conexão) todos {mp:.2?} antigo {ma:.2?} novo {mn:.2?}");
        // comparável: cada média a no máximo 3/4 de posto da de todos os flops (o antigo chega
        // a 0,83 na conexão com 15 flops). Só nos tamanhos suportados (múltiplos de 13): com 15
        // flops a carta do meio do novo fica a 0,80
        for j in (0..4).filter(|_| exigir_medias) {
            assert!((mn[j] - mp[j]).abs() <= 0.75, "{n} flops: média {j} {:.2} contra {:.2}", mn[j], mp[j]);
        }
        let v: Vec<String> = fl.iter().map(texto_flop).collect();
        println!("{n} flops: contagem {c:?}: {}", v.join(" "));
    }

    #[test]
    fn equilibrado_13() {
        confere(13, true);
    }

    #[test]
    fn equilibrado_26() {
        confere(26, true);
    }

    #[test]
    fn equilibrado_39() {
        confere(39, true);
    }

    /// Fora dos múltiplos de 13 a conta não fecha, mas a diferença continua de no máximo 1 (as
    /// médias de textura só são impressas).
    #[test]
    fn equilibrado_15_e_25() {
        confere(15, false);
        confere(25, false);
    }

    #[test]
    fn contagem_do_subconjunto_antigo() {
        // o defeito de 29/12/2026: nos 15 flops antigos o 4 aparece 6 vezes e o 8 e o 2, uma
        let fl: Vec<[u8; 3]> = subconjunto(15).iter().map(|x| x.0).collect();
        assert_eq!(contagem_por_posto(&fl), [1, 3, 6, 4, 4, 5, 1, 4, 2, 4, 3, 5, 3]);
    }
}
