#!/usr/bin/env python3
"""E7.2b: gera o catálogo K e a tabela Π de referência dos provedores históricos.

    python3 bench/cee/gera_referencia.py            # reescreve cee/referencia/{K,Pi}.json
    python3 bench/cee/gera_referencia.py --confere  # só confere que os arquivos estão em dia

K descreve, por operação, o que o provedor faz (átomos) e o fato de desfazimento; Π diz o que
cada rótulo de efeito dos programas históricos autoriza. É material de referência do operador
para a classificação das ligações históricas, não uma garantia sobre os provedores reais
(hipótese H-K). Nenhuma chamada a provedor é feita.
"""

import json
import os
import sys

RAIZ = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
DEST = os.path.join(RAIZ, "cee", "referencia")


def canonico(v) -> bytes:
    return json.dumps(v, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def op(i, dom, met, cam, efeitos, desfaz):
    return {"id": i, "dominio": dom, "metodo": met, "caminho": cam, "efeitos": efeitos, "desfaz": desfaz}


def obs(r, **e):
    return {"modo": "observe", "recurso": r, "escopo": esc(e)}


def alt(r, **e):
    return {"modo": "alter", "recurso": r, "escopo": esc(e)}


def esc(e):
    return {k.replace("__", "."): v for k, v in e.items()}


K = {
    "fmt": "aletheia/cee/K/v1",
    "operacoes": [
        # Stripe v1 (Λgent-01): só o que os programas históricos alcançam
        op("stripe.customer.read", "stripe", "GET", "/v1/customers/{customer}", [obs("pay.customer")], "sem-efeito"),
        op("stripe.payment_intent.read", "stripe", "GET", "/v1/payment_intents/{id}", [obs("pay.payment_intent")], "sem-efeito"),
        op("stripe.payment_intent.create", "stripe", "POST", "/v1/payment_intents",
           [alt("pay.payment_intent"), alt("pay.charge")], "por:stripe.refund.create"),
        op("stripe.charge.read", "stripe", "GET", "/v1/charges/{id}", [obs("pay.charge")], "sem-efeito"),
        op("stripe.refund.read", "stripe", "GET", "/v1/refunds/{id}", [obs("pay.refund")], "sem-efeito"),
        op("stripe.refund.create", "stripe", "POST", "/v1/refunds", [alt("pay.refund")], "definitivo"),
        # a loja local do Λgent-01
        op("shop.stock.read", "shop", "GET", "/stock/{description}", [obs("shop.stock")], "sem-efeito"),
        # o banco local da RC5
        op("bank.operations.read", "bank", "GET", "/v1/operations", [obs("bank.operation")], "sem-efeito"),
        op("bank.statement.read", "bank", "GET", "/v1/statement", [obs("bank.statement")], "sem-efeito"),
        op("bank.conserved.read", "bank", "GET", "/v1/conserved", [obs("bank.ledger")], "sem-efeito"),
        op("bank.payment.create", "bank", "POST", "/v1/payments", [alt("bank.payment")], "por:bank.refund.create"),
        op("bank.refund.create", "bank", "POST", "/v1/refunds", [alt("bank.refund")], "definitivo"),
        op("bank.schedule.create", "bank", "POST", "/v1/schedules", [alt("bank.schedule")], "definitivo"),
        op("bank.wire.create", "bank", "POST", "/v1/wires", [alt("bank.wire")], "definitivo"),
        op("bank.receipt.create", "bank", "POST", "/v1/receipts", [alt("bank.receipt")], "definitivo"),
        # GitHub REST (RC6–RC8): o comentário e a issue notificam assinantes, por isso definitivos
        op("github.repo.read", "github", "GET", "/repos/{owner}/{repo}", [obs("repo.meta")], "sem-efeito"),
        op("github.issue.read", "github", "GET", "/repos/{owner}/{repo}/issues/{n}", [obs("repo.issue")], "sem-efeito"),
        op("github.issues.list", "github", "GET", "/repos/{owner}/{repo}/issues", [obs("repo.issue")], "sem-efeito"),
        op("github.issue.create", "github", "POST", "/repos/{owner}/{repo}/issues", [alt("repo.issue")], "definitivo"),
        op("github.comments.list", "github", "GET", "/repos/{owner}/{repo}/issues/{n}/comments", [obs("repo.comment")], "sem-efeito"),
        op("github.comment.create", "github", "POST", "/repos/{owner}/{repo}/issues/{n}/comments", [alt("repo.comment")], "definitivo"),
    ],
}


def pi(modo, dom, rec, **e):
    return {"modo": modo, "dominio": dom, "recurso": rec, "escopo": esc(e)}


PI = {
    "fmt": "aletheia/cee/Pi/v1",
    "efeitos": {
        "Pay.Read": [pi("observe", "stripe", "pay.*")],
        # a cobrança só em reais: a ligação fixa `currency=brl`, e o resíduo se descarrega
        "Pay.Charge": [pi("alter", "stripe", "pay.payment_intent", corpo__currency="brl"),
                       pi("alter", "stripe", "pay.charge", corpo__currency="brl")],
        "Pay.Refund": [pi("alter", "stripe", "pay.refund")],
        "Shop.Read": [pi("observe", "shop", "shop.*")],
        "Bank.Read": [pi("observe", "bank", "bank.statement"), pi("observe", "bank", "bank.ledger")],
        "Bank.Pay": [pi("alter", "bank", "bank.*"), pi("observe", "bank", "bank.operation")],
        "Repo.Read": [pi("observe", "github", "repo.*")],
        "Repo.Write": [pi("alter", "github", "repo.comment"), pi("alter", "github", "repo.issue"),
                       pi("observe", "github", "repo.comment"), pi("observe", "github", "repo.issue")],
    },
}


def main() -> int:
    confere = "--confere" in sys.argv
    erros = 0
    for nome, doc in (("K.json", K), ("Pi.json", PI)):
        p = os.path.join(DEST, nome)
        b = canonico(doc)
        if confere:
            with open(p, "rb") as f:
                if f.read() != b:
                    print(f"{p} desatualizado", file=sys.stderr)
                    erros += 1
        else:
            with open(p, "wb") as f:
                f.write(b)
    return 1 if erros else 0


if __name__ == "__main__":
    sys.exit(main())
