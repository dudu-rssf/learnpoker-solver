use serde_json::{json, Value};
use solver_learnpoker::impressao::{impressao, sha256};
use solver_learnpoker::situacao::ler_situacao;
use std::path::Path;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn sha256_bate_com_os_vetores_do_fips() {
    assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    // dois blocos
    let dois = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
    assert_eq!(hex(&sha256(dois)), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
}

/// O mesmo valor que `impressao` de situacoes/ranges_da_origem.py e a do conversor do app
/// dão para este arquivo (conferido nos testes de lá).
#[test]
fn impressao_do_exemplo_de_river_e_a_das_outras_linguagens() {
    let s = ler_situacao(Path::new("situacoes/exemplo-river.json")).unwrap();
    assert_eq!(s.impressao, "f9d5c33fe43c38c7");
}

#[test]
fn impressao_cobre_o_solve_e_so_ele() {
    let base: Value =
        serde_json::from_str(&std::fs::read_to_string("situacoes/exemplo-river.json").unwrap()).unwrap();
    let com = |campo: &str, valor: Value| {
        let mut v = base.clone();
        v[campo] = valor;
        impressao(&v)
    };
    let original = impressao(&base);
    // a marca, os ranges e o pote mudam a impressão
    assert_ne!(com("ranges_provisorios", json!(true)), original);
    assert_ne!(com("ranges", json!({ "oop": "QQ", "ip": "KK,65s:0.5" })), original);
    assert_ne!(com("pote_bb", json!(100.1)), original);
    // texto e nível não
    assert_eq!(com("explicacao", json!("outra")), original);
    assert_eq!(com("nivel", json!(9)), original);
    // 100 e 100.0 são o mesmo número
    assert_eq!(com("pote_bb", json!(100.0)), original);
}
