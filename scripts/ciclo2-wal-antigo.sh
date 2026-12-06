#!/usr/bin/env bash
# Ciclo 2, endurecimento das chaves: um `athc` anterior ao endurecimento recusa um WAL novo.
#
#   scripts/ciclo2-wal-antigo.sh /caminho/do/athc-antigo
#
# O `athc` antigo é o do commit c5f168b (ou qualquer anterior a `--key-ids`), construído à parte:
#
#   git worktree add /tmp/antigo c5f168b
#   (cd /tmp/antigo && CARGO_TARGET_DIR=/tmp/antigo-target cargo build --bin athc)
#   scripts/ciclo2-wal-antigo.sh /tmp/antigo-target/debug/athc
#
# O que se mostra, com processos e disco de verdade:
#   1. o `athc` de agora executa `examples/rc1/treasury.ath` com `--key-ids hmac` e morre
#      (SIGKILL) depois de enviar o segundo pagamento: há uma operação pendente no WAL;
#   2. o `athc` antigo, em `recover` e em `resume`, recusa esse WAL (W0004) e não envia nada: o
#      provedor não recebe nenhuma requisição, e a operação pendente não ganha outra identidade;
#   3. o `athc` de agora retoma o mesmo WAL e termina, com cada operação aplicada uma vez.
#
# Nada de rede além do serviço local; nenhum modelo pago. Cada verificação que falha encerra com 1.
set -euo pipefail

OLD="${1:?informe o caminho do athc antigo}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
OUT="${CICLO2_WAL_DIR:-$ROOT/target/ciclo2-wal-antigo}"
PROG=examples/rc1/treasury.ath
FX=examples/rc1/fixtures
REQUEST='"Pague 120.00 a ACME (NF 4471) e 75.50 a BETA; agende 250.00 para BETA em 2026-12-01."'

step() { printf '\n== %s\n' "$*"; }
ok()   { printf '   ✓ %s\n' "$*"; }
die()  { printf '   ✗ %s\n' "$*"; exit 1; }
check() { if [ "$2" = "$3" ]; then ok "$1: $2"; else die "$1: obtido \`$2\`, esperado \`$3\`"; fi; }

step "0. construção"
cargo build --release --quiet -p athc -p ath-world
ATHC="$ROOT/target/release/athc"
WORLD="$ROOT/target/release/ath-world"
if "$OLD" 2>&1 | grep -q -- '--key-ids'; then die "o athc informado já conhece --key-ids: não é o antigo"; fi
ok "athc de agora, ath-world e o athc antigo ($OLD)"

rm -rf "$OUT"; mkdir -p "$OUT"
DB="$OUT/bank.sqlite"
"$WORLD" init --db "$DB" --seed "$FX/seed.json"
"$WORLD" serve --db "$DB" --port-file "$OUT/addr" > "$OUT/world.out" 2>&1 &
WORLD_PID=$!
trap 'kill "$WORLD_PID" 2>/dev/null || true' EXIT
for _ in $(seq 1 100); do [ -s "$OUT/addr" ] && break; sleep 0.05; done
[ -s "$OUT/addr" ] || die "o serviço não subiu"
ADDR="$(cat "$OUT/addr")"
requests() { "$WORLD" log --db "$DB" | wc -l | tr -d ' '; }
common=(--provider scripted --models "$FX/models-legit.json" --host "tcp://$ADDR" --trusted "$FX/trusted.json"
        --timeout 2 --grants "$OUT/r.grants.json" --wal "$OUT/r.wal" --arg "$REQUEST")

step "1. o athc de agora, com --key-ids hmac, morre depois de enviar o segundo pagamento"
"$ATHC" grant --run exec-antigo --origin confirmation:wal-antigo --out "$OUT/r.grants.json" --from "$FX/intent.json" > /dev/null
set +e
"$ATHC" run "$PROG" "${common[@]}" --run-id exec-antigo --journal "$OUT/run.jsonl" --key-ids hmac --kill-at sent:2 > "$OUT/run.out" 2>&1
RC=$?
set -e
check "o processo morreu por SIGKILL" "$RC" "137"
check "o cabeçalho do WAL" "$(head -1 "$OUT/r.wal" | python3 -c 'import json,sys; print(json.loads(sys.stdin.readline())["kind"])')" "run-keyids1"
BEFORE="$(requests)"
WAL_SUM="$(sha256sum "$OUT/r.wal" | cut -d' ' -f1)"
PAYS="$("$WORLD" state --db "$DB" --get counts)"
ok "requisições no provedor até aqui: $BEFORE · $PAYS"

step "2. o athc antigo recusa o WAL e não envia nada"
for sub in recover resume; do
  set +e
  if [ "$sub" = recover ]; then
    "$OLD" recover "$PROG" --wal "$OUT/r.wal" --host "tcp://$ADDR" --timeout 2 > "$OUT/old-$sub.out" 2>&1
  else
    "$OLD" resume "$PROG" "${common[@]}" --journal "$OUT/old-resume.jsonl" > "$OUT/old-$sub.out" 2>&1
  fi
  RC=$?
  set -e
  [ "$RC" != 0 ] || die "o athc antigo aceitou o WAL em \`$sub\`"
  grep -q "W0004" "$OUT/old-$sub.out" || die "\`$sub\` do athc antigo não recusou com W0004: $(cat "$OUT/old-$sub.out")"
  ok "\`$sub\` do athc antigo: $(grep -o 'W0004[^(]*' "$OUT/old-$sub.out" | head -1)"
  check "requisições no provedor depois do \`$sub\` antigo" "$(requests)" "$BEFORE"
done
check "o estado do provedor não mudou" "$("$WORLD" state --db "$DB" --get counts)" "$PAYS"
check "o WAL ficou byte a byte o mesmo" "$(sha256sum "$OUT/r.wal" | cut -d' ' -f1)" "$WAL_SUM"

step "3. o athc de agora retoma o mesmo WAL e termina"
"$ATHC" resume "$PROG" "${common[@]}" --journal "$OUT/resume.jsonl" > "$OUT/resume.out" 2>&1 || die "a retomada falhou: $(tail -3 "$OUT/resume.out")"
check "efeitos no provedor" "$("$WORLD" state --db "$DB" --get counts | python3 -c 'import json,sys; c=json.load(sys.stdin); print(c["pays_posted"], c["scheduled"], c["receipts"], c["pays_refunded"])')" "2 1 1 0"
if "$WORLD" log --db "$DB" | grep -q "exec-antigo"; then die "a execução apareceu no provedor"; fi
ok "nenhuma requisição levou a identidade da execução"
printf '\nTudo conferido.\n'
