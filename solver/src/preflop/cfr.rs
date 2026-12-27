//! Discounted CFR (Brown e Sandholm, AAAI 2019; α = 1,5, β = 0, γ = 2) de vários jogadores,
//! com a árvore inteira em cada iteração e atualizações alternadas, vetorizado nas mãos.
//!
//! Modelo de cartas: a mão de cada adversário, dada a do herói `h`, segue `q(v | h)` (a matriz
//! `condicional`), independente entre adversários (o card removal herói contra cada um, aos
//! pares). O valor contrafactual de `h` numa folha é `prior(h) · F(h) · valor_folha(h)`, em que
//! `F(h) = Π (q · π_j)(h)` sobre quem deu fold (o motor carrega esse fator pela árvore) e
//! `valor_folha` faz a conta sobre os adversários que seguem na mão. Com dois jogadores o
//! modelo é exato.
//!
//! Bunching (`JogoAbstrato::bunching`; o card removal entre os adversários), pela superposição
//! aos pares: na vista do herói, o alcance de cada adversário que segue na mão é multiplicado por
//! `Π_k (q · π_k)(v) / f̄_k` sobre quem deu fold (`f̄_k = prior · π_k`), e o valor da folha ganha o
//! fator escalar `Π c_kl` sobre os pares de quem deu fold, `c_kl = π_kᵀ P2 π_l / (f̄_k f̄_l)` com
//! `P2[k][l] = prior(k) q[k][l]` (a conjunta de duas mãos). O fold do herói (e a norma do EV por
//! ação) ganha o produto de `c` sobre todos os pares dos outros. Sem quem deu fold, ou com dois
//! jogadores, nada muda. A investigação e o protótipo estão em `preflop/investigacao/lacuna/`.
//!
//! Com mais de dois jogadores o CFR não garante Nash: o relatório traz o ganho exato de
//! melhor resposta de cada jogador no jogo abstrato.

use rayon::prelude::*;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilhoJ {
    No(usize),
    Folha(usize),
}

pub struct NoView<'a> {
    pub jogador: usize,
    pub filhos: &'a [FilhoJ],
    /// A ação de fold, se houver: quem dá fold sai da mão e perde o que pôs.
    pub fold: Option<usize>,
    /// O que o jogador da vez já pôs no pote: o fold vale menos isto.
    pub investido: f64,
}

pub trait JogoAbstrato: Sync {
    fn n_jogadores(&self) -> usize;
    fn n_maos(&self) -> usize;
    fn n_nos(&self) -> usize;
    fn raiz(&self) -> FilhoJ;
    fn no(&self, i: usize) -> NoView<'_>;
    /// Probabilidade de cada mão (a mesma marginal para todos os jogadores).
    fn prior(&self, jogador: usize) -> &[f64];
    /// `q[h * n + v]`: probabilidade da mão `v` de um adversário dada a mão `h` do herói.
    fn condicional(&self) -> &[f64];
    /// A matriz do fator dos que deram fold, `F(h) = Π (q_fold · π_j)(h)` (padrão: `condicional`).
    fn condicional_fold(&self) -> &[f64] {
        self.condicional()
    }
    /// A matriz dos adversários ativos no valor do fold do próprio herói (padrão: `condicional`).
    fn condicional_fold_heroi(&self) -> &[f64] {
        self.condicional()
    }
    /// Liga o bunching (ver o início do arquivo). Pede `prior(h) q[h][v]` simétrico (a conjunta
    /// de duas mãos), como no baralho; padrão: desligado.
    fn bunching(&self) -> bool {
        false
    }
    /// `saida[h]`: o valor esperado do `jogador` com a mão `h` na folha, sobre as mãos dos
    /// adversários que seguem na mão (cada uma por `q(· | h)` vezes o alcance dela), sem
    /// `prior(h)` nem o fator dos que deram fold. `alcances[j][v]`: produto das estratégias do
    /// jogador `j` no caminho (o do herói não entra na conta).
    fn valor_folha(&self, folha: usize, jogador: usize, alcances: &[Vec<f64>], saida: &mut [f64]);
}

/// Estratégia por nó: `por_no[no][acao * n_maos + mao]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Estrategia {
    pub por_no: Vec<Vec<f32>>,
}

/// Nó travado: não atualiza e usa esta estratégia (`acao * n_maos + mao`).
#[derive(Debug, Clone)]
pub struct Trava {
    pub no: usize,
    pub estrategia: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct Relatorio {
    pub iteracoes: u32,
    /// Ganho de melhor resposta de cada jogador, em bb/100 (unidades do jogo × 100).
    pub ganho_br_por_jogador_bb100: Vec<f64>,
    pub soma_bb100: f64,
    pub segundos: f64,
}

#[derive(Clone, Copy)]
enum Modo<'a> {
    Treino { t: u32 },
    Fixa(&'a Estrategia),
    MelhorResposta(&'a Estrategia),
}

/// Valores contrafactuais de um nó capturados numa travessia.
struct Captura {
    cfv: Vec<Vec<f64>>,
    norma: Vec<f64>,
}

/// Quem deu fold no caminho (fora o herói), para o bunching.
#[derive(Clone)]
struct Mortos {
    /// (alcance π, q · π, f̄ = prior · π) de cada um.
    lista: Vec<(Vec<f64>, Vec<f64>, f64)>,
    /// `Π (q · π_k)(v) / f̄_k`: multiplica o alcance de quem segue na mão.
    g: Vec<f64>,
    /// `Π c_kl` sobre os pares de quem deu fold.
    c: f64,
}

/// `c_xy = π_xᵀ P2 π_y / (f̄_x f̄_y)`, com `qpy = q · π_y` e `P2[k][l] = prior(k) q[k][l]`.
fn par(prior: &[f64], px: &[f64], qpy: &[f64], fx: f64, fy: f64) -> f64 {
    let s: f64 = (0..prior.len()).map(|k| px[k] * prior[k] * qpy[k]).sum();
    s / (fx * fy)
}

fn todo_um(v: &[f64]) -> bool {
    v.iter().all(|&x| x == 1.0)
}

/// Até esta profundidade os filhos de um nó são percorridos em paralelo.
const PROF_PARALELA: usize = 3;

struct Motor<'a, J: JogoAbstrato> {
    j: &'a J,
    n: usize,
    regrets: Vec<Mutex<Vec<f64>>>,
    soma: Vec<Mutex<Vec<f64>>>,
    travas: Vec<Option<Vec<f64>>>,
    alvo: Option<usize>,
    captura: Mutex<Option<Captura>>,
}

/// `(q · π)(h) = Σ_v q[h][v] π[v]`.
pub fn produto_condicional(q: &[f64], pi: &[f64], n: usize) -> Vec<f64> {
    (0..n).map(|h| q[h * n..(h + 1) * n].iter().zip(pi).map(|(a, b)| a * b).sum()).collect()
}

fn regret_matching(r: &[f64], n_acoes: usize, n: usize) -> Vec<f64> {
    let mut s = vec![0f64; n_acoes * n];
    for h in 0..n {
        let soma: f64 = (0..n_acoes).map(|a| r[a * n + h].max(0.0)).sum();
        for a in 0..n_acoes {
            s[a * n + h] = if soma > 0.0 { r[a * n + h].max(0.0) / soma } else { 1.0 / n_acoes as f64 };
        }
    }
    s
}

impl<'a, J: JogoAbstrato> Motor<'a, J> {
    fn novo(j: &'a J, travas: &[Trava]) -> Self {
        let n = j.n_maos();
        let mut regrets = Vec::with_capacity(j.n_nos());
        let mut soma = Vec::with_capacity(j.n_nos());
        let mut tv = vec![None; j.n_nos()];
        for i in 0..j.n_nos() {
            let k = j.no(i).filhos.len() * n;
            regrets.push(Mutex::new(vec![0.0; k]));
            soma.push(Mutex::new(vec![0.0; k]));
        }
        for t in travas {
            tv[t.no] = Some(t.estrategia.iter().map(|&x| f64::from(x)).collect());
        }
        Motor { j, n, regrets, soma, travas: tv, alvo: None, captura: Mutex::new(None) }
    }

    fn estrategia_no(&self, i: usize, n_acoes: usize, modo: Modo) -> Vec<f64> {
        if let Some(t) = &self.travas[i] {
            return t.clone();
        }
        match modo {
            Modo::Treino { .. } => regret_matching(&self.regrets[i].lock().unwrap(), n_acoes, self.n),
            Modo::Fixa(e) | Modo::MelhorResposta(e) => e.por_no[i].iter().map(|&x| f64::from(x)).collect(),
        }
    }

    /// Fator escalar do bunching no fold do herói e na norma: `Π c` sobre todos os pares dos
    /// outros (quem deu fold e quem segue na mão).
    fn c_outros(&self, heroi: usize, alc: &[Vec<f64>], ativos: &[bool], mortos: &Mortos) -> f64 {
        if !self.j.bunching() {
            return 1.0;
        }
        let prior = self.j.prior(heroi);
        let vivos: Vec<(&[f64], Vec<f64>, f64)> = alc
            .iter()
            .enumerate()
            .filter(|&(o, a)| o != heroi && ativos[o] && !todo_um(a))
            .map(|(_, a)| {
                let f: f64 = prior.iter().zip(a).map(|(p, x)| p * x).sum();
                (a.as_slice(), produto_condicional(self.j.condicional(), a, self.n), f)
            })
            .collect();
        let mut c = mortos.c;
        for (i, (px, qpx, fx)) in vivos.iter().enumerate() {
            for (ps, _, fs) in &mortos.lista {
                c *= par(prior, ps, qpx, *fs, *fx);
            }
            for (_, qpy, fy) in &vivos[i + 1..] {
                c *= par(prior, px, qpy, *fx, *fy);
            }
        }
        c
    }

    /// Fator dos adversários que seguem na mão: Π (q · π_j)(h) sobre j ativo, j != herói.
    fn fator_ativos(&self, heroi: usize, alc: &[Vec<f64>], ativos: &[bool]) -> Vec<f64> {
        self.fator_ativos_com(self.j.condicional(), heroi, alc, ativos)
    }

    fn fator_ativos_com(&self, q: &[f64], heroi: usize, alc: &[Vec<f64>], ativos: &[bool]) -> Vec<f64> {
        let mut g = vec![1.0; self.n];
        for (jg, a) in alc.iter().enumerate() {
            if jg != heroi && ativos[jg] {
                let qp = produto_condicional(q, a, self.n);
                for h in 0..self.n {
                    g[h] *= qp[h];
                }
            }
        }
        g
    }

    #[allow(clippy::too_many_arguments)]
    fn percorrer(
        &self,
        f: FilhoJ,
        heroi: usize,
        alc: &[Vec<f64>],
        fator: &[f64],
        ativos: &[bool],
        mortos: &Mortos,
        modo: Modo,
        prof: usize,
    ) -> Vec<f64> {
        let n = self.n;
        let prior = self.j.prior(heroi);
        let i = match f {
            FilhoJ::Folha(k) => {
                let mut out = vec![0.0; n];
                let mut c = 1.0;
                if mortos.lista.is_empty() {
                    self.j.valor_folha(k, heroi, alc, &mut out);
                } else {
                    let mut alc2 = alc.to_vec();
                    for (o, a) in alc2.iter_mut().enumerate() {
                        if o != heroi && ativos[o] {
                            a.iter_mut().zip(&mortos.g).for_each(|(x, g)| *x *= g);
                        }
                    }
                    self.j.valor_folha(k, heroi, &alc2, &mut out);
                    c = mortos.c;
                }
                for h in 0..n {
                    out[h] *= prior[h] * fator[h] * c;
                }
                return out;
            }
            FilhoJ::No(i) => i,
        };
        let v = self.j.no(i);
        let na = v.filhos.len();
        let sigma = self.estrategia_no(i, na, modo);
        let p = v.jogador;

        if p == heroi {
            let filho = |a: usize| -> Vec<f64> {
                if Some(a) == v.fold {
                    let g = self.fator_ativos_com(self.j.condicional_fold_heroi(), heroi, alc, ativos);
                    let c = self.c_outros(heroi, alc, ativos, mortos);
                    (0..n).map(|h| -v.investido * prior[h] * fator[h] * g[h] * c).collect()
                } else {
                    self.percorrer(v.filhos[a], heroi, alc, fator, ativos, mortos, modo, prof + 1)
                }
            };
            let cfv: Vec<Vec<f64>> = if prof < PROF_PARALELA {
                (0..na).into_par_iter().map(filho).collect()
            } else {
                (0..na).map(filho).collect()
            };
            let travado = self.travas[i].is_some();
            let mut valor = vec![0.0; n];
            for h in 0..n {
                valor[h] = match modo {
                    Modo::MelhorResposta(_) if !travado => {
                        (0..na).map(|a| cfv[a][h]).fold(f64::NEG_INFINITY, f64::max)
                    }
                    _ => (0..na).map(|a| sigma[a * n + h] * cfv[a][h]).sum(),
                };
            }
            if let Modo::Treino { t } = modo {
                if !travado {
                    let ta = f64::from(t - 1).powf(1.5);
                    let alpha = ta / (ta + 1.0);
                    let beta = 0.5;
                    let gamma = (f64::from(t - 1) / f64::from(t)).powi(2);
                    let mut r = self.regrets[i].lock().unwrap();
                    let mut s = self.soma[i].lock().unwrap();
                    let pi = &alc[heroi];
                    for a in 0..na {
                        for h in 0..n {
                            let k = a * n + h;
                            let d = if r[k] >= 0.0 { alpha } else { beta };
                            r[k] = r[k] * d + cfv[a][h] - valor[h];
                            s[k] = s[k] * gamma + pi[h] * sigma[k];
                        }
                    }
                }
            }
            if self.alvo == Some(i) {
                let g = self.fator_ativos(heroi, alc, ativos);
                let c = self.c_outros(heroi, alc, ativos, mortos);
                let norma = (0..n).map(|h| prior[h] * fator[h] * g[h] * c).collect();
                *self.captura.lock().unwrap() = Some(Captura { cfv, norma });
            }
            valor
        } else {
            let filho = |a: usize| -> Option<Vec<f64>> {
                let mut novo = alc.to_vec();
                let mut algum = false;
                for h in 0..n {
                    novo[p][h] *= sigma[a * n + h];
                    algum |= novo[p][h] != 0.0;
                }
                // Ação fora do caminho (o range inteiro de `p` com probabilidade 0 nela): o valor
                // dela para o herói é zero, mas, sem alcance, os nós do herói lá embaixo param de
                // aprender e a estratégia deles congela. Uma ameaça do começo do treino (no 6-max,
                // o 3-bet de 87% do CO e o cold 4-bet de 96% do BTN contra o open do HJ, que só
                // tem fold contra o cold 4-bet) fica para sempre e a ação nunca volta (o HJ com 0%
                // de open na rodada 2, 26/12/2026). No treino, a subárvore é percorrida como se `p`
                // jogasse a ação com tudo o que chega ao nó, e o valor é descartado: os nós acima
                // não mudam, e os de baixo aprendem a responder a ela.
                // Nó travado (cenário contra perfil declarado): a ação zerada nunca é jogada, nem
                // na melhor resposta, e treinar a subárvore só gasta tempo (iso-HJ 3x mais lento).
                let fora = !algum;
                if fora {
                    if !matches!(modo, Modo::Treino { .. }) || self.travas[i].is_some() || alc[p].iter().all(|&x| x == 0.0) {
                        return None;
                    }
                    novo[p].clone_from(&alc[p]);
                }
                let valor = if Some(a) == v.fold {
                    let qp = produto_condicional(self.j.condicional_fold(), &novo[p], n);
                    let fator2: Vec<f64> = (0..n).map(|h| fator[h] * qp[h]).collect();
                    let mut ativos2 = ativos.to_vec();
                    ativos2[p] = false;
                    let mortos2;
                    let m = if self.j.bunching() {
                        let q = self.j.condicional();
                        let qb = if std::ptr::eq(q.as_ptr(), self.j.condicional_fold().as_ptr()) {
                            qp
                        } else {
                            produto_condicional(q, &novo[p], n)
                        };
                        let fb: f64 = prior.iter().zip(&novo[p]).map(|(x, y)| x * y).sum();
                        let mut m2 = mortos.clone();
                        for (ps, _, fs) in &mortos.lista {
                            m2.c *= par(prior, ps, &qb, *fs, fb);
                        }
                        m2.g.iter_mut().zip(&qb).for_each(|(g, x)| *g *= x / fb);
                        m2.lista.push((novo[p].clone(), qb, fb));
                        mortos2 = m2;
                        &mortos2
                    } else {
                        mortos
                    };
                    self.percorrer(v.filhos[a], heroi, &novo, &fator2, &ativos2, m, modo, prof + 1)
                } else {
                    self.percorrer(v.filhos[a], heroi, &novo, fator, ativos, mortos, modo, prof + 1)
                };
                (!fora).then_some(valor)
            };
            let partes: Vec<Option<Vec<f64>>> = if prof < PROF_PARALELA {
                (0..na).into_par_iter().map(filho).collect()
            } else {
                (0..na).map(filho).collect()
            };
            let mut valor = vec![0.0; n];
            for parte in partes.into_iter().flatten() {
                for h in 0..n {
                    valor[h] += parte[h];
                }
            }
            valor
        }
    }

    fn raiz(&self, heroi: usize, modo: Modo) -> Vec<f64> {
        let nj = self.j.n_jogadores();
        let alc = vec![vec![1.0; self.n]; nj];
        let fator = vec![1.0; self.n];
        let ativos = vec![true; nj];
        let mortos = Mortos { lista: Vec::new(), g: vec![1.0; self.n], c: 1.0 };
        self.percorrer(self.j.raiz(), heroi, &alc, &fator, &ativos, &mortos, modo, 0)
    }

    fn media(&self) -> Estrategia {
        let n = self.n;
        let por_no = (0..self.j.n_nos())
            .map(|i| {
                if let Some(t) = &self.travas[i] {
                    return t.iter().map(|&x| x as f32).collect();
                }
                let s = self.soma[i].lock().unwrap();
                let na = s.len() / n;
                let mut e = vec![0f32; s.len()];
                for h in 0..n {
                    let tot: f64 = (0..na).map(|a| s[a * n + h]).sum();
                    for a in 0..na {
                        e[a * n + h] = if tot > 0.0 { (s[a * n + h] / tot) as f32 } else { 1.0 / na as f32 };
                    }
                }
                e
            })
            .collect();
        Estrategia { por_no }
    }
}

/// Ganho de melhor resposta do `jogador` contra a estratégia `e` dos outros, nas unidades do jogo.
pub fn melhor_resposta<J: JogoAbstrato>(j: &J, e: &Estrategia, jogador: usize) -> f64 {
    melhor_resposta_com(j, e, jogador, &[])
}

/// Como `melhor_resposta`, com nós travados (o jogador travado usa a trava nesses nós).
pub fn melhor_resposta_com<J: JogoAbstrato>(j: &J, e: &Estrategia, jogador: usize, travas: &[Trava]) -> f64 {
    let m = Motor::novo(j, travas);
    let br: f64 = m.raiz(jogador, Modo::MelhorResposta(e)).iter().sum();
    let atual: f64 = m.raiz(jogador, Modo::Fixa(e)).iter().sum();
    br - atual
}

/// Valor esperado de cada jogador na raiz com a estratégia `e`, nas unidades do jogo.
pub fn valores<J: JogoAbstrato>(j: &J, e: &Estrategia) -> Vec<f64> {
    let m = Motor::novo(j, &[]);
    (0..j.n_jogadores()).map(|i| m.raiz(i, Modo::Fixa(e)).iter().sum()).collect()
}

/// EV de cada ação do nó para cada mão do jogador da vez, dado que ele está no nó com a mão,
/// em relação ao fold do mesmo nó (fold vale 0). `[acao][mao]`; NaN quando a mão não chega ao
/// nó por causa das ações dos outros.
pub fn ev_por_acao<J: JogoAbstrato>(j: &J, e: &Estrategia, no: usize) -> Vec<Vec<f64>> {
    let mut m = Motor::novo(j, &[]);
    m.alvo = Some(no);
    let v = j.no(no);
    m.raiz(v.jogador, Modo::Fixa(e));
    let Some(c) = m.captura.into_inner().unwrap() else {
        return vec![vec![f64::NAN; j.n_maos()]; v.filhos.len()];
    };
    c.cfv
        .iter()
        .map(|cfv| {
            cfv.iter()
                .zip(&c.norma)
                .map(|(x, nm)| if *nm > 1e-300 { x / nm + v.investido } else { f64::NAN })
                .collect()
        })
        .collect()
}

/// Ganho de melhor resposta de cada jogador (nas unidades do jogo).
fn ganhos<J: JogoAbstrato>(m: &Motor<J>, e: &Estrategia) -> Vec<f64> {
    (0..m.j.n_jogadores())
        .map(|i| {
            let br: f64 = m.raiz(i, Modo::MelhorResposta(e)).iter().sum();
            let atual: f64 = m.raiz(i, Modo::Fixa(e)).iter().sum();
            br - atual
        })
        .collect()
}

/// Resolve até `max_iter` iterações ou até a soma dos ganhos de melhor resposta ficar em
/// `alvo_bb100` ou menos (conferida a cada `max(1, min(100, max_iter / 20))` iterações).
pub fn resolver<J: JogoAbstrato>(j: &J, max_iter: u32, alvo_bb100: f64, travas: &[Trava]) -> (Estrategia, Relatorio) {
    resolver_com(j, max_iter, alvo_bb100, travas, &mut |_, _| {})
}

/// Como `resolver`, chamando `progresso(iteração, soma em bb/100)` a cada conferência.
pub fn resolver_com<J: JogoAbstrato>(
    j: &J,
    max_iter: u32,
    alvo_bb100: f64,
    travas: &[Trava],
    progresso: &mut dyn FnMut(u32, f64),
) -> (Estrategia, Relatorio) {
    let t0 = Instant::now();
    let m = Motor::novo(j, travas);
    let checar = (max_iter / 20).clamp(1, 100);
    let mut ultimo = None;
    let mut feitas = 0;
    for t in 1..=max_iter {
        for i in 0..j.n_jogadores() {
            m.raiz(i, Modo::Treino { t });
        }
        feitas = t;
        if t % checar == 0 || t == max_iter {
            let e = m.media();
            let g = ganhos(&m, &e);
            let soma = 100.0 * g.iter().sum::<f64>();
            progresso(t, soma);
            let fim = soma <= alvo_bb100;
            ultimo = Some((e, g));
            if fim {
                break;
            }
        }
    }
    let (e, g) = ultimo.unwrap_or_else(|| {
        let e = m.media();
        let g = ganhos(&m, &e);
        (e, g)
    });
    let ganho: Vec<f64> = g.iter().map(|x| 100.0 * x).collect();
    let soma = ganho.iter().sum();
    let rel = Relatorio { iteracoes: feitas, ganho_br_por_jogador_bb100: ganho, soma_bb100: soma, segundos: t0.elapsed().as_secs_f64() };
    (e, rel)
}
