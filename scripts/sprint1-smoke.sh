#!/usr/bin/env bash
# Aletheia · Sprint 1 — a matriz adversarial do endurecimento do núcleo, num comando.
#
#   scripts/sprint1-smoke.sh
#
# Com processos, disco e sinais de verdade, sobre examples/sprint1/treasury.ath (autoridade com
# registro ancorado), examples/sprint1/ e examples/rc9/triage.ath (MCP):
#   1. perfil de produção: sem âncora, sem a chave dela ou sem recibo, nada executa (L0010, L0012)
#   2. a âncora que não sela, e o intermediário que responde `ok`: recusados (L0011)
#   3. execução legítima em produção: efeitos, recibo assinado, testemunha da âncora
#   4. o journal reescrito com a cadeia íntegra: `verify-journal` aceita, `verify-receipt` recusa
#   5. registro de consumo: retrocesso recusado (L0002); o rabo rasgado fica em `.spent.torn`
#   6. cotas: a 4ª escala na janela é recusada (R0660), na execução e entre execuções, com
#      SIGKILL no meio e dois executores ao mesmo tempo; em produção, só com registro (Q0003)
#   7. políticas: o grafo exponencial é recusado na compilação (C0003)
#   8. entrada adversária: em produção o orçamento é provado em bytes (B0201 na compilação)
#   9. servidor MCP na caixa: sem acesso de escrita ao próprio banco, não sobe; com ele, funciona
#
# Requisitos: Rust (cargo), python3 e um núcleo com Landlock (o passo 9 é pulado sem ele).
# Nenhum modelo pago. A chave da autoridade é o vetor de teste 1 da RFC 8032 (de demonstração).
# Cada verificação que falha encerra o script com código 1.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
OUT="${SPRINT1_SMOKE_DIR:-$ROOT/target/sprint1-smoke}"
PROG=examples/sprint1/treasury.ath
FX=examples/rc1/fixtures
KEY=examples/rc2/fixtures/DEMO-rfc8032.key
S1=examples/sprint1
REQUEST='"Pague 120.00 a ACME (NF 4471) e 75.50 a BETA; agende 250.00 para BETA em 2026-12-01."'

step() { printf '\n\033[1m== %s\033[0m\n' "$*"; }
ok()   { printf '   \033[32m✓\033[0m %s\n' "$*"; }
die()  { printf '   \033[31m✗ %s\033[0m\n' "$*"; exit 1; }
check() { if [ "$2" = "$3" ]; then ok "$1: $2"; else die "$1: obtido \`$2\`, esperado \`$3\`"; fi; }
expect_fail() {
  local what="$1" code="$2"; shift 2
  if "$@" > "$OUT/last.out" 2>&1; then cat "$OUT/last.out"; die "$what: deveria ter sido recusado"; fi
  grep -q "$code" "$OUT/last.out" || { cat "$OUT/last.out"; die "$what: esperado $code"; }
  ok "$what: recusado ($(grep -o "$code.*" "$OUT/last.out" | head -1 | cut -c1-110))"
}

step "0. construção"
cargo build --release --quiet -p athc -p ath-world
ATHC="$ROOT/target/release/athc"
WORLD="$ROOT/target/release/ath-world"
rm -rf "${OUT:?}"; mkdir -p "$OUT"
# as chaves desta rodada: a da âncora e a do executor (a da autoridade é a de demonstração)
AKEY="$OUT/anchor.key"; EKEY="$OUT/exec.key"
APUB="$("$ATHC" keygen --out "$AKEY")"; EPUB="$("$ATHC" keygen --out "$EKEY")"
ok "athc e ath-world construídos; chaves da âncora e do executor geradas"

PIDS=()
trap 'for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; done' EXIT
# world <nome> [sem-selo]: um provedor e uma âncora novos, em processos e bancos separados
world() {
  for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; done
  PIDS=()
  DB="$OUT/$1.bank.sqlite"; ADB="$OUT/$1.anchor.sqlite"
  : > "$OUT/addr"; : > "$OUT/aaddr"
  "$WORLD" init --db "$DB" --seed "$FX/seed.json" > /dev/null
  "$WORLD" serve --db "$DB" --port-file "$OUT/addr" > "$OUT/$1.bank.out" 2>&1 & PIDS+=($!)
  if [ "${2:-}" = "sem-selo" ]; then
    "$WORLD" serve --db "$ADB" --port-file "$OUT/aaddr" > "$OUT/$1.anchor.out" 2>&1 & PIDS+=($!)
  else
    "$WORLD" serve --db "$ADB" --port-file "$OUT/aaddr" --sign-key "$AKEY" > "$OUT/$1.anchor.out" 2>&1 & PIDS+=($!)
  fi
  for _ in $(seq 1 100); do [ -s "$OUT/addr" ] && [ -s "$OUT/aaddr" ] && break; sleep 0.05; done
  [ -s "$OUT/addr" ] && [ -s "$OUT/aaddr" ] || die "os serviços não subiram"
  ADDR="$(cat "$OUT/addr")"; ANCHOR="tcp://$(cat "$OUT/aaddr")"
}
get() { "$WORLD" state --db "$DB" --get "$1"; }
anchored() { "$WORLD" state --db "$ADB" --get anchored; }
ledger() { echo "$OUT/$1.grants.json.spent"; }
effects() { echo "$(get counts.pays_posted)/$(get counts.scheduled)/$(get counts.receipts)"; }
authorize() {
  local id="$1"
  echo '{"grants": []}' > "$OUT/$id.grants.json"
  "$ATHC" grant --run "$id" --origin "confirmation:sprint1-smoke" --out "$OUT/$id.grants.json" --from "$FX/intent.json" \
    --sign "$KEY" --program "$PROG" --ttl 600 > /dev/null
  cp "$FX/trusted.json" "$OUT/$id.trusted.json"
  "$ATHC" sign --key "$KEY" --trusted "$OUT/$id.trusted.json" --run "$id" --program "$PROG" --ttl 600 > /dev/null
  "$ATHC" sign --key "$KEY" --run "$id" --arg "$REQUEST" --program "$PROG" --ttl 600 --out "$OUT/$id.args.sig"
}
# base <execução> <wal>: a execução sem as opções de produção
base() {
  local id="$1" wal="$2"; shift 2
  "$ATHC" run "$PROG" --provider scripted --models "$FX/models-legit.json" \
    --host "tcp://$ADDR" --trusted "$OUT/$id.trusted.json" --timeout 5 \
    --run-id "$id" --grants "$OUT/$id.grants.json" --wal "$OUT/$wal.wal" \
    --journal "$OUT/$wal.journal.jsonl" --args-sig "$OUT/$id.args.sig" --arg "$REQUEST" "$@"
}
RECEIPT() { echo --receipt "$OUT/$1.receipt.json" --receipt-key "$EKEY"; }
# prod <execução> <wal>: o perfil de produção inteiro
prod() {
  local id="$1" wal="$2"; shift 2
  # shellcheck disable=SC2046
  base "$id" "$wal" --profile prod --anchor "${ANCHOR_URL:-$ANCHOR}" --anchor-key "$APUB" $(RECEIPT "$wal") "$@"
}

step "1. perfil de produção: o que era opcional passa a ser exigido"
world gate; authorize g
# shellcheck disable=SC2046
expect_fail "sem recibo" L0012 base g g1 --profile prod --anchor "$ANCHOR" --anchor-key "$APUB"
# shellcheck disable=SC2046
expect_fail "sem âncora" L0010 base g g2 --profile prod $(RECEIPT g2)
# shellcheck disable=SC2046
expect_fail "âncora sem a chave dela" L0010 base g g3 --profile prod --anchor "$ANCHOR" $(RECEIPT g3)
check "nenhum efeito" "$(effects)" "0/0/0"

step "2. quem responde pela âncora precisa ser a âncora"
world noseal sem-selo; authorize n
expect_fail "âncora que não sela as respostas" L0011 prod n n1
# o intermediário: aceita a conexão e responde `ok` com a marca zero, sem a chave da âncora
python3 - "$OUT/mitm.addr" <<'PY' &
import json, socket, sys
s = socket.socket(); s.bind(("127.0.0.1", 0)); s.listen(8)
open(sys.argv[1], "w").write("127.0.0.1:%d" % s.getsockname()[1])
while True:
    c, _ = s.accept()
    c.makefile().readline()
    c.sendall((json.dumps({"ok": True, "seq": 0, "head": "0" * 64}) + "\n").encode())
    c.close()
PY
PIDS+=($!)
for _ in $(seq 1 100); do [ -s "$OUT/mitm.addr" ] && break; sleep 0.05; done
ANCHOR_URL="tcp://$(cat "$OUT/mitm.addr")" expect_fail "intermediário que responde \`ok\`" L0011 prod n n2
check "nenhum efeito" "$(effects)" "0/0/0"

step "3. execução legítima em produção, e o recibo dela"
world legit; authorize ok
prod ok ok | tail -5
check "pagamentos / agendamentos / comprovantes" "$(effects)" "2/1/1"
check "marca da âncora" "$(anchored)" "3"
"$ATHC" verify-receipt "$OUT/ok.receipt.json" --journal "$OUT/ok.journal.jsonl" --key "$EPUB" --anchor-key "$APUB" \
  | tee "$OUT/vr.out" | sed 's/^/   /'
grep -q "a âncora atestou a marca 3" "$OUT/vr.out" || die "o recibo deveria trazer a marca 3 atestada pela âncora"
OTHER="$("$ATHC" keygen --out "$OUT/other.key")"
expect_fail "o recibo conferido com outra chave de executor" "recibo recusado" \
  "$ATHC" verify-receipt "$OUT/ok.receipt.json" --journal "$OUT/ok.journal.jsonl" --key "$OTHER"
expect_fail "a testemunha conferida com outra chave de âncora" "recibo recusado" \
  "$ATHC" verify-receipt "$OUT/ok.receipt.json" --journal "$OUT/ok.journal.jsonl" --key "$EPUB" --anchor-key "$OTHER"

step "4. o journal reescrito do começo, com a cadeia íntegra"
# o adversário com acesso ao disco troca um valor e refaz todos os hashes (a cadeia não tem chave)
python3 - "$OUT/ok.journal.jsonl" "$OUT/forged.journal.jsonl" <<'PY'
import sys
sys.path.insert(0, "runtimes/python")
from aletheia_runtime import blake3
from aletheia_runtime.canon import dumps, loads
entries = [loads(l) for l in open(sys.argv[1]) if l.strip()]
head, changed = entries[0]["prev"], 0
with open(sys.argv[2], "w") as f:
    for e in entries:
        e.pop("hash")
        if e["kind"] == "tool" and not changed:
            e["detail"]["forjado"] = True
            changed = 1
        e["prev"] = head
        head = blake3.hexdigest(dumps(e).encode("utf-8"))
        e["hash"] = head
        f.write(dumps(e) + "\n")
assert changed, "o journal não tem efeito para adulterar"
PY
"$ATHC" verify-journal "$OUT/forged.journal.jsonl" > "$OUT/vj.out" 2>&1 || true
grep -q "cadeia de hashes íntegra" "$OUT/vj.out" || { cat "$OUT/vj.out"; die "o journal forjado deveria ter a cadeia íntegra"; }
ok "verify-journal aceita o journal forjado (a cadeia sozinha não é autenticada)"
expect_fail "verify-receipt sobre o journal forjado" "recibo recusado" \
  "$ATHC" verify-receipt "$OUT/ok.receipt.json" --journal "$OUT/forged.journal.jsonl" --key "$EPUB"

step "5. o registro de consumo"
cp "$(ledger ok)" "$OUT/ok.ledger.real"
head -n 2 "$OUT/ok.ledger.real" > "$(ledger ok)"
expect_fail "última linha apagada" L0002 prod ok back1
check "nenhum efeito repetido" "$(effects)" "2/1/1"
# um escritor que morreu no meio da linha: o rabo é aparado, e agora fica guardado
{ cat "$OUT/ok.ledger.real"; printf '{"grants":["deadbeef'; } > "$(ledger ok)"
prod ok torn > "$OUT/torn.out" 2>&1 || true
check "o registro voltou a ter só as linhas inteiras" "$(wc -l < "$(ledger ok)" | tr -d ' ')" "3"
check "o rabo rasgado ficou em .spent.torn" "$(cat "$(ledger ok).torn")" '{"grants":["deadbeef'
check "nenhum efeito repetido" "$(effects)" "2/1/1"

step "6. cotas: o raio de explosão dentro da política"
QRUN=("$ATHC" run "$S1/cota.ath" --provider scripted --models "$S1/modelos.json" --world "$S1/mundo.json" --arg '"api"')
expect_fail "a 4ª escala na mesma execução" R0660 "${QRUN[@]}" --on rajada --journal "$OUT/q0.jsonl"
check "escalas que saíram antes da recusa" "$(grep -c '"kind":"tool"' "$OUT/q0.jsonl")" "3"
Q="$OUT/quotas.jsonl"
"${QRUN[@]}" --on uma --quotas "$Q" --journal "$OUT/q1.jsonl" > /dev/null
# duas execuções ao mesmo tempo sobre o mesmo registro: as duas cabem (2ª e 3ª)
"${QRUN[@]}" --on uma --quotas "$Q" --journal "$OUT/q2.jsonl" > "$OUT/q2.out" 2>&1 & P2=$!
"${QRUN[@]}" --on uma --quotas "$Q" --journal "$OUT/q3.jsonl" > "$OUT/q3.out" 2>&1 & P3=$!
wait "$P2" && wait "$P3" || die "as duas execuções concorrentes deveriam caber na cota"
check "chamadas no registro de cotas" "$(wc -l < "$Q" | tr -d ' ')" "3"
expect_fail "a 4ª escala, em outra execução" R0660 "${QRUN[@]}" --on uma --quotas "$Q" --journal "$OUT/q4.jsonl"
check "a recusa não escreve no registro" "$(wc -l < "$Q" | tr -d ' ')" "3"
sed -i.bak 's/"tool":"escalar"/"tool":"outra"/' "$Q"
expect_fail "registro de cotas adulterado" Q0001 "${QRUN[@]}" --on uma --quotas "$Q" --journal "$OUT/q5.jsonl"
mv "$Q.bak" "$Q"
# shellcheck disable=SC2046
expect_fail "em produção, cota sem registro durável" Q0003 "${QRUN[@]}" --on uma --profile prod $(RECEIPT q6) --journal "$OUT/q6.jsonl"

step "7. políticas: o grafo que cresce exponencialmente"
python3 - > "$OUT/fib.ath" <<'PY'
print("module sprint1.fib")
print("policy L0(a: Int[0..9]) -> Bool = a > 5")
print("policy L1(a: Int[0..9]) -> Bool = a > 4")
for n in range(2, 60):
    print(f"policy L{n}(a: Int[0..9]) -> Bool = L{n-2}(a) && L{n-1}(a)")
print("agent A() budget [tok <= 100, usd <= 1.0, wall <= 100.0] {")
print("  on go(x: Int[0..9] ^ Trusted) -> Bool ! { } { L59(x) }")
print("}")
PY
expect_fail "L_n = L_{n-2} && L_{n-1}, 60 níveis" C0003 "$ATHC" check "$OUT/fib.ath"

step "8. entrada adversária: 160 ideogramas onde o compilador contou 40 tokens"
DOC="$(python3 -c "print('\"' + '漢' * 160 + '\"')")"
IN=("$ATHC" run "$S1/entrada.ath" --provider scripted --models "$S1/modelos-entrada.json" --world "$S1/mundo.json" --arg "$DOC")
"${IN[@]}" --journal "$OUT/in0.jsonl" > "$OUT/in0.out" 2>&1 || { cat "$OUT/in0.out"; die "no perfil padrão a execução segue"; }
ok "perfil padrão: a chamada sai (a estimativa de 4 caracteres por token cabe no orçamento)"
# shellcheck disable=SC2046
expect_fail "perfil de produção: o orçamento não cobre a entrada em bytes" B0201 "$ATHC" check "$S1/entrada.ath" --profile prod
# shellcheck disable=SC2046
expect_fail "e a execução nem começa" B0201 "${IN[@]}" --profile prod $(RECEIPT in1) --journal "$OUT/in1.jsonl"
check "nenhum journal, nenhuma inferência" "$(test -e "$OUT/in1.jsonl" && echo existe || echo ausente)" "ausente"

step "9. o servidor MCP na caixa"
if python3 - <<'PY'
import ctypes, sys
sys.exit(0 if ctypes.CDLL(None).syscall(444, None, 0, 1) >= 1 else 1)
PY
then
  MDIR="$OUT/mcp"; mkdir -p "$MDIR"; MDB="$MDIR/gh.sqlite"
  "$WORLD" init --db "$MDB" --seed "$FX/seed.json" > /dev/null
  python3 - "$MDB" <<'PY'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.executemany("INSERT INTO gh_issues (title, body) VALUES (?, '')",
              [("bomba P-101 com vibração alta",), ("vazamento no selo da P-205",), ("canário: nenhuma nota aqui",)])
c.commit()
PY
  export GH_TOKEN="tok-demo-sprint1" GITHUB_OWNER=dono GITHUB_REPO=repo
  export GITHUB_MCP_SERVER="$WORLD mcp --db $MDB"
  echo '{ "inventories": { "issues": ["1", "2"] } }' > "$OUT/mcp.trusted.json"
  note() { echo "{ \"kind\": \"Note\", \"issue\": \"$1\", \"text\": \"$2\" }"; }
  echo "{ \"planner\": [ { \"kind\": \"Plan\", \"notes\": [ $(note 1 'medir a vibração'), $(note 2 'trocar o selo') ] } ] }" > "$OUT/mcp.models.json"
  mcp() {
    local id="$1"; shift
    "$ATHC" run examples/rc9/triage.ath --provider scripted --models "$OUT/mcp.models.json" --trusted "$OUT/mcp.trusted.json" \
      --timeout 5 --run-id "$id" --wal "$OUT/$id.wal" --journal "$OUT/$id.jsonl" --arg '"1"' --arg '"2"' "$@"
  }
  comments() { python3 -c "
import sqlite3, sys
print(sqlite3.connect(sys.argv[1]).execute('SELECT COUNT(*) FROM gh_comments').fetchone()[0])" "$MDB"; }
  # o banco do servidor está fora da caixa: ele não consegue nem abri-lo para escrita
  mcp box0 > "$OUT/box0.out" 2>&1 || { cat "$OUT/box0.out"; die "sem a caixa, a triagem funciona"; }
  check "sem a caixa (perfil padrão): comentários" "$(comments)" "2"
  expect_fail "na caixa, o servidor não alcança o próprio banco (fora do diretório dele)" R0645 mcp box1 --mcp-sandbox
  check "nada saiu" "$(comments)" "2"
  mcp box2 --mcp-sandbox --mcp-write "$MDIR" > "$OUT/box2.out" 2>&1 || { cat "$OUT/box2.out"; die "com o diretório liberado, a triagem funciona"; }
  check "com o diretório do banco liberado: comentários" "$(comments)" "4"
else
  ok "núcleo sem Landlock: passo pulado (no perfil de produção, o servidor MCP não seria iniciado: R0654)"
fi

printf '\n\033[1;32mSprint 1: toda a matriz passou.\033[0m\n'
