//! Ranges de pré-flop de linhas que chegam ao flop heads-up, lidos de `<formato>-folhas.json`
//! (a saída do `preflop-exportar`, no artifact `nivel3-<formato>-rN` do workflow do pré-flop).
//! Uso: `preflop-linha --folhas <formato>-folhas.json "<linha>"...`
//! Imprime um JSON com o formato, o hash da config e a rodada das folhas e, para cada linha, os
//! jogadores (o primeiro é o OOP) e os ranges no formato do postflop-solver, ou o erro da linha
//! (que não chega ao flop, que chega com 3 jogadores, range vazio). Sai com erro só se o arquivo
//! não abre ou não há linha; a linha que falha vai no JSON, para quem chama decidir.

use serde_json::{json, Value};
use solver_learnpoker::preflop::exportar::{folha_da_linha, ler_folhas, range_da_linha};
use std::path::PathBuf;

const USO: &str = "uso: preflop-linha --folhas <formato>-folhas.json \"<linha>\"...";

fn executar() -> Result<Value, String> {
    let mut folhas: Option<PathBuf> = None;
    let mut linhas = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--folhas" => folhas = Some(PathBuf::from(args.next().ok_or(USO)?)),
            x if x.starts_with("--") => return Err(format!("opção desconhecida \"{x}\"\n{USO}")),
            _ => linhas.push(a),
        }
    }
    let folhas = folhas.ok_or(USO)?;
    if linhas.is_empty() {
        return Err(USO.into());
    }
    let f = ler_folhas(&folhas)?;
    let saida: Vec<Value> = linhas
        .iter()
        .map(|l| match (folha_da_linha(&f, l), range_da_linha(&f, l)) {
            (Ok(x), Ok([oop, ip])) => json!({ "linha": l, "jogadores": x.jogadores, "oop": oop, "ip": ip }),
            (_, Err(e)) => json!({ "linha": l, "erro": e }),
            (Err(e), _) => json!({ "linha": l, "erro": e }),
        })
        .collect();
    Ok(json!({ "formato": f.formato, "hash_config": f.hash_config, "rodada": f.rodada, "linhas": saida }))
}

fn main() {
    match executar() {
        Ok(v) => println!("{}", serde_json::to_string_pretty(&v).expect("JSON sempre serializa")),
        Err(e) => {
            eprintln!("preflop-linha: {e}");
            std::process::exit(1);
        }
    }
}
