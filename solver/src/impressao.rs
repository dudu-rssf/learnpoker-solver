//! Impressão digital das entradas de um solve: prende a saída do `gerar` (`.jsonl` e `.ranges.json`)
//! à versão da situação que a produziu, inclusive à marca `ranges_provisorios`.
//!
//! A mesma conta existe em `situacoes/ranges_da_origem.py` (`impressao`) e no
//! conversor do app que lê a saída do `gerar`; as três batem no mesmo arquivo
//! (testes com `situacoes/exemplo-river.json`). Regra:
//! 1. do JSON da situação, só os campos de `CAMPOS` que o arquivo tem (o que falta fica de fora, sem
//!    trocar pelo padrão: escrever o padrão à mão muda a impressão, o que só pede um solve a mais);
//! 2. texto canônico: objeto com as chaves em ordem crescente, sem espaços; texto como string JSON;
//!    número como o inteiro `floor(x * 1e6 + 0.5)` (assim 1 e 1.0 dão o mesmo texto nas três linguagens);
//!    `true`, `false`, `null`;
//! 3. os 16 primeiros dígitos hexadecimais do SHA-256 desse texto em UTF-8.

use serde_json::Value;

/// O que define o solve e os candidatos dele. Nível, conceitos, lição, explicação e a origem
/// (de onde vieram os ranges) não mudam o jogo resolvido.
pub const CAMPOS: [&str; 14] = [
    "id", "formato", "oop", "ip", "historico", "pote_bb", "stack_bb", "board", "ranges",
    "ranges_provisorios", "arvore", "rake", "precisao", "pontos",
];

/// A impressão do JSON de uma situação.
pub fn impressao(situacao: &Value) -> String {
    let mut sub = serde_json::Map::new();
    if let Some(o) = situacao.as_object() {
        for campo in CAMPOS {
            if let Some(v) = o.get(campo) {
                sub.insert(campo.to_string(), v.clone());
            }
        }
    }
    let mut texto = String::new();
    canonico(&Value::Object(sub), &mut texto);
    sha256(texto.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn canonico(v: &Value, out: &mut String) {
    let string = |s: &str| serde_json::to_string(s).expect("string sempre serializa");
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            let x = n.as_f64().unwrap_or(f64::NAN);
            out.push_str(&format!("{}", (x * 1e6 + 0.5).floor() as i64));
        }
        Value::String(s) => out.push_str(&string(s)),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonico(x, out);
            }
            out.push(']');
        }
        Value::Object(o) => {
            let mut chaves: Vec<&String> = o.keys().collect();
            chaves.sort();
            out.push('{');
            for (i, k) in chaves.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&string(k));
                out.push(':');
                canonico(&o[k], out);
            }
            out.push('}');
        }
    }
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 (FIPS 180-4), sem dependência nova: só serve de impressão digital, não de segurança.
pub fn sha256(dados: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut msg = dados.to_vec();
    let bits = (dados.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for bloco in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([bloco[4 * i], bloco[4 * i + 1], bloco[4 * i + 2], bloco[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut saida = [0u8; 32];
    for (i, x) in h.iter().enumerate() {
        saida[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
    }
    saida
}
