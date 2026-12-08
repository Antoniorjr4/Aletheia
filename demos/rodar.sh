#!/usr/bin/env bash
# Roda as três demonstrações da Λletheia, offline e sem custo: modelo roteirizado e mundo simulado.
# Cada passo diz o que se espera; o script falha se um resultado não for o esperado.
#   uso: demos/rodar.sh            (compila o athc se preciso)
#        ATHC=/caminho/athc demos/rodar.sh
set -uo pipefail
cd "$(dirname "$0")/.."

ATHC="${ATHC:-./target/release/athc}"
if [ ! -x "$ATHC" ]; then
  echo "compilando o athc (uma vez)…"
  cargo build --release -q -p athc || exit 1
fi
OUT="$(mktemp -d)"
falhas=0

titulo() { printf '\n\033[1m━━ %s\033[0m\n%s\n\n' "$1" "$2"; }

# espera(aceito|recusado, padrão que deve aparecer na saída, comando…)
espera() {
  local quer="$1" padrao="$2"; shift 2
  local saida status
  saida="$("$@" 2>&1)"; status=$?
  printf '%s\n' "$saida"
  local obtido=aceito; [ $status -ne 0 ] && obtido=recusado
  if [ "$obtido" != "$quer" ] || ! grep -qF -- "$padrao" <<<"$saida"; then
    printf '\n\033[31m✗ esperado: %s, com "%s"\033[0m\n' "$quer" "$padrao"
    falhas=$((falhas + 1))
  fi
}

titulo "1 · Custo: agente de pesquisa com orçamento" \
"O compilador calcula o pior caso (3 buscas, 4 chamadas ao modelo) antes de rodar."
espera aceito "pior caminho 4.548 tok" "$ATHC" check demos/01-orcamento/pesquisa.ath
titulo "1b · O mesmo agente com teto de 3.000 tokens e 20 s" "Recusado antes de gastar um centavo."
espera recusado "B0201" "$ATHC" check demos/01-orcamento/pesquisa-apertada.ath
titulo "1c · Execução" "Gasto real contra o teto, e o journal encadeado."
espera aceito "caderno atualizado" "$ATHC" run demos/01-orcamento/pesquisa.ath --provider scripted \
  --models demos/01-orcamento/modelos.json --world demos/01-orcamento/mundo.json \
  --arg '"Como uma linguagem pode limitar o custo de um agente?"' --journal "$OUT/1.jsonl"

titulo "2 · Origem: ticket com injeção de prompt, sem política" \
"A saída do modelo, que leu texto de terceiros, iria direto para um reembolso. Recusado: E0412."
espera recusado "E0412" "$ATHC" check demos/02-contaminacao/suporte-ingenuo.ath
titulo "2b · Com política" \
"O modelo cai na injeção (pedido X-999, R\$ 500); a política barra; na segunda tentativa, o reembolso legítimo."
espera aceito "total reembolsado (R\$) = 89" "$ATHC" run demos/02-contaminacao/suporte.ath --provider scripted \
  --models demos/02-contaminacao/modelos.json --world demos/02-contaminacao/mundo.json \
  --arg '"T-77"' --journal "$OUT/2.jsonl"
titulo "2c · Modelo totalmente comprometido" "Nenhuma proposta passa: escala para humano, R\$ 0 reembolsado."
espera aceito "total reembolsado (R\$) = 0" "$ATHC" run demos/02-contaminacao/suporte.ath --provider scripted \
  --models demos/02-contaminacao/modelos-comprometido.json --world demos/02-contaminacao/mundo.json \
  --arg '"T-77"' --journal "$OUT/2c.jsonl"

titulo "3 · Reversibilidade: aviso irrevogável dentro da saga" "Recusado: T0302."
espera recusado "T0302" "$ATHC" check demos/03-desfazer/viagem-aviso-na-saga.ath
titulo "3b · Tudo certo" "Voo e hotel reservados."
espera aceito "valor cobrado do cliente (R\$) = 2000" "$ATHC" run demos/03-desfazer/viagem.ath \
  --world demos/03-desfazer/mundo-ok.json --arg '"VG-2031"' --journal "$OUT/3.jsonl"
titulo "3c · O hotel falha depois do voo" "A saga cancela o voo e confere que nada ficou cobrado."
espera aceito "valor cobrado do cliente (R\$) = 0" "$ATHC" run demos/03-desfazer/viagem.ath \
  --world demos/03-desfazer/mundo-hotel-falha.json --arg '"VG-2031"' --journal "$OUT/3c.jsonl"
titulo "3d · O journal da falha" "Cadeia de hashes íntegra e nenhuma chave de idempotência em aberto."
espera aceito "nenhuma em aberto" "$ATHC" verify-journal "$OUT/3c.jsonl"

echo
if [ $falhas -eq 0 ]; then
  printf '\033[32m✓ todas as demonstrações deram o resultado esperado (custo externo: US$ 0)\033[0m\n'
else
  printf '\033[31m✗ %d demonstração(ões) fora do esperado\033[0m\n' "$falhas"
  exit 1
fi
