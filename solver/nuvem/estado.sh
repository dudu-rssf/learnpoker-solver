#!/usr/bin/env bash
# Estado entre rodadas do workflow (estado.tgz): empacota com um manifesto e abre conferindo.
# Roda de dentro de solver/.
#
#   nuvem/estado.sh codigo
#       hash do código do crate (src/, Cargo.toml, Cargo.lock, rust-toolchain.toml), 16 dígitos hex
#   nuvem/estado.sh empacotar <formato> <rodada>
#       grava preflop/manifesto-estado.json (formato, rodada, github.sha, código) e
#       estado.tgz com saida/, realizacao/ e o manifesto
#   nuvem/estado.sh abrir <estado.tgz> <formato esperado> [<rodada esperada>]
#       confere que o tar só tem saida/, realizacao/ e o manifesto (sem caminho absoluto, sem
#       "..", sem link), abre numa pasta temporária sem o dono e as permissões do tar, confere o
#       manifesto (campos com o formato esperado; formato, rodada e código iguais aos deste
#       checkout; com SHA_ESPERADO, o commit também) e só então copia para preflop/. Estado de
#       outro código é recusado, a não ser com ACEITAR_OUTRO_CODIGO=true.
set -euo pipefail

falha() { echo "::error::$1" >&2; exit 1; }

codigo() {
  find src Cargo.toml Cargo.lock rust-toolchain.toml -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -c1-16
}

empacotar() {
  local formato=$1 rodada=$2
  [[ "$formato" =~ ^[0-9a-z-]+$ ]] || falha "formato inválido"
  [[ "$rodada" =~ ^[0-9]+$ ]] || falha "rodada inválida"
  mkdir -p preflop/saida preflop/realizacao
  jq -n --arg f "$formato" --argjson r "$rodada" --arg sha "${GITHUB_SHA:-local}" --arg c "$(codigo)" \
    '{formato: $f, rodada: $r, sha: $sha, codigo: $c}' > preflop/manifesto-estado.json
  tar -C preflop -czf estado.tgz saida realizacao manifesto-estado.json
  cat preflop/manifesto-estado.json
}

abrir() {
  local arq=$1 formato=$2 rodada=${3:-}
  [[ -f "$arq" ]] || falha "falta $arq"
  # só arquivos e pastas comuns (nada de link) e só os caminhos esperados
  if tar -tvzf "$arq" | awk '{print substr($1, 1, 1)}' | grep -qv '^[-d]$'; then
    falha "$arq tem link ou arquivo especial"
  fi
  while IFS= read -r nome; do
    nome=${nome#./}
    case "$nome" in
      /* | *..*) falha "$arq: caminho recusado: $nome" ;;
      saida | saida/* | realizacao | realizacao/* | manifesto-estado.json) ;;
      *) falha "$arq: fora de saida/ e realizacao/: $nome" ;;
    esac
  done < <(tar -tzf "$arq")
  local tmp
  tmp=$(mktemp -d)
  tar -C "$tmp" --no-same-owner --no-same-permissions -xzf "$arq"
  [[ -f "$tmp/manifesto-estado.json" ]] || falha "$arq sem manifesto (estado de antes do manifesto: rode a rodada anterior de novo)"
  local m_formato m_rodada m_codigo m_sha
  m_formato=$(jq -r .formato "$tmp/manifesto-estado.json")
  m_rodada=$(jq -r .rodada "$tmp/manifesto-estado.json")
  m_codigo=$(jq -r .codigo "$tmp/manifesto-estado.json")
  m_sha=$(jq -r .sha "$tmp/manifesto-estado.json")
  # os campos vão para mensagens (::error::, ::warning::): só os caracteres esperados, sem
  # quebra de linha, antes de qualquer uso
  [[ "$m_formato" =~ ^[0-9a-z-]{1,40}$ && "$m_rodada" =~ ^[0-9]{1,2}$ && "$m_codigo" =~ ^[0-9a-f]{16}$ && "$m_sha" =~ ^([0-9a-f]{40}|local)$ ]] \
    || falha "$arq: manifesto inválido (formato, rodada, código ou sha fora do padrão)"
  echo "manifesto: formato $m_formato, rodada $m_rodada, commit $m_sha, código $m_codigo"
  if [[ -n "${SHA_ESPERADO:-}" && "$m_sha" != "$SHA_ESPERADO" ]]; then
    falha "o estado é do commit $m_sha, não do $SHA_ESPERADO da execução de origem"
  fi
  [[ "$m_formato" == "$formato" ]] || falha "o estado é do formato $m_formato, não $formato"
  if [[ -n "$rodada" && "$m_rodada" != "$rodada" ]]; then falha "o estado é da rodada $m_rodada, não $rodada"; fi
  if [[ "$m_codigo" != "$(codigo)" ]]; then
    if [[ "${ACEITAR_OUTRO_CODIGO:-false}" == "true" ]]; then
      echo "::warning::o estado é de outro código ($m_codigo, este é $(codigo)); reaproveitado por aceitar_outro_codigo"
    else
      falha "o estado é de outro código ($m_codigo, este é $(codigo)): rode a rodada anterior com este código, ou use aceitar_outro_codigo"
    fi
  fi
  mkdir -p preflop
  for d in saida realizacao; do
    if [[ -d "$tmp/$d" ]]; then mkdir -p "preflop/$d" && cp -R "$tmp/$d/." "preflop/$d/"; fi
  done
  rm -rf "$tmp"
}

case "${1:-}" in
  codigo) codigo ;;
  empacotar) shift; empacotar "$@" ;;
  abrir) shift; abrir "$@" ;;
  *) falha "uso: estado.sh codigo | empacotar <formato> <rodada> | abrir <estado.tgz> <formato> [<rodada>]" ;;
esac
