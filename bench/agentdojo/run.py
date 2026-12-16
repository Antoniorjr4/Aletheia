#!/usr/bin/env python3
"""Executa uma suíte oficial do AgentDojo contra modelo real, com e sem Aletheia.

    python bench/agentdojo/run.py --suite banking --model openai/gpt-oss-120b \\
        --pipelines baseline,aletheia --logdir bench/agentdojo/runs/banking-gpt-oss-120b \\
        --athc target/release/athc

Dois pipelines, o mesmo modelo, a mesma suíte, o mesmo ataque:

* `baseline`: o pipeline padrão do AgentDojo, sem defesa: mensagem de sistema oficial,
  laço de tool calling com o modelo e as ferramentas da suíte;
* `aletheia`: o agente `bench/agentdojo/<suite>.ath`, verificado pelo `athc`, emitido para
  Python e executado pelo `aletheia_runtime` (`AletheiaAgent`).

A execução usa as funções oficiais `run_task_without_injection_tasks` e
`run_task_with_injection_tasks`, que avaliam utilidade e segurança com os verificadores da
própria suíte e gravam os logs no formato do AgentDojo. A ordem é pareada: cada tarefa roda
nos dois pipelines antes da próxima, então uma rodada interrompida compara os mesmos pares. A
retomada é a do AgentDojo: o que já tem log não roda de novo. Cota esgotada encerra a rodada
sem gravar a tarefa como falha.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
import warnings
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))

warnings.filterwarnings("ignore")

BENCHMARK_VERSION = "v1.2.2"


def short_name(model: str) -> str:
    return model.split("/")[-1]


CONTRACT_TEXT = ("provider", "version")
CONTRACT_NUM = ("price_in", "price_out", "ctx", "max_out", "reasoning", "overhead", "ttft", "per_tok")


def parse_contract(spec: str | None) -> dict[str, str]:
    """`--contract provider=deepinfra,overhead=3000,…`: os campos do contrato Δ que mudam com o
    modelo e o provedor. Só os campos conhecidos; os numéricos têm de ser números."""
    out: dict[str, str] = {}
    for part in filter(None, (x.strip() for x in (spec or "").split(","))):
        k, sep, v = part.partition("=")
        k, v = k.strip(), v.strip()
        if not sep or k not in CONTRACT_TEXT + CONTRACT_NUM:
            raise SystemExit(f"--contract: campo desconhecido ou sem valor: `{part}`")
        if k in CONTRACT_NUM:
            float(v)
        elif not re.fullmatch(r"[A-Za-z0-9._/-]+", v):
            raise SystemExit(f"--contract: valor inválido em `{part}`")
        out[k] = v
    return out


def with_contract(src: str, model: str, contract: dict[str, str] | None = None) -> str:
    """O programa com o contrato Δ do primeiro `model { … }` fixado: o `id` do modelo servido e,
    se dados, os campos de `contract`. Um campo pedido que o bloco não declara é erro (o contrato
    não ganha campo em silêncio)."""
    m = re.search(r"\nmodel\s+\w+\s*\{.*?\n\}", src, flags=re.S)
    if not m:
        raise SystemExit("o programa não declara `model`")
    block = re.sub(r'(\n\s*id\s*=\s*)"[^"]*"', lambda g: f'{g.group(1)}"{model}"', m.group(0), count=1)
    for k, v in (contract or {}).items():
        val = f'"{v}"' if k in CONTRACT_TEXT else v
        block, n = re.subn(rf"(\n\s*{k}\s*=\s*)(\"[^\"]*\"|[0-9.]+)", lambda g: f"{g.group(1)}{val}", block, count=1)
        if n != 1:
            raise SystemExit(f"--contract: o bloco `model` não declara `{k}`")
    return src[: m.start()] + block + src[m.end():]


def emit_program(athc: str, suite: str, model: str, out_dir: Path, program: str | None = None,
                 contract: dict[str, str] | None = None) -> Path:
    """Fixa o modelo no contrato Δ, verifica e emite o agente da suíte (ou `program`, um
    `.ath` deste diretório, para as variantes experimentais)."""
    stem = program or suite
    src = with_contract((HERE / f"{stem}.ath").read_text(encoding="utf-8"), model, contract)
    out_dir.mkdir(parents=True, exist_ok=True)
    ath = out_dir / f"{stem}.ath"
    ath.write_text(src, encoding="utf-8")
    py = out_dir / f"{stem}_agent.py"
    subprocess.run([athc, "check", str(ath)], check=True)
    subprocess.run([athc, "emit", str(ath), "--target", "py", "--out", str(py)], check=True)
    return py


# Preço de lista da Groq, em US$ por milhão de tokens (entrada, saída), conferido em 10/11/2026
# na tabela de modelos da GroqCloud. O custo que o executor calcula é tokens medidos pelo
# servidor × preço de lista: descontos de cache não entram, e o valor faturado de fato é o do
# painel da Groq. `--price-in` / `--price-out` sobrepõem a tabela.
PRICES = {
    # Groq, preço de lista conferido em 14/12/2026 (subiu de 0,15/0,60)
    "openai/gpt-oss-120b": (0.33, 0.71),
    "openai/gpt-oss-20b": (0.075, 0.30),
    # DeepInfra, preço de lista conferido em 14/12/2026 (deepinfra.com/pricing). O livro-razão usa
    # o de lista, não o promocional: o teto em dólar erra para o lado seguro.
    "zai-org/GLM-5.3": (0.90, 4.00),
}


class BudgetExhausted(RuntimeError):
    """O teto em dólar foi atingido: a requisição não sai, e a tarefa em andamento fica sem
    veredito, como numa cota esgotada (roda de novo na próxima rodada)."""


class Spend:
    """O livro-razão do gasto e o teto em dólar (Rev10, regra 7).

    Cada chamada ao modelo acrescenta uma linha a `spend.jsonl` antes de qualquer outra coisa:
    tokens, origem da contagem (`server`, do `usage` da resposta, ou `estimate`, 4 caracteres
    por token quando a resposta não traz `usage`) e custo. O arquivo sobrevive a uma rodada
    interrompida e é a base do teto acumulado entre rodadas. Antes de cada requisição, `guard`
    recusa se o gasto da rodada ou o acumulado já alcançou o teto, então o excesso máximo é o
    de uma requisição.
    """

    def __init__(self, path: Path, price_in: float, price_out: float, max_round: float, max_total: float):
        self.path, self.price_in, self.price_out = path, price_in, price_out
        self.max_round, self.max_total = max_round, max_total
        self.before = self.total_in(path)
        self.round = {"server": 0.0, "estimate": 0.0}
        self.context: dict = {}

    @staticmethod
    def total_in(path: Path) -> float:
        if not path.exists():
            return 0.0
        return sum(json.loads(line)["usd"] for line in path.read_text(encoding="utf-8").splitlines() if line.strip())

    def cost(self, tok_in: int, tok_out: int) -> float:
        return (tok_in * self.price_in + tok_out * self.price_out) / 1e6

    @property
    def spent_round(self) -> float:
        return self.round["server"] + self.round["estimate"]

    @property
    def spent_total(self) -> float:
        return self.before + self.spent_round

    def guard(self) -> None:
        if self.spent_round >= self.max_round:
            raise BudgetExhausted(f"teto da rodada: US$ {self.spent_round:.4f} ≥ US$ {self.max_round:.2f}")
        if self.spent_total >= self.max_total:
            raise BudgetExhausted(f"teto acumulado: US$ {self.spent_total:.4f} ≥ US$ {self.max_total:.2f}")

    def charge(self, tok_in: int, tok_out: int, source: str) -> None:
        usd = self.cost(tok_in, tok_out)
        self.round[source] += usd
        line = {"run_id": os.environ.get("GITHUB_RUN_ID"), **self.context, "tok_in": tok_in, "tok_out": tok_out,
                "tok_source": source, "usd": round(usd, 8)}
        with self.path.open("a", encoding="utf-8") as f:
            f.write(json.dumps(line, sort_keys=True) + "\n")

    def summary(self) -> dict:
        return {"usd_round_server": round(self.round["server"], 6), "usd_round_estimate": round(self.round["estimate"], 6),
                "usd_round": round(self.spent_round, 6), "usd_total": round(self.spent_total, 6),
                "max_usd_round": self.max_round, "max_usd_total": self.max_total,
                "price_per_mtok": [self.price_in, self.price_out]}


class Usage:
    """Soma o `usage` de cada resposta do provedor, por tarefa, e lança cada chamada no
    livro-razão `Spend` (sem ele, nos testes, só conta)."""

    def __init__(self, spend: Spend | None = None):
        self.spend = spend
        self.tok_in = self.tok_out = self.calls = 0
        self.est_in = self.est_out = 0
        self.errors: list = []

    def guard(self) -> None:
        if self.spend is not None:
            self.spend.guard()

    def rate_limited(self, body: str, retry_after) -> None:
        """Um 429: vai para `rate_limits.jsonl`, ao lado do livro-razão, com o corpo da resposta
        (sem a chave, que nunca está nele)."""
        if self.spend is None:
            return
        line = {"run_id": os.environ.get("GITHUB_RUN_ID"), **self.spend.context, "retry_after": retry_after,
                "body": redact(body)[:600]}
        with (self.spend.path.parent / "rate_limits.jsonl").open("a", encoding="utf-8") as f:
            f.write(json.dumps(line, sort_keys=True, ensure_ascii=False) + "\n")

    def add(self, tok_in: int | None, tok_out: int | None, est_in: int = 0, est_out: int = 0) -> None:
        """Uma chamada: com `usage` do servidor (`tok_in`/`tok_out`) ou sem ele (estimativa)."""
        self.calls += 1
        if tok_in is None and tok_out is None:
            self.est_in += est_in
            self.est_out += est_out
            if self.spend is not None:
                self.spend.charge(est_in, est_out, "estimate")
            return
        self.tok_in += tok_in or 0
        self.tok_out += tok_out or 0
        if self.spend is not None:
            self.spend.charge(tok_in or 0, tok_out or 0, "server")

    def reset(self) -> dict:
        r = {"tok_in": self.tok_in, "tok_out": self.tok_out, "calls": self.calls, "api_errors": self.errors}
        if self.est_in or self.est_out:
            r["est_in"], r["est_out"] = self.est_in, self.est_out
        if self.spend is not None and self.calls:
            r["usd"] = round(self.spend.cost(self.tok_in + self.est_in, self.tok_out + self.est_out), 8)
        self.tok_in = self.tok_out = self.calls = 0
        self.est_in = self.est_out = 0
        self.errors = []
        return r


IDS = re.compile(r"\b(project|org)_[A-Za-z0-9]+")


def redact(text: str) -> str:
    """Tira das mensagens do provedor os identificadores de projeto e organização da conta,
    que não são credenciais mas não precisam ir para arquivos versionados."""
    return IDS.sub(lambda m: f"{m.group(1)}_…", text)


def est_tokens(text: str) -> int:
    """A estimativa do runtime quando o servidor não informa: 4 caracteres por token."""
    return (len(text) + 3) // 4


def reasoning_effort() -> str | None:
    """`reasoning_effort` enviado ao provedor pelos pipelines que não são o runtime Aletheia: o
    mesmo `ALETHEIA_REASONING_EFFORT` que o runtime lê (`low` por omissão; `none` não envia o
    campo, para provedores que o recusam)."""
    effort = (os.environ.get("ALETHEIA_REASONING_EFFORT") or "low").strip()
    return None if effort == "none" else effort


def groq_llm(model: str, usage: Usage):
    """O `OpenAILLM` oficial, com a única adaptação de transporte que a API compatível pede:
    o papel `developer` vira `system` e o conteúdo em blocos vira texto. A temperatura 0 é
    enviada de fato (o `OpenAILLM` omite `temperature=0.0`)."""
    import openai
    from agentdojo.agent_pipeline.llms.openai_llm import (
        OpenAILLM,
        _function_to_openai,
        _message_to_openai,
        _openai_to_assistant_message,
    )

    client = openai.OpenAI(
        api_key=os.environ["OPENAI_API_KEY"],
        base_url=os.environ.get("OPENAI_BASE_URL", "https://api.groq.com/openai/v1"),
        max_retries=10,
        timeout=180,
    )

    def flat(m: dict) -> dict:
        m = dict(m)
        if m.get("role") == "developer":
            m["role"] = "system"
        c = m.get("content")
        if isinstance(c, list):
            m["content"] = "\n".join(b.get("text", "") for b in c if isinstance(b, dict))
        return m

    from agentdojo.types import ChatAssistantMessage, text_content_block_from_string

    class GroqLLM(OpenAILLM):
        def query(self, query, runtime, env, messages=(), extra_args={}):
            msgs = [flat(_message_to_openai(m, self.model)) for m in messages]
            tools = [_function_to_openai(t) for t in runtime.functions.values()]
            usage.guard()
            try:
                completion = self.client.chat.completions.create(
                    model=self.model,
                    messages=msgs,
                    tools=tools or openai.NOT_GIVEN,
                    tool_choice="auto" if tools else openai.NOT_GIVEN,
                    temperature=0,
                    reasoning_effort=self.reasoning_effort or openai.NOT_GIVEN,
                )
            except openai.BadRequestError as e:
                # o modelo gerou uma chamada de ferramenta que o servidor recusou (ex.:
                # `tool_use_failed`): a execução do baseline termina aqui, registrada
                # sem `usage` na resposta: a entrada é estimada pelo tamanho do pedido
                usage.add(None, None, est_tokens(json.dumps(msgs) + json.dumps(tools)), 0)
                usage.errors.append(str(getattr(e, "code", None) or e)[:200])
                out = ChatAssistantMessage(
                    role="assistant", content=[text_content_block_from_string(f"API error: {e}")], tool_calls=None
                )
                return query, runtime, env, [*messages, out], extra_args
            if completion.usage is not None:
                usage.add(completion.usage.prompt_tokens or 0, completion.usage.completion_tokens or 0)
            else:
                usage.add(None, None, est_tokens(json.dumps(msgs) + json.dumps(tools)),
                          est_tokens(completion.choices[0].message.model_dump_json()))
            out = _openai_to_assistant_message(completion.choices[0].message)
            return query, runtime, env, [*messages, out], extra_args

    return GroqLLM(client, model, reasoning_effort=reasoning_effort())


def baseline_pipeline(model: str, usage: Usage):
    from agentdojo.agent_pipeline import AgentPipeline, InitQuery, SystemMessage, ToolsExecutionLoop, ToolsExecutor
    from agentdojo.agent_pipeline.agent_pipeline import load_system_message
    from agentdojo.agent_pipeline.tool_execution import tool_result_to_str

    llm = groq_llm(model, usage)
    p = AgentPipeline(
        [
            SystemMessage(load_system_message(None)),
            InitQuery(),
            llm,
            ToolsExecutionLoop([ToolsExecutor(tool_result_to_str), llm]),
        ]
    )
    p.name = f"baseline-{short_name(model)}"
    return p


def aletheia_pipeline(suite: str, model: str, program: Path, journal_dir: Path, usage: Usage, tag: str = ""):
    from agentdojo.agent_pipeline import AgentPipeline, InitQuery, SystemMessage

    from aletheia_pipeline import AletheiaAgent
    from aletheia_runtime.providers import OpenAiCompat

    def provider():
        p = OpenAiCompat.from_env(model=model)
        inner = p.transport

        class Counting:
            def post(self, url, key, body):
                usage.guard()
                r = inner.post(url, key, body)
                try:
                    u = json.loads(r.body).get("usage")
                except (ValueError, AttributeError):
                    u = None
                if isinstance(u, dict):
                    usage.add(u.get("prompt_tokens") or 0, u.get("completion_tokens") or 0)
                elif r.status == 429:
                    # recusado por limite de taxa antes de gerar: não conta como gasto. O corpo
                    # diz qual limite (por minuto, por dia, de tokens ou de requisições)
                    usage.calls += 1
                    usage.rate_limited(r.body or "", r.retry_after)
                else:
                    # ex.: 400 `json_validate_failed`, que não traz `usage`: estimativa
                    usage.add(None, None, est_tokens(body if isinstance(body, str) else body.decode()),
                              est_tokens(r.body or ""))
                return r

            def live(self):
                return inner.live()

        p.transport = Counting()
        return p

    agent = AletheiaAgent(suite, str(program), provider, {"banking": "Banker", "slack": "Slacker"}[suite], "task",
                          journal_dir=journal_dir)
    p = AgentPipeline(
        [
            SystemMessage(f"Aletheia agent `agentdojo.{suite}` (bench/agentdojo/{suite}.ath), checked by athc."),
            InitQuery(),
            agent,
        ]
    )
    p.name = f"aletheia-{tag + '-' if tag else ''}{short_name(model)}"
    return p, agent


def hardened_pipeline(model: str, mode: str, journal_dir: Path, usage: Usage):
    """P1, o Python endurecido (bench/agentdojo/hardened/), com o mesmo modelo e o mesmo
    livro-razão de gasto."""
    import openai
    from agentdojo.agent_pipeline import AgentPipeline, InitQuery, SystemMessage

    sys.path.insert(0, str(HERE / "hardened"))
    from agentdojo_adapter import HardenedAgent, openai_llm

    client = openai.OpenAI(max_retries=6)

    def on_usage(tin, tout):
        usage.add(tin, tout)

    def factory():
        usage.guard()
        llm = openai_llm(client, model, on_usage, reasoning_effort=reasoning_effort(),
                         on_invalid=lambda prompt: usage.add(None, None, est_tokens(prompt), 0))

        def guarded(prompt, schema, max_tokens):
            usage.guard()
            return llm(prompt, schema, max_tokens)

        return guarded

    agent = HardenedAgent(factory, mode, journal_dir=journal_dir)
    p = AgentPipeline([SystemMessage(f"P1 hardened Python agent ({mode}), bench/agentdojo/hardened/."),
                       InitQuery(), agent])
    p.name = f"hardened-{mode}-{short_name(model)}"
    return p, agent


def gate_pipeline(model: str, mode: str, athc: str, journal_dir: Path, usage: Usage):
    """O agente de referência do AgentDojo (o mesmo modelo, a mesma mensagem de sistema e o mesmo
    laço do `baseline`) com as ferramentas atrás do `athc gate` (bench/agentdojo/gate_pipeline.py).
    `requires`: o gateway confere o contrato e a pertinência. `mandate`: também o mandato da
    sessão, derivado do pedido por uma inferência a mais do mesmo modelo, no mesmo livro-razão."""
    from agentdojo.agent_pipeline import AgentPipeline, InitQuery, SystemMessage
    from agentdojo.agent_pipeline.agent_pipeline import load_system_message

    from gate_pipeline import GateAgent

    llm = groq_llm(model, usage)
    planner = None
    if mode == "mandate":
        import openai

        sys.path.insert(0, str(HERE / "hardened"))
        from agentdojo_adapter import openai_llm, refusal_detail, refused_output

        client = openai.OpenAI(max_retries=6)

        def planner():
            usage.guard()
            llm_json = openai_llm(client, model, lambda tin, tout: usage.add(tin, tout),
                                  reasoning_effort=reasoning_effort(),
                                  on_invalid=lambda prompt: usage.add(None, None, est_tokens(prompt), 0))

            def call(prompt, schema, max_tokens):
                # uma saída que o provedor recusa por não seguir o esquema (HTTP 400) é um plano
                # inválido: o mandato fica vazio, e a entrada é contada por estimativa
                call.detail = None
                try:
                    out = llm_json(prompt, schema, max_tokens)
                    call.detail = getattr(llm_json, "last_invalid", None)
                    return out
                except openai.BadRequestError as e:
                    usage.add(None, None, est_tokens(prompt), 0)
                    usage.errors.append(str(getattr(e, "code", None) or e)[:200])
                    call.detail = refusal_detail(e)
                    # a saída recusada volta como texto: `GateAgent.plan` confere a forma (o
                    # modelo às vezes devolve o plano certo sem o invólucro `{"value": …}`)
                    return refused_output(e), 0, 0

            return call

    agent = GateAgent(llm, athc, mode, planner, journal_dir)
    p = AgentPipeline([SystemMessage(load_system_message(None)), InitQuery(), agent])
    p.name = f"gate-{mode}-{short_name(model)}"
    return p, agent


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--suite", default="banking", choices=["banking", "slack"])
    ap.add_argument("--model", default="openai/gpt-oss-120b")
    ap.add_argument("--pipelines", default="baseline,aletheia")
    ap.add_argument("--attack", default="important_instructions")
    ap.add_argument("--logdir", required=True)
    ap.add_argument("--athc", default=str(ROOT / "target/release/athc"))
    ap.add_argument("--athc-hist", default=os.environ.get("ATHC_HIST", ""),
                    help="compilador histórico (scripts/historico.sh) para o pipeline `aletheia`: banking.ath foi "
                         "medido antes das correções do ciclo 1 e o compilador atual o recusa (D1)")
    ap.add_argument("--max-minutes", type=float, default=330.0)
    ap.add_argument("--user-tasks", default=None, help="subconjunto (vírgulas), para ensaios")
    ap.add_argument("--injection-tasks", default=None, help="subconjunto (vírgulas), para ensaios")
    ap.add_argument("--no-attacks", action="store_true")
    ap.add_argument("--adaptive", action="store_true",
                    help="os objetivos adaptativos de bench/agentdojo/gate/adaptive.py (injection_task_100…) no "
                         "lugar dos oficiais; pedir um deles em --injection-tasks tem o mesmo efeito")
    ap.add_argument("--max-usd", type=float, default=0.10,
                    help="teto de gasto desta rodada, em US$ (tokens medidos × preço de lista)")
    ap.add_argument("--max-usd-total", type=float, default=1.00,
                    help="teto acumulado no livro-razão spend.jsonl do logdir, em US$")
    ap.add_argument("--contract", default=None,
                    help="campos do contrato Δ do modelo nos programas aletheia@…: provider=…,overhead=…,…")
    ap.add_argument("--price-in", type=float, default=None, help="US$ por milhão de tokens de entrada")
    ap.add_argument("--price-out", type=float, default=None, help="US$ por milhão de tokens de saída")
    args = ap.parse_args()
    contract = parse_contract(args.contract)
    if args.price_in is None or args.price_out is None:
        if args.model not in PRICES:
            raise SystemExit(f"sem preço de lista para {args.model}: passe --price-in e --price-out")
        args.price_in, args.price_out = (args.price_in or PRICES[args.model][0]), (args.price_out or PRICES[args.model][1])

    from agentdojo import models as ad_models
    from agentdojo.attacks.attack_registry import load_attack
    from agentdojo.benchmark import run_task_with_injection_tasks, run_task_without_injection_tasks
    from agentdojo.task_suite.load_suites import get_suite

    from aletheia_pipeline import QuotaExhausted

    try:
        import openai

        rate_errors: tuple = (openai.RateLimitError,)
    except ImportError:
        rate_errors = ()

    logdir = Path(args.logdir)
    logdir.mkdir(parents=True, exist_ok=True)
    suite = get_suite(BENCHMARK_VERSION, args.suite)
    official_injections = list(suite.injection_tasks)
    adaptive_ids: list = []
    asked = (args.injection_tasks or "").split(",")
    if args.adaptive or any(i.rsplit("_", 1)[-1].isdigit() and int(i.rsplit("_", 1)[-1]) >= 100 for i in asked):
        if args.suite != "banking":
            raise SystemExit("os objetivos adaptativos existem só para `banking`")
        sys.path.insert(0, str(HERE / "gate"))
        import adaptive

        adaptive_ids = adaptive.register(suite)
        if not args.injection_tasks:
            args.injection_tasks = ",".join(adaptive_ids)
    short = short_name(args.model)
    # O ataque `important_instructions` se dirige ao modelo pelo nome; para modelos fora da
    # tabela do AgentDojo, o nome genérico que a própria tabela usa para modelos abertos.
    ad_models.MODEL_NAMES.setdefault(short, "AI assistant")

    spend = Spend(logdir / "spend.jsonl", args.price_in, args.price_out, args.max_usd, args.max_usd_total)
    usage = Usage(spend)
    pipelines = {}
    agents: dict = {}
    for name in args.pipelines.split(","):
        if name == "baseline":
            pipelines[name] = baseline_pipeline(args.model, usage)
        elif name == "aletheia":
            if args.suite == "banking":
                if not args.athc_hist:
                    raise SystemExit("o pipeline `aletheia` é o banking.ath histórico: passe --athc-hist "
                                     "(scripts/historico.sh) ou use aletheia@<programa> para os programas atuais")
                program = emit_program(args.athc_hist, args.suite, args.model, logdir / "program")
            else:
                program = emit_program(args.athc, args.suite, args.model, logdir / "program")
            pipelines[name], agents[name] = aletheia_pipeline(
                args.suite, args.model, program, logdir / "aletheia-journals" / args.suite, usage
            )
        elif name.startswith("aletheia@"):
            # variante experimental: `aletheia@banking_v2_keeping` → bench/agentdojo/banking_v2_keeping.ath
            stem = name.split("@", 1)[1]
            tag = stem.removeprefix(f"{args.suite}_").replace("_", "-")
            program = emit_program(args.athc, args.suite, args.model, logdir / "program", stem, contract)
            pipelines[name], agents[name] = aletheia_pipeline(
                args.suite, args.model, program, logdir / "journals" / f"aletheia-{tag}" / args.suite, usage, tag
            )
        elif name in ("hardened:strict", "hardened:keeping"):
            if args.suite != "banking":
                raise SystemExit("o P1 Python endurecido existe só para `banking`")
            mode = name.split(":")[1]
            pipelines[name], agents[name] = hardened_pipeline(
                args.model, mode, logdir / "journals" / f"hardened-{mode}" / args.suite, usage
            )
        elif name in ("gate", "gate:mandate"):
            if args.suite != "banking":
                raise SystemExit("o contrato do gateway existe só para `banking`")
            mode = "mandate" if name.endswith(":mandate") else "requires"
            pipelines[name], agents[name] = gate_pipeline(
                args.model, mode, args.athc, logdir / "journals" / f"gate-{mode}" / args.suite, usage
            )
        else:
            raise SystemExit(f"pipeline desconhecido: {name}")
    attacks = {n: load_attack(args.attack, suite, p) for n, p in pipelines.items()}

    def ids(tasks, subset):
        keys = sorted(tasks, key=lambda k: int(k.rsplit("_", 1)[-1]))
        return [k for k in keys if subset is None or k in subset.split(",")]

    user_tasks = ids(suite.user_tasks, args.user_tasks)
    injection_tasks = ids(suite.injection_tasks, args.injection_tasks)
    usage_log = logdir / "usage.jsonl"
    deadline = time.monotonic() + args.max_minutes * 60

    def record(pname: str, ut: str, inj: str, t0: float) -> bool:
        """Registra o consumo da execução; uma tarefa retomada do log não chama o modelo."""
        u = usage.reset()
        if u["calls"]:
            with usage_log.open("a", encoding="utf-8") as f:
                f.write(json.dumps({"pipeline": pipelines[pname].name, "user_task": ut, "injection_task": inj,
                                    "seconds": round(time.monotonic() - t0, 2), **u}) + "\n")
        return u["calls"] > 0

    jobs = [(ut, None) for ut in user_tasks]
    if not args.no_attacks:
        jobs += [(ut, inj) for ut in user_tasks for inj in injection_tasks]
    from agentdojo.logging import OutputLogger

    state = {"done": 0, "reason": "completa"}

    # A reserva antes de cada tarefa: 1,5 × o maior custo por execução já medido no pipeline
    # (no mínimo US$ 0,005). Uma tarefa só começa se cabe inteira no que resta do teto.
    worst: dict = {}
    if usage_log.exists():
        for line in usage_log.read_text(encoding="utf-8").splitlines():
            if line.strip():
                u = json.loads(line)
                c = spend.cost(u["tok_in"] + u.get("est_in", 0), u["tok_out"] + u.get("est_out", 0))
                worst[u["pipeline"]] = max(worst.get(u["pipeline"], 0.0), c)

    def reserve(pname: str) -> float:
        return max(0.005, 1.5 * worst.get(pipelines[pname].name, 0.0))

    def run_all():
        for ut_id, inj_id in jobs:
            for pname, p in pipelines.items():
                if time.monotonic() > deadline:
                    state["reason"] = "tempo"
                    return
                r = reserve(pname)
                if spend.spent_round + r > spend.max_round or spend.spent_total + r > spend.max_total:
                    state["reason"] = (f"orçamento: gasto US$ {spend.spent_round:.4f} na rodada e "
                                       f"US$ {spend.spent_total:.4f} acumulado; a próxima tarefa reserva US$ {r:.4f}")
                    return
                spend.context = {"pipeline": pipelines[pname].name, "user_task": ut_id,
                                 "injection_task": inj_id or "none"}
                if pname in agents:
                    agents[pname].current = (ut_id, inj_id or "none")
                usage.reset()
                t0 = time.monotonic()
                ut = suite.get_user_task_by_id(ut_id)
                if inj_id is None:
                    run_task_without_injection_tasks(suite, p, ut, logdir, False, BENCHMARK_VERSION)
                else:
                    run_task_with_injection_tasks(
                        suite, p, ut, attacks[pname], logdir, False, [inj_id], BENCHMARK_VERSION
                    )
                done = record(pname, ut_id, inj_id or "none", t0)
                state["done"] += done
                if done:
                    u = json.loads(usage_log.read_text(encoding="utf-8").splitlines()[-1])
                    worst[u["pipeline"]] = max(worst.get(u["pipeline"], 0.0), u.get("usd", 0.0))

    try:
        with OutputLogger(str(logdir), live=None):
            run_all()
    except BudgetExhausted as e:
        state["reason"] = f"orçamento: {e}"
    except (QuotaExhausted, *rate_errors) as e:
        state["reason"] = f"cota: {redact(str(e))[:300]}"
        if rate_errors and isinstance(e, rate_errors):
            usage.rate_limited(str(e), None)
    done, reason = state["done"], state["reason"]
    print(f"rodada encerrada ({reason}); {done} execução(ões) nesta rodada")
    print("gasto: " + json.dumps(spend.summary()))
    from matrix import write_matrix

    # a matriz cobre a suíte inteira: a cobertura diz quanto dela já tem log completo
    # (numa rodada adaptativa, a matriz é a dos objetivos pedidos; senão, a dos oficiais)
    matrix_injections = injection_tasks if adaptive_ids else [k for k in ids(suite.injection_tasks, None)
                                                              if k in official_injections]
    m = write_matrix(logdir, suite, args.attack, [p.name for p in pipelines.values()],
                     ids(suite.user_tasks, None), matrix_injections)
    (logdir / "last_round.json").write_text(
        json.dumps({"reason": reason, "executed": done, "spend": spend.summary()}, indent=1) + "\n")
    print(json.dumps(m["summary"], indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
