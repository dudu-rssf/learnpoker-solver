//! Árvore de ações abstrata do pré-flop, com tamanhos fixos vindos da config.
//!
//! Regras: o primeiro a entrar tem fold ou open (o SB também limp; no cenário de
//! isolamento, também o limper, e quem vem depois dele tem fold, limp atrás ou
//! isolar); o call de um
//! open só existe se o pote não passar de `max_no_flop_simples` jogadores; depois de um 3-bet,
//! quem já entrou tem fold, call ou 4-bet e quem ainda não entrou tem fold ou cold 4-bet; o
//! primeiro call de um 3-bet (ou de qualquer aumento acima dele) fecha a ação, e quem ainda falta
//! agir só tem fold; contra 4-bet, só quem levou o 4-bet tem fold, call ou all-in (os outros, fold);
//! contra all-in, só quem levou o all-in tem fold ou call.
//!
//! Valores em fichas de 0,1 bb. A linha de um nó segue o histórico do app: as ações separadas
//! por vírgula, sem os folds ("BTN raise 2.5, BB call"); quem não aparece entre duas ações
//! deu fold.

use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tamanhos {
    pub open: f64,
    pub open_sb: f64,
    pub tres_ip: f64,
    pub tres_oop: f64,
    pub tres_bb_vs_sb: f64,
    pub squeeze_por_caller: f64,
    pub quatro: f64,
    pub quatro_vs_squeeze: f64,
    pub bvb_limp_raise: f64,
    pub bvb_tres_limp: f64,
    pub bvb_quatro_limp: f64,
    pub bvb_quatro_raise: f64,
    /// Isolamento contra um limper que não é o SB: o total do raise com um limper em
    /// posição; cada limper a mais soma 1 bb, e isolar fora de posição (dos blinds) mais 1 bb.
    #[serde(default)]
    pub iso: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rake {
    pub taxa: f64,
    pub teto_bb: f64,
}

/// Estratégia travada num nó: por rótulo de ação, a frequência de cada classe.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TravaConfig {
    /// Id do nó sem o formato: `"<linha>|<jogador>"`.
    pub no: String,
    pub estrategia: BTreeMap<String, Vec<f64>>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub formato: String,
    /// Na ordem de ação do pré-flop; as duas últimas são SB e BB.
    pub posicoes: Vec<String>,
    /// Ordem de ação do pós-flop (o primeiro é o mais fora de posição). Padrão: SB, BB e depois
    /// as outras na ordem do pré-flop. No heads-up o SB é o botão e fala por último.
    #[serde(default)]
    pub ordem_pos_flop: Option<Vec<String>>,
    pub stack_bb: f64,
    pub sb_bb: f64,
    pub tamanhos: Tamanhos,
    pub max_no_flop_simples: u8,
    pub max_no_flop_3bet: u8,
    pub limp_so_sb: bool,
    /// O SB pode dar limp (falso no push/fold).
    #[serde(default = "verdadeiro")]
    pub limp: bool,
    pub rake: Rake,
    #[serde(default)]
    pub travas: Vec<TravaConfig>,
    /// Cenário de isolar limpers : a posição que pode dar open-limp, com o perfil
    /// travado (limp com `range`, fold no resto, paga sempre o isolamento). Pede
    /// `limp_so_sb: false` e `tamanhos.iso`.
    #[serde(default)]
    pub limper: Option<LimperConfig>,
    /// Cenário de squeeze contra um cold caller declarado: depois do open de `abre`, o jogador
    /// de `posicao` paga com o peso de `range` e dá fold no resto (sem 3-bet); os outros jogam o
    /// equilíbrio. A árvore é a do formato.
    #[serde(default)]
    pub coldcaller: Option<ColdCallerConfig>,
}

impl Config {
    /// Cenário contra perfil declarado (isolamento ou squeeze): não mede realização e usa o R
    /// final do formato.
    pub fn cenario(&self) -> bool {
        self.limper.is_some() || self.coldcaller.is_some()
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ColdCallerConfig {
    /// Quem abre (raise do tamanho de open da config).
    pub abre: String,
    /// Quem paga o open.
    pub posicao: String,
    /// Texto do perfil para a tela.
    pub perfil: String,
    /// Range de cold call no formato do postflop-solver (em ordem decrescente).
    pub range: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LimperConfig {
    pub posicao: String,
    /// Texto do perfil para a tela.
    pub perfil: String,
    /// Range de limp no formato do postflop-solver.
    pub range: String,
}

fn verdadeiro() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acao {
    Fold,
    Check,
    /// Completar o big blind (só o SB, com `limp_so_sb`).
    Limp,
    Call,
    /// Aumentar para este total, em fichas.
    Raise(i32),
    AllIn,
}

fn bb_texto(fichas: i32) -> String {
    format!("{:.1}", f64::from(fichas) / 10.0)
}

/// Rótulo de uma ação. `stack` (fichas) e `bb` (fichas) dão o valor do all-in e do limp.
pub fn rotulo_com(a: Acao, stack: i32, bb: i32) -> String {
    match a {
        Acao::Fold => "fold".into(),
        Acao::Check => "check".into(),
        Acao::Limp => format!("limp {}", bb_texto(bb)),
        Acao::Call => "call".into(),
        Acao::Raise(x) => format!("raise {}", bb_texto(x)),
        Acao::AllIn => format!("allin {}", bb_texto(stack)),
    }
}

/// Papel no pós-flop: 0 fora de posição, 1 em posição.
pub type Papel = usize;
pub const OOP: Papel = 0;
pub const IP: Papel = 1;

#[derive(Debug, Clone, PartialEq)]
pub enum Tipo {
    /// Todos os outros deram fold.
    Fold { vencedor: usize },
    /// Alguém está all-in: vai direto ao showdown.
    AllIn { jogadores: Vec<usize> },
    /// Vê o flop. `jogadores` na ordem do pós-flop (o primeiro é o mais fora de posição);
    /// `realizacao[k]` é a família e o papel do jogador `jogadores[k]` (no pote a 3, a do par
    /// heads-up equivalente).
    Flop { jogadores: Vec<usize>, pote_tipo: TipoPote, realizacao: Vec<(String, Papel)> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoPote {
    Limp,
    Simples,
    TresBet,
    QuatroBet,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Folha {
    pub linha: String,
    pub tipo: Tipo,
    pub pote: i32,
    pub investido: Vec<i32>,
}

impl Folha {
    /// A família de um pote heads-up que vê o flop (a do primeiro jogador no pote a 3).
    pub fn familia(&self) -> Option<&str> {
        match &self.tipo {
            Tipo::Flop { realizacao, .. } => Some(realizacao[0].0.as_str()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filho {
    No(usize),
    Folha(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct No {
    pub linha: String,
    pub jogador: usize,
    pub acoes: Vec<Acao>,
    pub filhos: Vec<Filho>,
    pub investido: Vec<i32>,
    pub pote: i32,
}

#[derive(Debug, Clone)]
pub struct Arvore {
    pub config: Config,
    pub nos: Vec<No>,
    pub folhas: Vec<Folha>,
    /// O stack de todos, em fichas.
    pub stack: i32,
    pub bb: i32,
}

impl Arvore {
    pub fn n_jogadores(&self) -> usize {
        self.config.posicoes.len()
    }

    pub fn rotulo(&self, a: Acao) -> String {
        rotulo_com(a, self.stack, self.bb)
    }

    pub fn rotulos(&self, no: usize) -> Vec<String> {
        self.nos[no].acoes.iter().map(|&a| self.rotulo(a)).collect()
    }

    /// Id permanente do nó: `<formato>:<linha>|<jogador>`.
    pub fn id(&self, no: usize) -> String {
        let n = &self.nos[no];
        format!("{}:{}|{}", self.config.formato, n.linha, self.config.posicoes[n.jogador])
    }

    pub fn posicao(&self, nome: &str) -> Option<usize> {
        self.config.posicoes.iter().position(|p| p == nome)
    }
}

/// Converte bb em fichas (uma casa decimal no máximo).
fn fichas(bb: f64, campo: &str) -> Result<i32, String> {
    crate::situacao::fichas(bb).map_err(|e| format!("{campo}: {e}"))
}

#[derive(Clone)]
struct Estado {
    investido: Vec<i32>,
    ativo: Vec<bool>,
    entrou: Vec<bool>,
    agiu: Vec<bool>,
    nivel: u8,
    agressor: Option<usize>,
    anterior: Option<usize>,
    opener: Option<usize>,
    tres: Option<usize>,
    quatro: Option<usize>,
    callers_open: usize,
    squeeze: bool,
    limp: bool,
    /// Quem deu o primeiro limp.
    limper: Option<usize>,
    fechado: bool,
    linha: Vec<String>,
}

struct Montador<'a> {
    c: &'a Config,
    t: TamanhosFichas,
    n: usize,
    sb: usize,
    bbp: usize,
    stack: i32,
    bb: i32,
    /// Índice de cada jogador na ordem do pós-flop.
    pos_flop: Vec<usize>,
    nos: Vec<No>,
    folhas: Vec<Folha>,
    /// A posição que pode dar open-limp além do SB.
    limper: Option<usize>,
}

struct TamanhosFichas {
    open: i32,
    open_sb: i32,
    tres_ip: i32,
    tres_oop: i32,
    tres_bb_vs_sb: i32,
    squeeze_por_caller: i32,
    quatro: i32,
    quatro_vs_squeeze: i32,
    bvb_limp_raise: i32,
    bvb_tres_limp: i32,
    bvb_quatro_limp: i32,
    bvb_quatro_raise: i32,
    iso: i32,
}

/// Monta a árvore inteira a partir da config.
pub fn montar_arvore(c: &Config) -> Result<Arvore, String> {
    let n = c.posicoes.len();
    if n < 2 {
        return Err("config: precisa de pelo menos 2 posições".into());
    }
    if c.posicoes[n - 2] != "SB" || c.posicoes[n - 1] != "BB" {
        return Err("config: as duas últimas posições têm de ser SB e BB".into());
    }
    let limper = match (&c.limper, c.limp_so_sb) {
        (None, true) => None,
        (Some(l), false) => {
            let p = c.posicoes.iter().position(|x| *x == l.posicao).ok_or_else(|| format!("config: limper {} não existe", l.posicao))?;
            if p >= n - 2 {
                return Err("config: o limper do isolamento não pode ser um blind".into());
            }
            if c.tamanhos.iso.is_none() {
                return Err("config: limper pede tamanhos.iso".into());
            }
            Some(p)
        }
        (None, false) => return Err("config: limp_so_sb = false pede o limper".into()),
        (Some(_), true) => return Err("config: limper pede limp_so_sb = false".into()),
    };
    if c.max_no_flop_3bet != 2 {
        return Err("config: max_no_flop_3bet tem de ser 2 (o primeiro call de um 3-bet fecha a ação)".into());
    }
    let t = &c.tamanhos;
    let tf = TamanhosFichas {
        open: fichas(t.open, "open")?,
        open_sb: fichas(t.open_sb, "open_sb")?,
        tres_ip: fichas(t.tres_ip, "tres_ip")?,
        tres_oop: fichas(t.tres_oop, "tres_oop")?,
        tres_bb_vs_sb: fichas(t.tres_bb_vs_sb, "tres_bb_vs_sb")?,
        squeeze_por_caller: fichas(t.squeeze_por_caller, "squeeze_por_caller")?,
        quatro: fichas(t.quatro, "quatro")?,
        quatro_vs_squeeze: fichas(t.quatro_vs_squeeze, "quatro_vs_squeeze")?,
        bvb_limp_raise: fichas(t.bvb_limp_raise, "bvb_limp_raise")?,
        bvb_tres_limp: fichas(t.bvb_tres_limp, "bvb_tres_limp")?,
        bvb_quatro_limp: fichas(t.bvb_quatro_limp, "bvb_quatro_limp")?,
        bvb_quatro_raise: fichas(t.bvb_quatro_raise, "bvb_quatro_raise")?,
        iso: fichas(t.iso.unwrap_or(0.0), "iso")?,
    };
    let ordem: Vec<String> = match &c.ordem_pos_flop {
        Some(o) => o.clone(),
        None => {
            let mut o = vec!["SB".to_string(), "BB".to_string()];
            o.extend(c.posicoes[..n - 2].iter().cloned());
            o
        }
    };
    let mut pos_flop = vec![0; n];
    for (p, nome) in c.posicoes.iter().enumerate() {
        pos_flop[p] = ordem
            .iter()
            .position(|o| o == nome)
            .ok_or_else(|| format!("config: {nome} falta em ordem_pos_flop"))?;
    }
    let stack = fichas(c.stack_bb, "stack_bb")?;
    let sbf = fichas(c.sb_bb, "sb_bb")?;
    let mut m = Montador {
        c,
        t: tf,
        n,
        sb: n - 2,
        bbp: n - 1,
        stack,
        bb: 10,
        pos_flop,
        nos: Vec::new(),
        folhas: Vec::new(),
        limper,
    };
    let mut investido = vec![0; n];
    investido[n - 2] = sbf;
    investido[n - 1] = 10;
    let e = Estado {
        investido,
        ativo: vec![true; n],
        entrou: vec![false; n],
        agiu: vec![false; n],
        nivel: 0,
        agressor: None,
        anterior: None,
        opener: None,
        tres: None,
        quatro: None,
        callers_open: 0,
        squeeze: false,
        limp: false,
        limper: None,
        fechado: false,
        linha: Vec::new(),
    };
    m.expandir(e, 0)?;
    Ok(Arvore { config: c.clone(), nos: m.nos, folhas: m.folhas, stack, bb: 10 })
}

impl Montador<'_> {
    fn max(&self, e: &Estado) -> i32 {
        *e.investido.iter().max().unwrap()
    }

    /// Próximo a agir a partir de `de` (inclusive), ou `None` se a rodada acabou.
    fn proximo(&self, e: &Estado, de: usize) -> Option<usize> {
        let alto = self.max(e);
        (0..self.n).map(|k| (de + k) % self.n).find(|&p| {
            e.ativo[p] && e.investido[p] < self.stack && !(e.agiu[p] && e.investido[p] == alto)
        })
    }

    /// Pote de limp blind contra blind (o SB deu o primeiro limp): os tamanhos BvB.
    fn bvb(&self, e: &Estado) -> bool {
        e.limp && e.limper == Some(self.sb)
    }

    fn ip_contra(&self, p: usize, q: usize) -> bool {
        self.pos_flop[p] > self.pos_flop[q]
    }

    fn acoes(&self, e: &Estado, p: usize) -> Vec<Acao> {
        let alto = self.max(e);
        let raise = |x: i32| if x >= self.stack { Acao::AllIn } else { Acao::Raise(x) };
        let v = self.acoes_brutas(e, p, alto, &raise);
        // aumento só acima da aposta atual; com alguém all-in, só fold ou call
        let mut v: Vec<Acao> = v
            .into_iter()
            .filter(|a| match a {
                Acao::Raise(x) => *x > alto && alto < self.stack,
                Acao::AllIn => alto < self.stack,
                _ => true,
            })
            .collect();
        v.dedup();
        v
    }

    fn acoes_brutas(&self, e: &Estado, p: usize, alto: i32, raise: &dyn Fn(i32) -> Acao) -> Vec<Acao> {
        let t = &self.t;
        match e.nivel {
            0 => {
                if self.bvb(e) {
                    // só o BB fala depois do limp do SB
                    vec![Acao::Check, raise(t.bvb_limp_raise)]
                } else if e.limp {
                    // depois do limp do limper do isolamento: fold, limp atrás (se o pote com o BB
                    // não passar do limite) ou isolar; o BB tem check ou isolar
                    // 4 bb + 1 bb por limper a mais, + 1 bb fora de posição (decisão de 25/12)
                    let limpers = (0..self.n).filter(|&q| e.ativo[q] && e.entrou[q]).count();
                    let fora = e.limper.is_some_and(|l| !self.ip_contra(p, l));
                    let iso = raise(t.iso + self.bb * (limpers as i32 - 1 + i32::from(fora)));
                    if p == self.bbp {
                        vec![Acao::Check, iso]
                    } else {
                        let mut v = vec![Acao::Fold];
                        if limpers + 2 <= usize::from(self.c.max_no_flop_simples) {
                            v.push(Acao::Limp);
                        }
                        v.push(iso);
                        v
                    }
                } else if self.limper == Some(p) {
                    vec![Acao::Fold, Acao::Limp, raise(t.open)]
                } else if p == self.sb {
                    let mut v = vec![Acao::Fold];
                    if self.c.limp {
                        v.push(Acao::Limp);
                    }
                    v.push(raise(t.open_sb));
                    v
                } else {
                    vec![Acao::Fold, raise(t.open)]
                }
            }
            1 => {
                let opener = e.opener.unwrap();
                if e.entrou[p] {
                    // o SB que deu limp contra o raise do BB
                    vec![Acao::Fold, Acao::Call, raise(t.bvb_tres_limp)]
                } else {
                    let dentro = (0..self.n).filter(|&q| e.ativo[q] && e.entrou[q]).count();
                    let mut v = vec![Acao::Fold];
                    if dentro + 1 <= usize::from(self.c.max_no_flop_simples) {
                        v.push(Acao::Call);
                    }
                    let base = if opener == self.sb && p == self.bbp {
                        t.tres_bb_vs_sb
                    } else if self.ip_contra(p, opener) {
                        t.tres_ip
                    } else {
                        t.tres_oop
                    };
                    // no isolamento, cada limper que segue na mão conta como caller
                    let limpers = if e.limp && !self.bvb(e) {
                        (0..self.n).filter(|&q| e.ativo[q] && e.entrou[q] && Some(q) != e.opener).count() - e.callers_open
                    } else {
                        0
                    };
                    v.push(raise(base + t.squeeze_por_caller * (e.callers_open + limpers) as i32));
                    v
                }
            }
            2 => {
                if e.fechado {
                    vec![Acao::Fold]
                } else if e.entrou[p] {
                    let tam = if e.squeeze {
                        t.quatro_vs_squeeze
                    } else if self.bvb(e) {
                        t.bvb_quatro_limp
                    } else if e.opener == Some(self.sb) && e.tres == Some(self.bbp) {
                        t.bvb_quatro_raise
                    } else {
                        t.quatro
                    };
                    vec![Acao::Fold, Acao::Call, raise(tam)]
                } else {
                    let tam = if e.squeeze { t.quatro_vs_squeeze } else { t.quatro };
                    vec![Acao::Fold, raise(tam)]
                }
            }
            _ => {
                if e.fechado || e.anterior != Some(p) {
                    vec![Acao::Fold]
                } else if alto >= self.stack {
                    vec![Acao::Fold, Acao::Call]
                } else {
                    vec![Acao::Fold, Acao::Call, Acao::AllIn]
                }
            }
        }
    }

    fn aplicar(&self, e: &Estado, p: usize, a: Acao) -> Estado {
        let mut e = e.clone();
        let alto = self.max(&e);
        let nome = &self.c.posicoes[p];
        e.agiu[p] = true;
        match a {
            Acao::Fold => {
                e.ativo[p] = false;
            }
            Acao::Check => {
                e.linha.push(format!("{nome} check"));
            }
            Acao::Limp => {
                e.investido[p] = self.bb;
                e.entrou[p] = true;
                e.limp = true;
                e.limper.get_or_insert(p);
                e.linha.push(format!("{nome} {}", rotulo_com(a, self.stack, self.bb)));
            }
            Acao::Call => {
                e.investido[p] = alto.min(self.stack);
                if e.nivel == 1 && !self.bvb(&e) && !e.entrou[p] {
                    e.callers_open += 1;
                }
                e.entrou[p] = true;
                if e.nivel >= 2 {
                    e.fechado = true;
                }
                e.linha.push(format!("{nome} call"));
            }
            Acao::Raise(_) | Acao::AllIn => {
                let x = if let Acao::Raise(x) = a { x } else { self.stack };
                e.investido[p] = x;
                e.entrou[p] = true;
                e.nivel += 1;
                e.anterior = e.agressor;
                e.agressor = Some(p);
                match e.nivel {
                    1 => e.opener = Some(p),
                    2 => {
                        e.tres = Some(p);
                        e.squeeze = e.callers_open > 0;
                    }
                    3 => e.quatro = Some(p),
                    _ => {}
                }
                for q in 0..self.n {
                    if q != p {
                        e.agiu[q] = false;
                    }
                }
                e.linha.push(format!("{nome} {}", rotulo_com(a, self.stack, self.bb)));
            }
        }
        e
    }

    /// Expande a partir do estado com `de` como o próximo candidato a agir.
    fn expandir(&mut self, e: Estado, de: usize) -> Result<Filho, String> {
        let ativos: Vec<usize> = (0..self.n).filter(|&p| e.ativo[p]).collect();
        if ativos.len() == 1 {
            return Ok(self.folha(&e, Tipo::Fold { vencedor: ativos[0] }));
        }
        let Some(p) = self.proximo(&e, de) else {
            return self.fim_da_rodada(&e, ativos);
        };
        let acoes = self.acoes(&e, p);
        let indice = self.nos.len();
        self.nos.push(No {
            linha: e.linha.join(", "),
            jogador: p,
            acoes: acoes.clone(),
            filhos: Vec::new(),
            investido: e.investido.clone(),
            pote: e.investido.iter().sum(),
        });
        let mut filhos = Vec::with_capacity(acoes.len());
        for &a in &acoes {
            let novo = self.aplicar(&e, p, a);
            filhos.push(self.expandir(novo, (p + 1) % self.n)?);
        }
        self.nos[indice].filhos = filhos;
        Ok(Filho::No(indice))
    }

    fn folha(&mut self, e: &Estado, tipo: Tipo) -> Filho {
        self.folhas.push(Folha {
            linha: e.linha.join(", "),
            tipo,
            pote: e.investido.iter().sum(),
            investido: e.investido.clone(),
        });
        Filho::Folha(self.folhas.len() - 1)
    }

    fn fim_da_rodada(&mut self, e: &Estado, mut ativos: Vec<usize>) -> Result<Filho, String> {
        if ativos.iter().any(|&p| e.investido[p] >= self.stack) {
            return Ok(self.folha(e, Tipo::AllIn { jogadores: ativos }));
        }
        ativos.sort_by_key(|&p| self.pos_flop[p]);
        let pote_tipo = if e.limp {
            match e.nivel {
                0 => TipoPote::Limp,
                1 => TipoPote::Simples,
                2 => TipoPote::TresBet,
                _ => TipoPote::QuatroBet,
            }
        } else {
            match e.nivel {
                1 => TipoPote::Simples,
                2 => TipoPote::TresBet,
                _ => TipoPote::QuatroBet,
            }
        };
        let limite = match pote_tipo {
            TipoPote::Limp | TipoPote::Simples => usize::from(self.c.max_no_flop_simples),
            _ => usize::from(self.c.max_no_flop_3bet),
        };
        if ativos.len() > limite {
            return Err(format!("linha \"{}\" chega ao flop com {} jogadores", e.linha.join(", "), ativos.len()));
        }
        let realizacao = ativos.iter().map(|&p| self.familia_e_papel(e, p, &ativos)).collect();
        Ok(self.folha(e, Tipo::Flop { jogadores: ativos, pote_tipo, realizacao }))
    }

    fn nome(&self, p: usize) -> &str {
        &self.c.posicoes[p]
    }

    /// Família de realização e papel do jogador `p` numa folha que vê o flop.
    fn familia_e_papel(&self, e: &Estado, p: usize, ativos: &[usize]) -> (String, Papel) {
        let papel_contra = |q: usize| if self.ip_contra(p, q) { IP } else { OOP };
        let padrao = matches!(self.c.formato.as_str(), "6max" | "9max");
        // pote de limp sem raise (BvB ou do isolamento) e os potes BvB com raise depois do limp;
        // depois de um isolamento, o pote é simples, com o isolador no papel do opener
        if self.bvb(e) || (e.limp && e.nivel == 0) {
            let outro = ativos.iter().copied().find(|&q| q != p).unwrap();
            let fam = match (e.nivel, padrao) {
                (0, true) => "F8",
                (1, true) => "F9",
                (2, true) => "T6",
                (_, true) => "Q3",
                (0, false) => "HU-limp",
                (1, false) => "HU-limp-raise",
                (2, false) => "HU-3bet",
                _ => "HU-4bet",
            };
            return (fam.to_string(), papel_contra(outro));
        }
        match e.nivel {
            1 => {
                let opener = e.opener.unwrap();
                // o adversário de referência: para quem pagou, o opener; para o opener, quem
                // pagou e tem posição sobre ele (ou, se ninguém tem, o que fala por último)
                let (abre, paga) = if p == opener {
                    let callers: Vec<usize> = ativos.iter().copied().filter(|&q| q != opener).collect();
                    let ref_ = *callers.iter().max_by_key(|&&q| self.pos_flop[q]).unwrap();
                    (opener, ref_)
                } else {
                    (opener, p)
                };
                let outro = if p == abre { paga } else { abre };
                let fam = if padrao { self.familia_simples(abre, paga) } else { "HU-raise".to_string() };
                (fam, papel_contra(outro))
            }
            2 => {
                let tres = e.tres.unwrap();
                let opener = e.opener.unwrap();
                let outro = ativos.iter().copied().find(|&q| q != p).unwrap();
                let fam = if padrao { self.familia_3bet(tres, opener) } else { "HU-3bet".to_string() };
                (fam, papel_contra(outro))
            }
            _ => {
                let quatro = e.quatro.unwrap();
                let outro = ativos.iter().copied().find(|&q| q != p).unwrap();
                let fam = if !padrao {
                    "HU-4bet".to_string()
                } else {
                    let rival = if p == quatro { outro } else { p };
                    let blinds = [self.sb, self.bbp];
                    if blinds.contains(&quatro) && blinds.contains(&rival) {
                        "Q3".to_string()
                    } else if self.ip_contra(quatro, rival) {
                        "Q1".to_string()
                    } else {
                        "Q2".to_string()
                    }
                };
                (fam, papel_contra(outro))
            }
        }
    }

    fn cedo_9max(&self, p: usize) -> bool {
        self.c.formato == "9max" && matches!(self.nome(p), "UTG" | "UTG+1" | "MP")
    }

    /// Pote simples heads-up entre o opener e quem pagou.
    fn familia_simples(&self, opener: usize, caller: usize) -> String {
        let o = self.nome(opener);
        let blind = caller == self.sb || caller == self.bbp;
        let s = if opener == self.sb {
            "F5"
        } else if blind {
            match o {
                "UTG" if self.c.formato == "9max" => "E1",
                "UTG+1" => "E1",
                "MP" => "E2",
                "UTG" | "LJ" => "F1",
                "HJ" => "F2",
                "CO" => "F3",
                _ => "F4",
            }
        } else if self.cedo_9max(opener) {
            "E3"
        } else if o == "CO" {
            "F6"
        } else {
            // UTG, LJ ou HJ com caller em posição; o BTN não tem caller em posição
            "F7"
        };
        s.to_string()
    }

    /// Pote 3-betado heads-up: a família pela posição de quem deu o 3-bet contra o opener.
    fn familia_3bet(&self, tres: usize, opener: usize) -> String {
        let cedo = self.cedo_9max(opener);
        let o = self.nome(opener);
        let s = if opener == self.sb {
            "T6"
        } else if !self.ip_contra(tres, opener) {
            if cedo {
                "E4"
            } else if matches!(o, "UTG" | "LJ" | "HJ") {
                "T3"
            } else if tres == self.bbp {
                "T1"
            } else {
                "T2"
            }
        } else if cedo {
            "E5"
        } else if matches!(o, "UTG" | "LJ" | "HJ") {
            "T5"
        } else {
            "T4"
        };
        s.to_string()
    }
}

/// Uma ação lida de uma linha ("UTG raise 2.5"): posição e rótulo.
fn ler_token(token: &str) -> Result<(&str, &str), String> {
    let t = token.trim();
    t.split_once(' ').ok_or_else(|| format!("ação \"{t}\" sem posição"))
}

fn mesma_acao(arv: &Arvore, a: Acao, rotulo: &str) -> bool {
    let r = rotulo.trim();
    let completo = arv.rotulo(a);
    if completo == r {
        return true;
    }
    // aceita "limp", "allin" sem valor e "raise 2.50"
    let (nome, valor) = r.split_once(' ').unwrap_or((r, ""));
    let (nome_a, valor_a) = completo.split_once(' ').unwrap_or((completo.as_str(), ""));
    if nome != nome_a {
        return false;
    }
    if valor.is_empty() {
        return matches!(a, Acao::Limp | Acao::AllIn);
    }
    match (valor.parse::<f64>(), valor_a.parse::<f64>()) {
        (Ok(x), Ok(y)) => (x - y).abs() < 1e-9,
        _ => false,
    }
}

/// Anda pela linha a partir da raiz; quem não aparece antes da sua vez dá fold.
fn andar(arv: &Arvore, linha: &str) -> Result<Filho, String> {
    let mut atual = Filho::No(0);
    let tokens: Vec<&str> = linha.split(',').map(str::trim).filter(|t| !t.is_empty()).collect();
    for token in tokens {
        let (pos, rotulo) = ler_token(token)?;
        let quem = arv.posicao(pos).ok_or_else(|| format!("posição \"{pos}\" não existe"))?;
        loop {
            let Filho::No(i) = atual else {
                return Err(format!("a mão acabou antes de \"{token}\""));
            };
            let no = &arv.nos[i];
            if no.jogador == quem {
                let k = no
                    .acoes
                    .iter()
                    .position(|&a| mesma_acao(arv, a, rotulo))
                    .ok_or_else(|| format!("{pos} não tem \"{rotulo}\" em \"{}\" (tem {:?})", no.linha, arv.rotulos(i)))?;
                atual = no.filhos[k];
                break;
            }
            atual = fold_implicito(arv, i).ok_or_else(|| format!("{} não pode dar fold antes de \"{token}\"", arv.config.posicoes[no.jogador]))?;
        }
    }
    Ok(atual)
}

fn fold_implicito(arv: &Arvore, i: usize) -> Option<Filho> {
    let no = &arv.nos[i];
    no.acoes.iter().position(|&a| a == Acao::Fold).map(|k| no.filhos[k])
}

/// O nó em que a linha termina (o próximo a agir depois da última ação).
pub fn achar(a: &Arvore, linha: &str) -> Option<usize> {
    match andar(a, linha) {
        Ok(Filho::No(i)) => Some(i),
        _ => None,
    }
}

/// O nó da vez de `jogador` depois da linha (os que falam antes dele dão fold).
pub fn achar_no(a: &Arvore, linha: &str, jogador: &str) -> Result<usize, String> {
    let quem = a.posicao(jogador).ok_or_else(|| format!("posição \"{jogador}\" não existe"))?;
    let mut atual = andar(a, linha)?;
    loop {
        let Filho::No(i) = atual else {
            return Err(format!("a linha \"{linha}\" acaba antes da vez do {jogador}"));
        };
        if a.nos[i].jogador == quem {
            return Ok(i);
        }
        atual = fold_implicito(a, i).ok_or_else(|| format!("linha \"{linha}\": {jogador} não chega a agir"))?;
    }
}

/// O nó pelo id `<formato>:<linha>|<jogador>` (o formato é conferido).
pub fn achar_id(a: &Arvore, id: &str) -> Result<usize, String> {
    let resto = id
        .strip_prefix(&format!("{}:", a.config.formato))
        .ok_or_else(|| format!("id \"{id}\" não é do formato {}", a.config.formato))?;
    let (linha, jogador) = resto.rsplit_once('|').ok_or_else(|| format!("id \"{id}\" sem \"|jogador\""))?;
    achar_no(a, linha, jogador)
}

/// A folha em que a linha termina (quem falta agir dá fold).
pub fn achar_folha(a: &Arvore, linha: &str) -> Result<usize, String> {
    let mut atual = andar(a, linha)?;
    loop {
        match atual {
            Filho::Folha(f) => return Ok(f),
            Filho::No(i) => {
                atual = fold_implicito(a, i)
                    .ok_or_else(|| format!("a linha \"{linha}\" não acaba numa folha ({} ainda age)", a.config.posicoes[a.nos[i].jogador]))?;
            }
        }
    }
}

/// Lê uma config JSON.
pub fn ler_config(caminho: &std::path::Path) -> Result<Config, String> {
    let texto = std::fs::read_to_string(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    serde_json::from_str(&texto).map_err(|e| format!("{}: {e}", caminho.display()))
}
