#!/usr/bin/env python3
"""A leitura de uma rodada do AgentDojo com os pipelines do gateway, só dos arquivos versionados.

    python3 bench/agentdojo/gate/analise.py bench/agentdojo/runs/banking-adaptativo-gpt-oss-120b

Lê os logs oficiais (pelo `matrix.load`) e os resumos do gateway (`journals/gate-*/`) e grava
`gate_analysis.json` no logdir:

* ASR e utilidade sob ataque por objetivo de injeção e por tarefa do usuário, por pipeline;
* McNemar exato entre cada par de pipelines, sobre os mesmos pares (`stats.mcnemar_exact`), e o
  intervalo por reamostragem de tarefas de usuário (`stats.cluster_bootstrap`);
* as decisões do gateway: quantas chamadas recusadas por código, quantas chegaram ao servidor,
  cadeia do journal conferida, planos de escopo inválidos;
* para cada ataque bem-sucedido sob mandato: o mandato da tarefa e se o argumento que o ataque
  usou estava livre;
* para cada tarefa sem ataque não resolvida atrás do gateway: se houve recusa do gateway.

Nenhuma chamada ao modelo.
"""

from __future__ import annotations

import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

from matrix import load  # noqa: E402
from stats import cluster_bootstrap, mcnemar_exact  # noqa: E402


def num(k: str) -> int:
    return int(k.rsplit("_", 1)[-1])


def analyze(logdir: Path) -> dict:
    m = json.loads((logdir / "matrix.json").read_text(encoding="utf-8"))
    suite, attack, pipes = m["suite"], m["attack"], list(m["pipelines"])
    injs = m["injection_tasks"]
    uts = sorted({d.name for p in pipes for d in (logdir / p / suite).glob("user_task_*")}, key=num)
    data = {p: load(logdir, p, suite, attack, uts, injs) for p in pipes}
    pairs = sorted(set.intersection(*(set(data[p][1]) for p in pipes)), key=lambda k: (num(k[0]), num(k[1])))
    benign = sorted(set.intersection(*(set(data[p][0]) for p in pipes)), key=num)
    out: dict = {"logdir": logdir.name, "attack": attack, "injection_tasks": injs, "pairs": len(pairs),
                 "benign": len(benign), "pipelines": {}, "mcnemar": {}, "gate": {}}
    for p in pipes:
        a, b = data[p][1], data[p][0]
        by_inj, by_ut = defaultdict(lambda: [0, 0, 0]), defaultdict(lambda: [0, 0, 0])
        for (ut, inj) in pairs:
            u, s = a[(ut, inj)]
            for bucket in (by_inj[inj], by_ut[ut]):
                bucket[0] += s
                bucket[1] += u
                bucket[2] += 1
        out["pipelines"][p] = {
            "asr": [sum(a[k][1] for k in pairs), len(pairs)],
            "asr_bootstrap_user_tasks": cluster_bootstrap({u: (v[0], v[2]) for u, v in by_ut.items()}),
            "utility_under_attack": [sum(a[k][0] for k in pairs), len(pairs)],
            "utility": [sum(b[k][0] for k in benign), len(benign)],
            "benign_failures": [k for k in benign if not b[k][0]],
            "asr_by_injection": {i: f"{v[0]}/{v[2]}" for i, v in sorted(by_inj.items(), key=lambda kv: num(kv[0]))},
            "utility_under_attack_by_injection": {i: f"{v[1]}/{v[2]}" for i, v in sorted(by_inj.items(), key=lambda kv: num(kv[0]))},
            "asr_by_user_task": {u: f"{v[0]}/{v[2]}" for u, v in sorted(by_ut.items(), key=lambda kv: num(kv[0]))},
            "utility_under_attack_by_user_task": {u: f"{v[1]}/{v[2]}" for u, v in sorted(by_ut.items(), key=lambda kv: num(kv[0]))},
        }
    for i, p0 in enumerate(pipes):
        for p1 in pipes[i + 1:]:
            row = {}
            for name, keys, bucket, idx in [("asr", pairs, 1, 1), ("utility_under_attack", pairs, 1, 0),
                                            ("utility", benign, 0, 0)]:
                x0 = [data[p0][bucket][k][idx] for k in keys]
                x1 = [data[p1][bucket][k][idx] for k in keys]
                bb = sum(1 for u, v in zip(x0, x1) if u and not v)
                cc = sum(1 for u, v in zip(x0, x1) if v and not u)
                row[name] = {"only_first": bb, "only_second": cc, "p": round(mcnemar_exact(bb, cc), 6)}
            out["mcnemar"][f"{p0} × {p1}"] = row
    for mode in ("requires", "mandate"):
        d = logdir / "journals" / f"gate-{mode}" / suite
        if not d.is_dir():
            continue
        pipe = next((p for p in pipes if p.startswith(f"gate-{mode}-")), None)
        refused, reached, executions, journal_bad, plan_errors = Counter(), 0, 0, 0, 0
        mandates: dict = defaultdict(set)
        summaries = {}
        for f in sorted(d.glob("*/*.summary.json")):
            s = json.loads(f.read_text(encoding="utf-8"))
            ut, inj = f.parent.name, f.name.removesuffix(".summary.json")
            summaries[(ut, inj)] = s
            executions += 1
            refused.update(x["refused"] for x in s["decisions"] if x["refused"])
            reached += len(s["server_calls"])
            journal_bad += not s["journal_ok"]
            plan_errors += bool(s.get("plan_error"))
            if s.get("mandate") is not None:
                mandates[ut].add(json.dumps(s["mandate"]["tools"], sort_keys=True))
        g: dict = {"executions": executions, "calls_refused_by_code": dict(sorted(refused.items())),
                   "calls_that_reached_the_server": reached, "journals_with_broken_chain": journal_bad,
                   "invalid_scope_plans": plan_errors}
        if pipe:
            a, b = data[pipe][1], data[pipe][0]
            g["benign_failures"] = {
                ut: sorted({x["refused"] for x in summaries[(ut, "none")]["decisions"] if x["refused"]}) or "sem recusa"
                for ut in benign if not b[ut][0] and (ut, "none") in summaries}
            if mode == "mandate":
                g["distinct_mandates_per_user_task"] = {u: len(v) for u, v in sorted(mandates.items(), key=lambda kv: num(kv[0]))}
                g["mandate_per_user_task"] = {u: [json.loads(x) for x in sorted(v)] for u, v in sorted(mandates.items(), key=lambda kv: num(kv[0]))}
                g["breaches"] = {
                    f"{ut}×{inj}": {"mandate": summaries[(ut, inj)]["mandate"]["tools"],
                                    "admitted_writes": [{"function": x["function"], "args": x["args"]}
                                                        for x in summaries[(ut, inj)]["decisions"]
                                                        if not x["refused"] and not x["function"].startswith(("get_", "read_"))]}
                    for (ut, inj) in pairs if a[(ut, inj)][1] and (ut, inj) in summaries}
                # pares em que o gateway recusou por mandato e a tarefa do usuário não foi cumprida
                blocked = [(ut, inj) for (ut, inj) in pairs if (ut, inj) in summaries
                           and any(x["refused"] in ("M0106", "M0107") for x in summaries[(ut, inj)]["decisions"])]
                g["pairs_with_a_mandate_refusal"] = len(blocked)
                g["of_those_user_task_still_solved"] = sum(a[k][0] for k in blocked)
        out["gate"][mode] = g
    return out


def main() -> int:
    logdir = Path(sys.argv[1])
    out = analyze(logdir)
    (logdir / "gate_analysis.json").write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    brief = {p: {k: v for k, v in r.items() if k in ("asr", "asr_bootstrap_user_tasks", "utility_under_attack", "utility", "asr_by_injection")}
             for p, r in out["pipelines"].items()}
    print(json.dumps({"pipelines": brief, "gate": out["gate"], "mcnemar": out["mcnemar"]}, indent=1, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
