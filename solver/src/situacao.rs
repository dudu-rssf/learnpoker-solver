//! Situação: o arquivo `situacoes/<id>.json` que descreve um jogo pós-flop a resolver.

use postflop_solver::{card_from_str, Range};
use serde::Deserialize;
use std::path::Path;

const POSICOES_6MAX: &[&str] = &["UTG", "HJ", "CO", "BTN", "SB", "BB"];
const POSICOES_9MAX: &[&str] = &["UTG", "UTG+1", "MP", "LJ", "HJ", "CO", "BTN", "SB", "BB"];
const RUAS_ANTERIORES: [&str; 3] = ["preflop", "flop", "turn"];
/// Exploitability máxima, como fração do pote inicial: o ruído do filtro (`LIMIAR_GAP_POTE`) foi
/// medido nela. Uma situação só pode pedir um alvo mais apertado, e o `gerar` recusa um solve acima dela.
pub const PRECISAO_MAX: f64 = 0.003;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Situacao {
    pub id: String,
    pub trilha: String,
    pub nivel: u8,
    pub conceitos: Vec<String>,
    #[serde(default)]
    pub licao: Option<String>,
    /// "6max" ou "9max".
    pub formato: String,
    /// Posição de quem está fora de posição.
    pub oop: String,
    /// Posição de quem está em posição.
    pub ip: String,
    /// Do pré-flop até a rua anterior à do board; vazio em situações de teste.
    pub historico: Vec<RuaHist>,
    pub pote_bb: f64,
    /// Stack efetivo no começo da rua do board.
    pub stack_bb: f64,
    /// Cartas concatenadas, de 3 a 5 (ex.: "Kh7d2c").
    pub board: String,
    /// Os ranges escritos à mão; ou vazio, com `ranges_preflop` dizendo a linha do pré-flop
    /// de onde eles saem (os dois juntos são recusados).
    #[serde(default)]
    pub ranges: Ranges,
    #[serde(default)]
    pub ranges_preflop: Option<RangesPreflop>,
    #[serde(default)]
    pub ranges_provisorios: bool,
    /// De onde vêm os ranges: um ponto de outra situação (a da rua anterior), resolvido pelo
    /// `situacoes/ranges_da_origem.py` com `gerar --ranges-no-ponto`.
    #[serde(default)]
    pub origem: Option<Origem>,
    #[serde(default)]
    pub arvore: Arvore,
    #[serde(default)]
    pub rake: Rake,
    /// Exploitability alvo, como fração do pote inicial; no máximo `PRECISAO_MAX`.
    #[serde(default = "precisao_padrao")]
    pub precisao: f64,
    /// Pontos de decisão: cada um é a sequência de ações e cartas a partir da raiz.
    #[serde(default)]
    pub pontos: Vec<Vec<String>>,
    pub explicacao: String,
    /// Impressão digital das entradas do solve (`impressao::impressao`), calculada na leitura; o
    /// `gerar` a grava em cada saída para o conversor e o `ranges_da_origem.py` conferirem.
    #[serde(skip)]
    pub impressao: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origem {
    pub situacao: String,
    /// Da raiz da situação de origem até a carta que abre a rua desta (ex.: check, bet 1.8, call, 5s).
    pub caminho: Vec<String>,
    /// Do solve que deu os ranges; gravados pelo script, ausentes enquanto os ranges não vieram dele.
    #[serde(default)]
    pub exploitability_pct_pote: Option<f64>,
    /// Quanto do range de OOP e IP chega ao ponto da origem.
    #[serde(default)]
    pub alcance: Option<[f64; 2]>,
    #[serde(default)]
    pub versao_solver: Option<String>,
    /// Impressão da origem no solve que deu os ranges (`impressao.rs`).
    #[serde(default)]
    pub impressao: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuaHist {
    /// "preflop", "flop" ou "turn".
    pub rua: String,
    pub acoes: Vec<AcaoHist>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcaoHist {
    pub texto: String,
    #[serde(default)]
    pub bb: Option<f64>,
}

/// A linha do pré-flop cujos ranges a situação usa (`solver/preflop/saida/<formato>-folhas.json`).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangesPreflop {
    pub formato: String,
    pub linha: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ranges {
    pub oop: String,
    pub ip: String,
}

/// Tamanhos de um jogador numa rua, no formato do postflop-solver (ex.: "33%, 75%" e "3x").
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tamanhos {
    pub apostas: String,
    pub aumentos: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rua {
    pub oop: Tamanhos,
    pub ip: Tamanhos,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arvore {
    pub flop: Rua,
    pub turn: Rua,
    pub river: Rua,
    /// `add_allin_threshold` do postflop-solver (fração do pote).
    #[serde(default = "limiar_allin_padrao")]
    pub limiar_allin: f64,
    /// `force_allin_threshold`.
    #[serde(default = "forcar_allin_padrao")]
    pub forcar_allin: f64,
    /// `merging_threshold`: funde tamanhos de aposta próximos.
    #[serde(default = "fusao_padrao")]
    pub fusao: f64,
}

impl Default for Arvore {
    fn default() -> Self {
        let rua = |apostas: &str| {
            let t = Tamanhos { apostas: apostas.to_string(), aumentos: "3x".to_string() };
            Rua { oop: t.clone(), ip: t }
        };
        Arvore {
            flop: rua("33%, 75%"),
            turn: rua("66%"),
            river: rua("75%"),
            limiar_allin: limiar_allin_padrao(),
            forcar_allin: forcar_allin_padrao(),
            fusao: fusao_padrao(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rake {
    pub taxa: f64,
    pub teto_bb: f64,
}

impl Default for Rake {
    fn default() -> Self {
        Rake { taxa: 0.05, teto_bb: 3.0 }
    }
}

fn limiar_allin_padrao() -> f64 {
    1.5
}

fn forcar_allin_padrao() -> f64 {
    0.15
}

fn fusao_padrao() -> f64 {
    0.1
}

fn precisao_padrao() -> f64 {
    PRECISAO_MAX
}

/// Converte bb em fichas de 0,1 bb; recusa valores com mais de uma casa decimal.
pub fn fichas(bb: f64) -> Result<i32, String> {
    let fichas = bb * 10.0;
    // folga só para o erro de ponto flutuante (0.3 * 10.0 = 3.0000000000000004)
    if (fichas - fichas.round()).abs() > 1e-6 {
        return Err(format!("{bb} bb tem mais de uma casa decimal"));
    }
    Ok(fichas.round() as i32)
}

/// Lê e valida uma situação. Os erros começam com `situação <id>: `
/// (o nome do arquivo faz as vezes do id quando o JSON não chega a ser lido).
pub fn ler_situacao(caminho: &Path) -> Result<Situacao, String> {
    ler_situacao_com(caminho, &Path::new(env!("CARGO_MANIFEST_DIR")).join("preflop/saida"))
}

/// Como `ler_situacao`, com a pasta dos `<formato>-folhas.json` (para os testes).
pub fn ler_situacao_com(caminho: &Path, pasta_folhas: &Path) -> Result<Situacao, String> {
    let arquivo = caminho.file_stem().unwrap_or_default().to_string_lossy();
    let (mut s, mut valor): (Situacao, serde_json::Value) = std::fs::read_to_string(caminho)
        .map_err(|e| e.to_string())
        .and_then(|texto| {
            // lido duas vezes: o erro do serde no struct traz linha e coluna
            let s = serde_json::from_str(&texto).map_err(|e| e.to_string())?;
            Ok((s, serde_json::from_str(&texto).map_err(|e| e.to_string())?))
        })
        .map_err(|e| format!("situação {arquivo}: {e}"))?;
    preencher_ranges(&mut s, pasta_folhas).map_err(|e| format!("situação {}: {e}", s.id))?;
    // com `ranges_preflop`, a impressão cobre os ranges que vieram da folha e a marca que o solve usa
    // (o conversor do app não lê `ranges_preflop`: ele recusa essa saída até a situação ser gravada com
    // os ranges por extenso, o que é o lado seguro)
    if s.ranges_preflop.is_some() {
        if let Some(o) = valor.as_object_mut() {
            o.insert("ranges".into(), serde_json::json!({ "oop": s.ranges.oop, "ip": s.ranges.ip }));
            o.insert("ranges_provisorios".into(), serde_json::Value::Bool(s.ranges_provisorios));
        }
    }
    s.impressao = crate::impressao::impressao(&valor);
    validar(&s).map_err(|e| format!("situação {}: {e}", s.id))?;
    Ok(s)
}

/// Com `ranges_preflop`, os ranges vêm da folha da linha e deixam de ser provisórios.
fn preencher_ranges(s: &mut Situacao, pasta_folhas: &Path) -> Result<(), String> {
    let escritos = !s.ranges.oop.is_empty() || !s.ranges.ip.is_empty();
    let Some(rp) = &s.ranges_preflop else {
        if !escritos {
            return Err("falta ranges (ou ranges_preflop)".into());
        }
        return Ok(());
    };
    if escritos {
        return Err("ranges e ranges_preflop juntos: use um dos dois".into());
    }
    if rp.formato != s.formato {
        return Err(format!("ranges_preflop.formato \"{}\" difere do formato da situação \"{}\"", rp.formato, s.formato));
    }
    let f = crate::preflop::exportar::ler_folhas(&pasta_folhas.join(format!("{}-folhas.json", rp.formato)))?;
    let folha = crate::preflop::exportar::folha_da_linha(&f, &rp.linha)?;
    if folha.jogadores.len() == 2 && (folha.jogadores[0] != s.oop || folha.jogadores[1] != s.ip) {
        return Err(format!(
            "a linha \"{}\" vê o flop com {} fora de posição e {} em posição, e a situação diz oop {} e ip {}",
            rp.linha, folha.jogadores[0], folha.jogadores[1], s.oop, s.ip
        ));
    }
    let [oop, ip] = crate::preflop::exportar::range_da_linha(&f, &rp.linha)?;
    s.ranges = Ranges { oop, ip };
    s.ranges_provisorios = false;
    Ok(())
}

fn validar(s: &Situacao) -> Result<(), String> {
    validar_posicoes(s)?;
    let board = ler_board(&s.board)?;
    validar_range("OOP", &s.ranges.oop)?;
    validar_range("IP", &s.ranges.ip)?;
    fichas(s.pote_bb).map_err(|e| format!("pote_bb: {e}"))?;
    fichas(s.stack_bb).map_err(|e| format!("stack_bb: {e}"))?;
    validar_limiares(&s.arvore)?;
    validar_precisao(s.precisao)?;
    validar_historico(&s.historico, board.len())?;
    validar_pontos(&s.pontos, &board)
}

fn validar_posicoes(s: &Situacao) -> Result<(), String> {
    let posicoes = match s.formato.as_str() {
        "6max" => POSICOES_6MAX,
        "9max" => POSICOES_9MAX,
        outro => return Err(format!("formato \"{outro}\" (use \"6max\" ou \"9max\")")),
    };
    for pos in [&s.oop, &s.ip] {
        if !posicoes.contains(&pos.as_str()) {
            return Err(format!("posição \"{pos}\" não existe no {}", s.formato));
        }
    }
    if s.oop == s.ip {
        return Err(format!("oop e ip estão na mesma posição ({})", s.oop));
    }
    Ok(())
}

/// Cartas do board, na numeração do postflop-solver.
fn ler_board(board: &str) -> Result<Vec<u8>, String> {
    let letras: Vec<char> = board.chars().collect();
    let cartas = letras
        .chunks(2)
        .map(|c| card_from_str(&c.iter().collect::<String>()))
        .collect::<Result<Vec<u8>, String>>()
        .map_err(|e| format!("board \"{board}\" inválido: {e}"))?;
    if !(3..=5).contains(&cartas.len()) {
        return Err(format!("board \"{board}\" precisa de 3 a 5 cartas"));
    }
    if (1..cartas.len()).any(|i| cartas[..i].contains(&cartas[i])) {
        return Err(format!("board \"{board}\" tem carta repetida"));
    }
    Ok(cartas)
}

fn validar_range(jogador: &str, texto: &str) -> Result<(), String> {
    let range: Range = texto.parse().map_err(|e| format!("range do {jogador} inválido: {e}"))?;
    if range.is_empty() {
        return Err(format!("range do {jogador} vazio"));
    }
    Ok(())
}

fn validar_precisao(precisao: f64) -> Result<(), String> {
    if precisao.is_nan() || precisao <= 0.0 || precisao > PRECISAO_MAX {
        return Err(format!(
            "precisao {precisao} fora de (0, {PRECISAO_MAX}]: uma situação só pode pedir um alvo mais apertado que o padrão"
        ));
    }
    Ok(())
}

fn validar_limiares(a: &Arvore) -> Result<(), String> {
    for (nome, v) in [("limiar_allin", a.limiar_allin), ("forcar_allin", a.forcar_allin), ("fusao", a.fusao)] {
        if v < 0.0 {
            return Err(format!("arvore.{nome} não pode ser negativo ({v})"));
        }
    }
    Ok(())
}

/// Um histórico não vazio tem exatamente as ruas anteriores à do board, em ordem.
fn validar_historico(historico: &[RuaHist], cartas_no_board: usize) -> Result<(), String> {
    if historico.is_empty() {
        return Ok(());
    }
    // 3 cartas (flop) pedem só o preflop; cada carta a mais pede mais uma rua
    let esperadas = &RUAS_ANTERIORES[..cartas_no_board - 2];
    let ruas: Vec<&str> = historico.iter().map(|r| r.rua.as_str()).collect();
    if ruas != esperadas {
        return Err(format!(
            "historico tem as ruas [{}], mas o board pede [{}]",
            ruas.join(", "),
            esperadas.join(", ")
        ));
    }
    for bb in historico.iter().flat_map(|r| &r.acoes).filter_map(|a| a.bb) {
        fichas(bb).map_err(|e| format!("historico: {e}"))?;
    }
    Ok(())
}

/// As cartas dadas num ponto (turn, river) não podem estar no board nem se repetir.
fn validar_pontos(pontos: &[Vec<String>], board: &[u8]) -> Result<(), String> {
    for ponto in pontos {
        let mut usadas = board.to_vec();
        for token in ponto {
            // o que não é carta é ação ("check", "call"...)
            let Ok(carta) = card_from_str(token) else { continue };
            if usadas.contains(&carta) {
                return Err(format!("ponto [{}]: a carta {token} já saiu", ponto.join(", ")));
            }
            usadas.push(carta);
        }
    }
    Ok(())
}
