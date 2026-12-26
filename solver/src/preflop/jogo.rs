//! O pré-flop como `JogoAbstrato`: a árvore de ações, as tabelas de equity e a realização.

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
        let q = condicional(&hu.pares);
        let qe = (0..N * N).map(|k| q[k] * hu.eq_f64(k / N, k % N)).collect();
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
        Ok(JogoPreflop { arvore, realizacao, nos, prior: prior(), q, qe, t3, te3, q_fold: None, q_fold_heroi: None, bunching: true })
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

    fn r(&self, fam: &str, papel: usize) -> &[f64] {
        &self.realizacao.por_familia[fam][papel]
    }

    /// Pote a 3 contra os alcances `pj` e `pk`: `saida[h] = pote · R(h) · m · S2(h) − inv · S1(h)`,
    /// com `S1 = Σ t3[h][v][w] pj(v) pk(w)` e `S2` o mesmo com `te3` (R = 1 sem `r`).
    #[allow(clippy::too_many_arguments)]
    fn pote3(&self, pj: &[f64], pk: &[f64], pote: f64, r: Option<&[f64]>, m: f64, inv: f64, saida: &mut [f64]) {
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
                    a2 += f64::from(self.te3[lin + w]) * pk[w];
                }
                s1 += pj[v] * a1;
                s2 += pj[v] * a2;
            }
            let rh = r.map_or(1.0, |r| r[h]);
            *s = pote * rh * m * s2 - inv * s1;
        });
    }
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
                    self.pote3(&alc[outros[0]], &alc[outros[1]], liquido, None, 1.0, inv, saida);
                }
            }
            Tipo::Flop { jogadores, realizacao, .. } => {
                let k = jogadores.iter().position(|&p| p == jogador).unwrap();
                let (fam, papel) = &realizacao[k];
                let r = self.r(fam, *papel);
                let outros: Vec<usize> = jogadores.iter().copied().filter(|&p| p != jogador).collect();
                if outros.len() == 1 {
                    let a = mv(&self.qe, &alc[outros[0]]);
                    let b = mv(&self.q, &alc[outros[0]]);
                    for h in 0..N {
                        saida[h] = pote * r[h] * a[h] - inv * b[h];
                    }
                } else {
                    self.pote3(&alc[outros[0]], &alc[outros[1]], pote, Some(r), self.realizacao.m_multiway, inv, saida);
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
