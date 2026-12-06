#!/bin/bash
# uso: run.sh arquivo...
for f in "$@"; do
  n=$(/home/claude/aletheia/target/release/athc check "$f" 2>&1); rn=$?
  o=$(/tmp/athc-e826a6d check "$f" 2>&1); ro=$?
  cn=$(echo "$n" | grep -oE '\b[ETDR][0-9]{4}\b' | sort -u | tr '\n' ' ')
  co=$(echo "$o" | grep -oE '\b[ETDR][0-9]{4}\b' | sort -u | tr '\n' ' ')
  printf "%-40s novo rc=%s [%s] | antigo rc=%s [%s]\n" "$(basename $f)" "$rn" "$cn" "$ro" "$co"
done
