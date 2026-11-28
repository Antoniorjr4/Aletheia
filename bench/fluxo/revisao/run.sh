#!/bin/bash
# uso: run.sh nome  (lê corpo de stdin) ; imprime rc e códigos para 3 binários
n=$1; f=/tmp/rev-r/$n.ath
{ cat /tmp/rev-r/head.txt; cat; printf '  }\n}\n'; } > $f
for b in /home/claude/aletheia/target/release/athc /tmp/athc-f281a63; do
  out=$($b check $f 2>&1); rc=$?
  codes=$(echo "$out" | grep -oE '\b[EBTD][0-9]{4}\b' | sort | uniq -c | tr '\n' ' ')
  echo "$n [$(basename $b)] rc=$rc $codes"
done
