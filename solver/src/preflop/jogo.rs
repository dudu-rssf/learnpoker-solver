//! O pré-flop como `JogoAbstrato`: a árvore de ações, as tabelas de equity e a realização.
//!
//! Folha de flop: divisão conservativa do R por par (ou trio) de mãos, ver `folhas.rs`. Cada par
//! (h, v) leva `ρ · pote` no total, dividido na proporção `R_h(h) e : R_v(v) (1 − e)`; assim a soma
//! dos jogadores fecha no pote menos o rake pós-flop com qualquer range, e um R medido contra
//! outros ranges não cria valor (com o R aplicado a cada lado sozinho, a rodada 1 do 6-max criava
//! 134 bb/100; diagnóstico de 26/12/2026).

use super::arvore::{Acao, Arvore, Filho, Tipo};
use super::cfr::{Estrategia, FilhoJ, JogoAbstrato, NoView, Trava};
use super::classes::N_CLASSES;
use super::equity::EquityHu;
use super::equity3::{idx, Equity3};
use super::folhas::{condicional, prior, rake_allin, Realizacao};
use rayon::prelude::*;

const N: usize = N_CLASSES;

pub struct JogoPreflop<'a> {
    pub arvore: &'a Arvore,
    pub realizacao: &'a Realizacao,
    nos: Vec<(usize, Vec<FilhoJ>, Option<usize>, f64)>,
    prior: Vec<f64>,
    q: Vec<f64>,
    /// `q · eq_hu`, linha a linha.
    qe: Vec<f64>,
    /// Pote a 3: `t3[h][v][w]` = trios de combos sem carta repetida / total de h (soma 1 em v, w),
    /// e `te3` = `t3` vezes a parte do pote de h. Vazios se a árvore não tem pote a 3.
    t3: Vec<f32>,
    te3: Vec<f32>,
    /// Divisão conservativa do flop a 3, um tensor por (família e papel do herói e dos dois
    /// adversários, na ordem da folha): `div3[k][(h * N + v) * N + w] = t3[h][v][w] · parte`, com
    /// `parte = R_h(h) e_h / (R_h(h) e_h + R_v(v) e_v + R_w(w) e_w)`. Calculado uma vez aqui: com a
    /// conta dentro da travessia, 40 iterações do 6-max levavam 35% a mais (medido em 26/12/2026).
    /// São 19 tensores de 19 MB no 6-max e 31 no 9-max.
    div3: Vec<Vec<f32>>,
    /// Por folha de flop a 3: o índice em `div3` de cada jogador, na ordem de `jogadores`.
    div3_folha: Vec<Vec<usize>>,
    /// Divisão conservativa do flop a 2, uma matriz por (família e papel do herói, família e
    /// papel do adversário): `div2[k][h * N + v] = q[h][v] · R_h(h) e / (R_h(h) e + R_v(v) (1 − e))`.
    div2: Vec<Vec<f64>>,
    /// Por folha de flop a 2: o índice em `div2` de cada jogador, na ordem de `jogadores`.
    div_folha: Vec<Vec<usize>>,
    /// Por folha: ρ (a fração do pote que os jogadores levam juntos depois do rake pós-flop); 1
    /// fora das folhas de flop. É a média do ρ das famílias dos jogadores da folha, a mesma para
    /// todos eles (senão a soma não fecharia).
    rho_folha: Vec<f64>,
    /// Experimento da lacuna de conservação: matrizes sem removal (linhas = prior).
    q_fold: Option<Vec<f64>>,
    q_fold_heroi: Option<Vec<f64>>,
    /// Bunching (card removal entre os adversários) ligado; `sem_bunching` desliga (medição).
    bunching: bool,
}

fn filho(f: Filho) -> FilhoJ {
    match f {
        Filho::No(i) => FilhoJ::No(i),
        Filho::Folha(k) => FilhoJ::Folha(k),
    }
}

impl<'a> JogoPreflop<'a> {
    /// `tres` só é preciso se a árvore tem folha a 3 (flop ou all-in).
    pub fn novo(
        arvore: &'a Arvore,
        hu: &EquityHu,
        tres: Option<&Equity3>,
        realizacao: &'a Realizacao,
    ) -> Result<Self, String> {
        let nos = arvore
            .nos
            .iter()
            .map(|no| {
                let fold = no.acoes.iter().position(|&a| a == Acao::Fold);
                (no.jogador, no.filhos.iter().map(|&f| filho(f)).collect(), fold, f64::from(no.investido[no.jogador]) / 10.0)
            })
            .collect();
        for f in &arvore.folhas {
            if let Tipo::Flop { realizacao: r, .. } = &f.tipo {
                for (fam, _) in r {
                    if !realizacao.por_familia.contains_key(fam) {
                        return Err(format!("realização sem a família {fam} (folha \"{}\")", f.linha));
                    }
                }
            }
        }
        for (fam, rs) in &realizacao.por_familia {
            for r in rs {
                if r.len() != N || r.iter().any(|x| !x.is_finite() || *x < 0.0) {
                    return Err(format!("realização da família {fam}: R tem de ter {N} valores finitos e não negativos"));
                }
            }
        }
        for (fam, &x) in &realizacao.rho {
            if !(0.0..=1.0).contains(&x) {
                return Err(format!("realização da família {fam}: ρ = {x} fora de [0, 1]"));
            }
        }
        let q = condicional(&hu.pares);
        let qe = (0..N * N).map(|k| q[k] * hu.eq_f64(k / N, k % N)).collect();
        // a divisão do flop: ρ por folha e uma matriz por par (família e papel) do flop a 2
        let mut chaves: Vec<(&str, usize, &str, usize)> = Vec::new();
        let mut chaves3: Vec<[(&str, usize); 3]> = Vec::new();
        let mut div_folha = vec![Vec::new(); arvore.folhas.len()];
        let mut div3_folha = vec![Vec::new(); arvore.folhas.len()];
        let mut rho_folha = vec![1.0; arvore.folhas.len()];
        for (k, f) in arvore.folhas.iter().enumerate() {
            if let Tipo::Flop { jogadores, realizacao: rf, .. } = &f.tipo {
                rho_folha[k] = rf.iter().map(|(fam, _)| realizacao.rho(fam)).sum::<f64>() / rf.len() as f64;
                if jogadores.len() == 2 {
                    for i in 0..2 {
                        let ((fh, ph), (fv, pv)) = (&rf[i], &rf[1 - i]);
                        let chave = (fh.as_str(), *ph, fv.as_str(), *pv);
                        let x = chaves.iter().position(|c| *c == chave).unwrap_or_else(|| {
                            chaves.push(chave);
                            chaves.len() - 1
                        });
                        div_folha[k].push(x);
                    }
                } else if jogadores.len() == 3 {
                    for i in 0..3 {
                        let o: Vec<usize> = (0..3).filter(|&x| x != i).collect();
                        let par = |x: usize| (rf[x].0.as_str(), rf[x].1);
                        let chave = [par(i), par(o[0]), par(o[1])];
                        let x = chaves3.iter().position(|c| *c == chave).unwrap_or_else(|| {
                            chaves3.push(chave);
                            chaves3.len() - 1
                        });
                        div3_folha[k].push(x);
                    }
                }
            }
        }
        let div2 = chaves
            .iter()
            .map(|&(fh, ph, fv, pv)| divisao2(&q, hu, &realizacao.por_familia[fh][ph], &realizacao.por_familia[fv][pv]))
            .collect();
        for f in &arvore.folhas {
            if let Tipo::AllIn { jogadores } | Tipo::Flop { jogadores, .. } = &f.tipo {
                if jogadores.len() > 3 {
                    return Err(format!("folha \"{}\" com {} jogadores: o motor vai até 3", f.linha, jogadores.len()));
                }
            }
        }
        let tem3 = arvore.folhas.iter().any(|f| match &f.tipo {
            Tipo::Flop { jogadores, .. } | Tipo::AllIn { jogadores } => jogadores.len() == 3,
            Tipo::Fold { .. } => false,
        });
        let (t3, te3) = if tem3 {
            let e3 = tres.ok_or("a árvore tem pote a 3 e falta a tabela de equity a 3")?;
            tabelas3(e3)
        } else {
            (Vec::new(), Vec::new())
        };
        let div3 = match (chaves3.is_empty(), tres) {
            (true, _) => Vec::new(),
            (false, Some(e3)) => chaves3
                .iter()
                .map(|ch| {
                    let r = |x: usize| realizacao.por_familia[ch[x].0][ch[x].1].as_slice();
                    divisao3(&t3, e3, r(0), r(1), r(2))
                })
                .collect(),
            (false, None) => return Err("a árvore tem pote a 3 e falta a tabela de equity a 3".into()),
        };
        Ok(JogoPreflop {
            arvore,
            realizacao,
            nos,
            prior: prior(),
            q,
            qe,
            t3,
            te3,
            div3,
            div3_folha,
            div2,
            div_folha,
            rho_folha,
            q_fold: None,
            q_fold_heroi: None,
            bunching: true,
        })
    }

    /// Sem card removal entre o herói e quem deu fold (`fold`) e, no valor do fold do próprio
    /// herói, contra os ativos (`heroi`).
    pub fn sem_removal(mut self, fold: bool, heroi: bool) -> Self {
        let linhas: Vec<f64> = (0..N).flat_map(|_| self.prior.iter().copied()).collect();
        self.q_fold = fold.then(|| linhas.clone());
        self.q_fold_heroi = heroi.then_some(linhas);
        self
    }

    /// Sem o bunching: o modelo de pares de antes (cada adversário independente dos outros dada
    /// a mão do herói). Para medir o efeito da correção.
    pub fn sem_bunching(mut self) -> Self {
        self.bunching = false;
        self
    }

    /// ρ da folha: a fração do pote que os jogadores levam juntos (1 fora do flop).
    pub fn rho_folha(&self, folha: usize) -> f64 {
        self.rho_folha[folha]
    }

    /// Pote a 3 contra os alcances `pj` e `pk`: `saida[h] = pote · S2(h) − inv · S1(h)`,
    /// com `S1 = Σ t3[h][v][w] pj(v) pk(w)` e `S2` o mesmo com `te` (`te3`, a equity a 3 sem R,
    /// no all-in; um tensor de `div3` no flop).
    fn pote3(&self, te: &[f32], pj: &[f64], pk: &[f64], pote: f64, inv: f64, saida: &mut [f64]) {
        let vs: Vec<usize> = (0..N).filter(|&v| pj[v] != 0.0).collect();
        let ws: Vec<usize> = (0..N).filter(|&w| pk[w] != 0.0).collect();
        saida.par_iter_mut().enumerate().for_each(|(h, s)| {
            let (mut s1, mut s2) = (0f64, 0f64);
            let base = h * N * N;
            for &v in &vs {
                let (mut a1, mut a2) = (0f64, 0f64);
                let lin = base + v * N;
                for &w in &ws {
                    a1 += f64::from(self.t3[lin + w]) * pk[w];
                    a2 += f64::from(te[lin + w]) * pk[w];
                }
                s1 += pj[v] * a1;
                s2 += pj[v] * a2;
            }
            *s = pote * s2 - inv * s1;
        });
    }
}

/// `x / (x + y)`, a parte do herói na divisão conservativa; com `x + y = 0` (nenhum dos dois
/// realiza nada) a equity pura `e`, para a soma dos dois continuar fechando.
#[inline]
fn parte2(x: f64, y: f64, e: f64) -> f64 {
    let s = x + y;
    if s > 0.0 {
        x / s
    } else {
        e
    }
}

/// O tensor da divisão conservativa do flop a 3 para o herói com R `rh` contra os adversários com
/// `rv` e `rw` (na ordem da folha): `t3[h][v][w] · R_h(h) e_h / (R_h(h) e_h + R_v(v) e_v + R_w(w) e_w)`,
/// com as partes `[e_h, e_v, e_w]` de `eq[idx(h, v, w)]` (a equity a 3 pura se o denominador é
/// zero). Os três jogadores dividem o mesmo denominador: as partes de cada trio somam 1.
fn divisao3(t3: &[f32], e3: &Equity3, rh: &[f64], rv: &[f64], rw: &[f64]) -> Vec<f32> {
    let mut m = vec![0f32; N * N * N];
    m.par_chunks_mut(N * N).enumerate().for_each(|(h, bloco)| {
        for v in 0..N {
            for w in 0..N {
                let i = idx(h, v, w);
                let e = &e3.eq[i];
                let eh = f64::from(e[0]);
                let x = rh[h] * eh;
                let tot = x + rv[v] * f64::from(e[1]) + rw[w] * f64::from(e[2]);
                let parte = if tot > 0.0 { x / tot } else { eh };
                bloco[v * N + w] = (f64::from(t3[i]) * parte) as f32;
            }
        }
    });
    m
}

/// A matriz da divisão conservativa do flop a 2 para o herói com R `rh` contra o adversário com
/// R `rv`: `m[h * N + v] = q[h][v] · parte2(R_h(h) e, R_v(v) (1 − e), e)`, `e` a equity de h contra v.
/// A do adversário (`rv` contra `rh`) dá `q[v][h] · (1 − parte)` no mesmo par: as duas partes somam 1.
fn divisao2(q: &[f64], hu: &EquityHu, rh: &[f64], rv: &[f64]) -> Vec<f64> {
    let mut m = vec![0.0; N * N];
    m.par_chunks_mut(N).enumerate().for_each(|(h, linha)| {
        for (v, x) in linha.iter_mut().enumerate() {
            let e = hu.eq_f64(h, v);
            *x = q[h * N + v] * parte2(rh[h] * e, rv[v] * (1.0 - e), e);
        }
    });
    m
}

fn tabelas3(e3: &Equity3) -> (Vec<f32>, Vec<f32>) {
    let mut t3 = vec![0f32; N * N * N];
    let mut te3 = vec![0f32; N * N * N];
    t3.par_chunks_mut(N * N).zip(te3.par_chunks_mut(N * N)).enumerate().for_each(|(h, (t, te))| {
        let total: f64 = (0..N * N).map(|k| f64::from(e3.trios[h * N * N + k])).sum();
        for v in 0..N {
            for w in 0..N {
                let i = idx(h, v, w);
                let p = f64::from(e3.trios[i]) / total;
                t[v * N + w] = p as f32;
                te[v * N + w] = (p * f64::from(e3.eq[i][0])) as f32;
            }
        }
    });
    (t3, te3)
}

/// `Σ_v m[h][v] π(v)` para cada h.
fn mv(m: &[f64], pi: &[f64]) -> Vec<f64> {
    (0..N).map(|h| m[h * N..(h + 1) * N].iter().zip(pi).map(|(a, b)| a * b).sum()).collect()
}

impl JogoAbstrato for JogoPreflop<'_> {
    fn n_jogadores(&self) -> usize {
        self.arvore.n_jogadores()
    }
    fn n_maos(&self) -> usize {
        N
    }
    fn n_nos(&self) -> usize {
        self.nos.len()
    }
    fn raiz(&self) -> FilhoJ {
        FilhoJ::No(0)
    }
    fn no(&self, i: usize) -> NoView<'_> {
        let (j, f, fold, inv) = &self.nos[i];
        NoView { jogador: *j, filhos: f, fold: *fold, investido: *inv }
    }
    fn prior(&self, _: usize) -> &[f64] {
        &self.prior
    }
    fn condicional(&self) -> &[f64] {
        &self.q
    }
    fn condicional_fold(&self) -> &[f64] {
        self.q_fold.as_deref().unwrap_or(&self.q)
    }
    fn condicional_fold_heroi(&self) -> &[f64] {
        self.q_fold_heroi.as_deref().unwrap_or(&self.q)
    }
    fn bunching(&self) -> bool {
        self.bunching
    }

    fn valor_folha(&self, folha: usize, jogador: usize, alc: &[Vec<f64>], saida: &mut [f64]) {
        let f = &self.arvore.folhas[folha];
        let pote = f64::from(f.pote) / 10.0;
        let inv = f64::from(f.investido[jogador]) / 10.0;
        match &f.tipo {
            Tipo::Fold { vencedor } => {
                debug_assert_eq!(*vencedor, jogador);
                saida.iter_mut().for_each(|s| *s = pote - inv);
            }
            Tipo::AllIn { jogadores } => {
                let liquido = pote - rake_allin(&self.arvore.config, f.pote) / 10.0;
                let outros: Vec<usize> = jogadores.iter().copied().filter(|&p| p != jogador).collect();
                if outros.len() == 1 {
                    let a = mv(&self.qe, &alc[outros[0]]);
                    let b = mv(&self.q, &alc[outros[0]]);
                    for h in 0..N {
                        saida[h] = liquido * a[h] - inv * b[h];
                    }
                } else {
                    // a 3, cada um leva a equity a 3 do pote líquido (sem R: vai ao showdown)
                    self.pote3(&self.te3, &alc[outros[0]], &alc[outros[1]], liquido, inv, saida);
                }
            }
            Tipo::Flop { jogadores, .. } => {
                // o pote depois do rake pós-flop, dividido pelo R de cada par (ou trio) de mãos
                let liquido = pote * self.rho_folha[folha];
                let k = jogadores.iter().position(|&p| p == jogador).unwrap();
                let outros: Vec<usize> = (0..jogadores.len()).filter(|&i| i != k).collect();
                if outros.len() == 1 {
                    let o = jogadores[outros[0]];
                    let a = mv(&self.div2[self.div_folha[folha][k]], &alc[o]);
                    let b = mv(&self.q, &alc[o]);
                    for h in 0..N {
                        saida[h] = liquido * a[h] - inv * b[h];
                    }
                } else {
                    let (j1, j2) = (jogadores[outros[0]], jogadores[outros[1]]);
                    let te = &self.div3[self.div3_folha[folha][k]];
                    self.pote3(te, &alc[j1], &alc[j2], liquido, inv, saida);
                }
            }
        }
    }
}

/// Estratégia uniforme em todos os nós (útil em teste).
pub fn uniforme(a: &Arvore) -> Estrategia {
    Estrategia {
        por_no: a.nos.iter().map(|no| vec![1.0 / no.acoes.len() as f32; no.acoes.len() * N]).collect(),
    }
}

/// Probabilidade de cada folha com a estratégia `e`, vista do jogador 0 (no heads-up é exata):
/// `Σ_h prior(h) π_0(h) Π_j (q · π_j)(h)`.
pub fn prob_folhas(j: &JogoPreflop, e: &Estrategia) -> Vec<f64> {
    let a = j.arvore;
    let nj = a.n_jogadores();
    let mut out = vec![0.0; a.folhas.len()];
    fn rec(j: &JogoPreflop, e: &Estrategia, f: Filho, alc: &mut Vec<Vec<f64>>, out: &mut [f64]) {
        match f {
            Filho::Folha(k) => {
                let mut g = j.prior.clone();
                for h in 0..N {
                    g[h] *= alc[0][h];
                }
                for (p, pi) in alc.iter().enumerate().skip(1) {
                    let qp = mv(&j.q, pi);
                    for h in 0..N {
                        g[h] *= qp[h];
                    }
                    let _ = p;
                }
                out[k] = g.iter().sum();
            }
            Filho::No(i) => {
                let no = &j.arvore.nos[i];
                let p = no.jogador;
                for (a, &fi) in no.filhos.iter().enumerate() {
                    let antes = alc[p].clone();
                    for h in 0..N {
                        alc[p][h] *= f64::from(e.por_no[i][a * N + h]);
                    }
                    rec(j, e, fi, alc, out);
                    alc[p] = antes;
                }
            }
        }
    }
    let mut alc = vec![vec![1.0; N]; nj];
    rec(j, e, Filho::No(0), &mut alc, &mut out);
    out
}

/// Peso de cada classe num range do postflop-solver (a média dos combos).
pub fn pesos_do_range(texto: &str) -> Result<Vec<f64>, String> {
    let r: postflop_solver::Range = texto.parse()?;
    Ok((0..N)
        .map(|h| {
            let c = super::classes::combos(h);
            c.iter().map(|&(a, b)| f64::from(r.get_weight_by_cards(a, b))).sum::<f64>() / c.len() as f64
        })
        .collect())
}

/// Os nós em que o limper do isolamento enfrenta o raise de isolamento direto (só o limp dele
/// e um raise na linha).
pub fn nos_contra_iso(a: &Arvore) -> Vec<usize> {
    let Some(l) = &a.config.limper else { return Vec::new() };
    let Some(p) = a.posicao(&l.posicao) else { return Vec::new() };
    (0..a.nos.len())
        .filter(|&i| {
            let no = &a.nos[i];
            let t: Vec<&str> = no.linha.split(", ").collect();
            no.jogador == p && t.len() == 2 && t[0] == format!("{} limp 1.0", l.posicao) && t[1].contains(" raise ")
        })
        .collect()
}

/// As travas da config para o motor: as escritas em `travas` e as do perfil do limper:
/// no primeiro a entrar, limp com o peso do range e fold no resto; contra o isolamento, call.
pub fn travas(a: &Arvore) -> Result<Vec<Trava>, String> {
    let mut out = Vec::new();
    for t in &a.config.travas {
        let id = format!("{}:{}", a.config.formato, t.no);
        let i = super::arvore::achar_id(a, &id)?;
        let rot = a.rotulos(i);
        let mut e = vec![0f32; rot.len() * N];
        for (r, v) in &t.estrategia {
            let k = rot.iter().position(|x| x == r).ok_or_else(|| format!("trava {}: o nó não tem \"{r}\" (tem {rot:?})", t.no))?;
            if v.len() != N {
                return Err(format!("trava {}: \"{r}\" tem {} valores, não 169", t.no, v.len()));
            }
            for h in 0..N {
                e[k * N + h] = v[h] as f32;
            }
        }
        for h in 0..N {
            let s: f32 = (0..rot.len()).map(|k| e[k * N + h]).sum();
            if (s - 1.0).abs() > 1e-4 {
                return Err(format!("trava {}: a classe {} soma {s}", t.no, super::classes::CLASSES[h]));
            }
        }
        out.push(Trava { no: i, estrategia: e });
    }
    if let Some(l) = &a.config.limper {
        let w = pesos_do_range(&l.range).map_err(|e| format!("limper: range inválido: {e}"))?;
        let i = super::arvore::achar_no(a, "", &l.posicao)?;
        let acoes = &a.nos[i].acoes;
        let (kf, kl) = (
            acoes.iter().position(|&x| x == Acao::Fold).unwrap(),
            acoes.iter().position(|&x| x == Acao::Limp).ok_or("limper sem limp no primeiro a entrar")?,
        );
        let mut e = vec![0f32; acoes.len() * N];
        for h in 0..N {
            e[kl * N + h] = w[h] as f32;
            e[kf * N + h] = 1.0 - w[h] as f32;
        }
        out.push(Trava { no: i, estrategia: e });
        for j in nos_contra_iso(a) {
            let acoes = &a.nos[j].acoes;
            let kc = acoes.iter().position(|&x| x == Acao::Call).ok_or("limper sem call contra o isolamento")?;
            let mut e = vec![0f32; acoes.len() * N];
            for h in 0..N {
                e[kc * N + h] = 1.0;
            }
            out.push(Trava { no: j, estrategia: e });
        }
    }
    if let Some(cc) = &a.config.coldcaller {
        out.push(trava_coldcaller(a, cc)?);
    }
    Ok(out)
}

/// O nó em que o cold caller declarado enfrenta o open (`<abre> raise <open>`, os outros em fold).
pub fn no_coldcaller(a: &Arvore) -> Result<usize, String> {
    let cc = a.config.coldcaller.as_ref().ok_or("a config não tem coldcaller")?;
    let ia = a.posicao(&cc.abre).ok_or_else(|| format!("coldcaller: posição {} não existe", cc.abre))?;
    let ic = a.posicao(&cc.posicao).ok_or_else(|| format!("coldcaller: posição {} não existe", cc.posicao))?;
    if ic <= ia || ic + 1 >= a.config.posicoes.len() {
        return Err("coldcaller: quem paga fala depois de quem abre e não é o BB".into());
    }
    let raiz = super::arvore::achar_no(a, "", &cc.abre)?;
    let open = a.nos[raiz].acoes.iter().copied().find(|x| matches!(x, Acao::Raise(_))).ok_or("coldcaller: quem abre não tem raise")?;
    super::arvore::achar_no(a, &format!("{} {}", cc.abre, a.rotulo(open)), &cc.posicao)
}

/// A trava do cold caller (o mesmo mecanismo do limper): call com o peso do range, fold no
/// resto, nenhum 3-bet.
fn trava_coldcaller(a: &Arvore, cc: &super::arvore::ColdCallerConfig) -> Result<Trava, String> {
    let w = pesos_do_range(&cc.range).map_err(|e| format!("coldcaller: range inválido: {e}"))?;
    let i = no_coldcaller(a)?;
    let acoes = &a.nos[i].acoes;
    let kf = acoes.iter().position(|&x| x == Acao::Fold).ok_or("coldcaller sem fold")?;
    let kc = acoes.iter().position(|&x| x == Acao::Call).ok_or("coldcaller sem call")?;
    let mut e = vec![0f32; acoes.len() * N];
    for h in 0..N {
        e[kc * N + h] = w[h] as f32;
        e[kf * N + h] = 1.0 - w[h] as f32;
    }
    Ok(Trava { no: i, estrategia: e })
}
