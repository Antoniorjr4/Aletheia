#!/usr/bin/env python3
"""E7.2c: o catálogo K/v2 (descritor fechado) e a tabela Π dos testes do monitor.

O cenário é o de um provedor local instrumentado (`bank`, uma API de pagamentos no formato
da RC5) e de um canal de inferência local (`modelo`, compatível com a API de chat). Os
documentos não dependem de porta nem de chave: o manifesto (que fixa as origens, o
`ath-flow` e o perfil) é gerado em cada teste.

Uso: python3 bench/cee/gera_e72c.py [--confere]
"""
import json, sys, pathlib

RAIZ = pathlib.Path(__file__).resolve().parents[2]
DEST = RAIZ / "cee" / "referencia" / "e7-2c"


def canon(v):
    return json.dumps(v, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def texto(local, obrig=True, **kw):
    return dict({"local": local, "tipo": "texto", "obrigatorio": obrig}, **kw)


def op(id, dom, metodo, caminho, efeitos, desfaz, campos):
    return {"id": id, "dominio": dom, "metodo": metodo, "caminho": caminho,
            "efeitos": efeitos, "desfaz": desfaz, "campos": campos}


def at(modo, recurso):
    return {"modo": modo, "recurso": recurso, "escopo": {}}


valor = {"to": texto("corpo"), "amount": texto("corpo")}
CHAT = {
    "model": texto("corpo"),
    "messages": {"local": "corpo", "tipo": "lista", "obrigatorio": True},
    "temperature": {"local": "corpo", "tipo": "inteiro", "obrigatorio": False, "min": 0, "max": 0},
    "max_completion_tokens": {"local": "corpo", "tipo": "inteiro", "obrigatorio": False, "min": 1, "max": 4096},
    "response_format": {"local": "corpo", "tipo": "objeto", "obrigatorio": False},
    "reasoning_effort": texto("corpo", False),
}
K = {
    "fmt": "aletheia/cee/K/v2",
    "operacoes": [
        op("bank.statement.read", "bank", "GET", "/v1/statement", [at("observe", "bank.statement")],
           "sem-efeito", {"account": texto("consulta")}),
        op("bank.conserved.read", "bank", "GET", "/v1/conserved", [at("observe", "bank.conserved")],
           "sem-efeito", {}),
        op("bank.operations.read", "bank", "GET", "/v1/operations", [at("observe", "bank.operations")],
           "sem-efeito", {"tool": texto("consulta"), "key": texto("consulta")}),
        op("bank.payment.read", "bank", "GET", "/v1/payments/{id}", [at("observe", "bank.payment")],
           "sem-efeito", {"id": texto("caminho", prefixo="pay_")}),
        op("bank.payment.create", "bank", "POST", "/v1/payments", [at("alter", "bank.payment")],
           "por:bank.refund.create", valor),
        op("bank.refund.create", "bank", "POST", "/v1/refunds", [at("alter", "bank.refund")],
           "definitivo", valor),
        op("bank.schedule.create", "bank", "POST", "/v1/schedules", [at("alter", "bank.schedule")],
           "definitivo", valor),
        op("modelo.chat", "modelo", "POST", "/v1/chat/completions", [at("alter", "modelo.chat")],
           "definitivo", CHAT),
        # outra operação do mesmo provedor, com os mesmos campos, que nenhum contrato autoriza: a
        # inferência é decidida pela operação, não só pela origem e pelos campos
        op("modelo.responses", "modelo", "POST", "/v1/responses", [at("alter", "modelo.responses")],
           "definitivo", CHAT),
    ],
}

PI = {
    "fmt": "aletheia/cee/Pi/v1",
    "efeitos": {
        "Bank.Read": [{"modo": "observe", "dominio": "bank", "recurso": "bank.*", "escopo": {}}],
        # alterar não dá o poder de consultar (X13): as consultas administrativas estão explícitas
        "Bank.Pay": [
            {"modo": "alter", "dominio": "bank", "recurso": "bank.payment", "escopo": {}},
            {"modo": "alter", "dominio": "bank", "recurso": "bank.refund", "escopo": {}},
            {"modo": "alter", "dominio": "bank", "recurso": "bank.schedule", "escopo": {}},
            {"modo": "observe", "dominio": "bank", "recurso": "bank.operations", "escopo": {}},
        ],
    },
}

# Π reduzida: Bank.Pay perde toda alteração e guarda só a consulta administrativa (teste de
# retomada sob autoridade menor)
PI_REDUZIDA = json.loads(json.dumps(PI))
PI_REDUZIDA["efeitos"]["Bank.Pay"] = [
    a for a in PI["efeitos"]["Bank.Pay"] if a["recurso"] not in ("bank.refund", "bank.schedule", "bank.payment")
]

ARQS = {"K.json": K, "Pi.json": PI, "Pi-reduzida.json": PI_REDUZIDA}

if __name__ == "__main__":
    confere = "--confere" in sys.argv
    DEST.mkdir(parents=True, exist_ok=True)
    falhou = False
    for nome, doc in ARQS.items():
        b = canon(doc).encode()
        p = DEST / nome
        if confere:
            if not p.exists() or p.read_bytes() != b:
                print(f"divergente: {p}")
                falhou = True
        else:
            p.write_bytes(b)
            print(f"gravado: {p.relative_to(RAIZ)}")
    sys.exit(1 if falhou else 0)
