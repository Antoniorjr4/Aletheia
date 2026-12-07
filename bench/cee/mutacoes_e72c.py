#!/usr/bin/env python3
"""E7.2c: teste de mutação dirigido do monitor de referência.

    ATH_FLOW=<ath-flow> python3 bench/cee/mutacoes_e72c.py [--out ARQUIVO.json] [--so E01 ...]

Cada mutante enfraquece **uma** regra do monitor (`ath-cee/src/monitor.rs`, o descritor em
`matcher.rs`), do executor (`arx/src/cee.rs`, `arx/src/bind.rs`) ou da partida
(`athc/src/cee_exec.rs`, `athc/src/main.rs`). Para cada um: aplica a troca (o original tem de
ocorrer exatamente uma vez), roda as suítes da E7.2c (`ath-cee` inteira, os testes `cee::` do
`arx` e `athc --test e7_2c`) e restaura o arquivo. Morto: alguma suíte falha. Vivo: buraco nos
testes, ou mutante classificado (`classe`: `equivalente`, sem comportamento observável distinto;
`redundante`, a regra é garantida também por outra verificação, nomeada; `lacuna`, a propriedade
não é validável por estes testes e fica como limite declarado), e então o relatório diz por quê.
Um mutante classificado que morre também é relatado (a classificação ficou velha). Os testes de ponta a ponta exigem `ATH_FLOW` (o binário que o manifesto fixa).

Não altera nada de forma permanente: o arquivo é restaurado mesmo com interrupção.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time

RAIZ = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
CEE = "crates/ath-cee/src/"
ARX = "crates/arx/src/"
ATHC = "crates/athc/src/"

SUITES = [
    ["cargo", "test", "-q", "-p", "ath-cee"],
    ["cargo", "test", "-q", "-p", "arx", "--lib", "cee::"],
    ["cargo", "test", "-q", "-p", "athc", "--test", "e7_2c"],
]

# (id, arquivo, original, mutado, regra, classificação: None ou (classe, justificativa))
MUTANTES = [
    # --- o monitor puro
    ("E01", CEE + "monitor.rs", "if d.contexto != self.ctx_hash {", "if false {", "decisão de outro contexto", None),
    ("E02", CEE + "monitor.rs", "if self.pendentes.remove(&d.n).as_deref() != Some(d.resumo.as_str()) {",
     "if self.pendentes.remove(&d.n).is_some() && false {", "decisão já usada",
     None),
    ("E03", CEE + "monitor.rs", "if let Err(e) = self.diario.grava(&tentativa) {", "if let Err(e) = Ok::<(), String>(()) {", "tentativa gravada antes do envio", None),
    ("E04", CEE + "monitor.rs", "        if let Err(e) = self.vigencia.confere() {\n            return Err(self.para(e));",
     "        if let Err(e) = Ok::<(), String>(()) {\n            return Err(self.para(e));", "vigência a cada decisão", None),
    ("E18", CEE + "monitor.rs", "        if let Err(e) = self.vigencia.confere() {\n            let _ = self.diario.grava(",
     "        if let Err(e) = Ok::<(), String>(()) {\n            let _ = self.diario.grava(", "vigência no ponto da emissão (entre autoriza e emite)", None),
    ("E05", CEE + "monitor.rs", "Some(o) if Some(o) == op.as_ref() => {}", "Some(_) => {}", "operação admitida na partida", None),
    ("E06", CEE + "monitor.rs", "match self.admitidas.get(&chave) {", "match self.admitidas.get(&chave).or(op.as_ref()) {", "emissão não admitida na partida", None),
    ("E07", CEE + "monitor.rs", "(&a, &self.original) {", "(&a, &None::<Original>) {", "autoridade original na recuperação", None),
    ("E08", CEE + "monitor.rs", "if let Err(m) = confere_descritor(&o, &r) {", "if let Err(m) = Ok::<(), String>(()) {", "descritor fechado", None),
    ("E09", CEE + "monitor.rs", "if modelo != Some(am.modelo.as_str()) {", "if false {", "modelo da inferência", None),
    ("E10", CEE + "monitor.rs", "if man.dominios.get(&am.dominio) != Some(r.origem()) {", "if false {", "origem da inferência",
     ("redundante", "o decisor (`matcher::decide`, chamado antes em `decide_em`) já recusa a inferência para outra origem pelo `modelos` do manifesto; a conferência do monitor repete a regra")),
    ("E11", CEE + "monitor.rs", "Resolucao::Unica(o) if o.id == am.operacao => {}", "Resolucao::Unica(_) => {}", "operação da inferência", None),
    ("E12", CEE + "monitor.rs", "            return Err(format!(\"monitor parado: {p}\"));\n        }\n        if let Err(e) = self.vigencia",
     "            let _ = p;\n        }\n        if let Err(e) = self.vigencia", "monitor parado não decide", None),
    ("E13", CEE + "monitor.rs", "if !k.descrito() {", "if false {", "K/v2 exigido", None),
    ("E14", CEE + "monitor.rs", "if man.execucao == Execucao::CertificadoSc {", "if false {", "certificado+sc sem segregação",
     ("redundante", "a partida (`cee_exec::abre`) recusa o perfil antes, e o `config` recusa `--cee certificado+sc`; o monitor repete a recusa, que só seria a única barreira para um embutidor que construísse o monitor sem a partida")),
    ("E15", CEE + "monitor.rs", "if !juizo.certificado() {", "if false {", "juízo certificado exigido", None),
    ("E16", CEE + "monitor.rs", "if man.politica.is_none() {", "if false {", "manifesto v2 exigido", None),
    ("E17", CEE + "monitor.rs", "                        if let Err(m) = confere_descritor(o0, &r) {", "                        if let Err(m) = Ok::<(), String>(()) {", "descritor do catálogo original (revisão, achado 6)", None),
    ("E25", CEE + "matcher.rs", "            if v.chars().any(|c| c.is_control()) {", "            if false {", "cabeçalho com controle (revisão, achado 15)", None),
    # --- o descritor
    ("E20", CEE + "matcher.rs", "            return Err(format!(\"campo `{nome}` fora do descritor de `{}`\", o.id));",
     "            continue;", "campo fora do descritor", None),
    ("E21", CEE + "matcher.rs", "            return Err(format!(\"campo obrigatório `{nome}` ausente\"));", "            let _ = nome;", "campo obrigatório", None),
    ("E22", CEE + "matcher.rs", "if c.min.is_some_and(|m| n < m) || c.max.is_some_and(|m| n > m) {", "if false {", "limites inteiros", None),
    ("E23", CEE + "matcher.rs", "            if !t.starts_with(p.as_str()) {", "            if false {", "prefixo de parâmetro", None),
    ("E24", CEE + "matcher.rs", "            _ => return Err(format!(\"campo `{nome}` com valor de outro tipo\")),", "            _ => v.clone(),", "tipo do campo", None),
    # --- o executor
    ("A01", ARX + "cee.rs", ".max_redirects(0)", ".max_redirects(10)", "sem redirecionamento", None),
    ("A02", ARX + "cee.rs", "        .proxy(None)\n", "", "sem proxy do ambiente", None),
    ("A03", ARX + "cee.rs", "        .user_agent(\"\")\n", "", "sem User-Agent automático", None),
    ("A04", ARX + "cee.rs", "} else if e.vigente != m.hash || !vigente_valido(&e) {", "} else if false {", "revogação relida em execução", None),
    ("A05", ARX + "cee.rs", "Some(r) if revogacao_fresca(r, p, agora) => Ok(()),", "Some(_) => Ok(()),", "frescor da revogação", None),
    ("A06", ARX + "cee.rs", "        if let Some(s) = atual {\n            if agora < s.instante {",
     "        if let Some(s) = atual {\n            if agora < s.instante && false {", "relógio que recua (partida)", None),
    ("A07", ARX + "cee.rs", "crate::lock::exclusive(&trava, true).map_err(|e| format!(\"trava do estado: {e}\"))?;", "let _ = &trava;", "trava do estado", None),
    ("A08", ARX + "cee.rs", "            .and_then(|_| self.f.sync_data())\n", "", "fsync do diário",
     ("lacuna", "lacuna de validação de durabilidade, não mutante equivalente: sem o fsync, uma queda do sistema operacional (não do processo) pode perder registros já confirmados; os testes matam processos, não o sistema, e por isso não distinguem; validar exige injeção de falha no armazenamento (por exemplo, dm-flakey ou um sistema de arquivos que descarta o cache), fora do escopo da E7.2c")),
    ("A09", ARX + "cee.rs", "                || v.campo(\"ant\").and_then(Valor::texto) != Some(ant.as_str())\n", "\n", "encadeamento do diário", None),
    ("A10", ARX + "cee.rs", "if !bytes.is_empty() && !bytes.ends_with(b\"\\n\") {", "if false {", "linha incompleta do diário", None),
    ("A11", ARX + "cee.rs", "    if canonico::hash_dominio(ROTULO_ESTADO, canonico::serializa(&Valor::Objeto(sem)).as_bytes()) != soma {",
     "    if false {", "soma do estado", None),
    ("A12", ARX + "cee.rs", "Some(n) => match self.segredos.iter().find(|(k, _)| k == n) {", "Some(_n) => match self.segredos.iter().next() {", "credencial pelo nome do manifesto", None),
    ("A13", ARX + "cee.rs", "    if elo0 > 0 && !revs.iter().any(|r| r.n == elo0 && r.hash == e.cabeca) {\n        return Err(\"a cadeia de revogação não contém o último elo aceito\".into());\n    }\n    for r in revs.iter().filter(|r| r.n > elo0) {\n        e = admite_revogacao",
     "    for r in revs.iter().filter(|r| r.n > elo0) {\n        e = admite_revogacao", "cadeia com o último elo aceito", None),
    ("A16", ARX + "cee.rs", "            Ok(EstadoP { e, instante })\n        })?;\n        veredito",
     "            veredito.clone()?;\n            Ok(EstadoP { e, instante })\n        })?;\n        veredito",
     "revogação que para a execução persistida antes do julgamento (em execução)", None),
    ("A18", ARX + "cee.rs", "let instante = if veredito.is_ok() { agora.max(s.instante) } else { s.instante };",
     "let instante = agora.max(s.instante);", "instante só avança com a vigência admitida (revisão focalizada, achado 1)", None),
    ("A19", ARX + "cee.rs", "        Ok(EstadoP { e: avanca_cadeia(&s.e, revs, chave)?, instante: s.instante })",
     "        Ok(EstadoP { e: avanca_cadeia(&s.e, revs, chave)?, instante: s.instante + 1_000_000 })",
     "a incorporação da cadeia não grava instante (revisão focalizada, achado 1)", None),
    # --- CTO-01 e CTO-02 (diretriz de 07/12/2026, 14:30)
    ("A20", ARX + "cee.rs", "            let e = avanca_cadeia(&s.e, &revs, &m.chave)?;\n            let agora = relogio();\n            veredito = if agora < s.instante {",
     "            let agora = relogio();\n            if agora < s.instante {\n                return Err(\"recuo\".into());\n            }\n            let e = avanca_cadeia(&s.e, &revs, &m.chave)?;\n            veredito = if false {",
     "recuo do relógio julgado antes do avanço da cadeia (CTO-01, como em 606f979)", None),
    ("A21", ARX + "cee.rs", "        let m = &self.manifesto;\n        let p = m.politica.clone().ok_or(\"manifesto sem política\")?;",
     "        let m = &self.manifesto;\n        if (self.relogio)() > m.valido_ate {\n            return Err(\"manifesto fora da validade\".into());\n        }\n        let p = m.politica.clone().ok_or(\"manifesto sem política\")?;",
     "validade do manifesto julgada antes do avanço da cadeia (CTO-01, como em 606f979)", None),
    ("A22", ARX + "cee.rs", "        let mut veredito: Result<(), String> = Ok(());\n        self.armazem.atualiza(&m.implantacao, &m.chave, |atual| {\n            let s = atual.ok_or(\"estado perdido durante a execução\")?;\n            let revs = le_revogacoes(revogacao, &m.chave)?;\n",
     "        let revs = le_revogacoes(revogacao, &m.chave)?;\n        let mut veredito: Result<(), String> = Ok(());\n        self.armazem.atualiza(&m.implantacao, &m.chave, |atual| {\n            let s = atual.ok_or(\"estado perdido durante a execução\")?;\n",
     "cadeia lida fora da seção crítica (CTO-02, como em 606f979)", None),
    ("A23", ARX + "cee.rs", "            let revs = le_revogacoes(revogacao, &m.chave)?;\n            // a cadeia primeiro, sem relógio (CTO-01)\n            let e = avanca_cadeia(&s.e, &revs, &m.chave)?;\n            let agora = relogio();\n",
     "            let agora = relogio();\n            let revs = le_revogacoes(revogacao, &m.chave)?;\n            // a cadeia primeiro, sem relógio (CTO-01)\n            let e = avanca_cadeia(&s.e, &revs, &m.chave)?;\n",
     "relógio lido antes da cadeia (CTO-02: o ponto de linearização é a leitura da cadeia)", None),
    ("A17", ARX + "cee.rs", "    if partida == Partida::Retomada {\n        incorpora_revogacoes(a, &m.chave, revs)?;",
     "    if false {\n        incorpora_revogacoes(a, &m.chave, revs)?;", "revogação persistida mesmo com a partida recusada", None),
    ("A14", ARX + "cee.rs", "        \"DELETE\" => com_cabecalhos!(agent.delete(&fio.url)).force_send_body().send(&fio.corpo[..]),", "        \"DELETE\" => com_cabecalhos!(agent.delete(&fio.url)).call(),", "DELETE leva o corpo decidido (revisão, achado 1)", None),
    ("A15", ARX + "cee.rs", "        crate::lock::exclusive(&f, false).map_err(|e| {", "        Ok::<(), std::io::Error>(()).map_err(|e| {", "um escritor por diário (revisão, achado 4)", None),
    ("B01", ARX + "bind.rs", "        if (300..400).contains(&out.0) {", "        if false {", "3xx não é sucesso", None),
    ("B02", ARX + "bind.rs", "        if self.gov.is_some() && (self.mcp_tools.contains_key(tool) || !self.tools.contains_key(tool)) {",
     "        if false {", "ferramenta sem ligação governada",
     ("redundante", "a CEE-S, refeita na partida (C03 a protege), recusa todo programa com ferramenta MCP ou sem ligação; a recusa no envio é defesa em profundidade")),
    # --- a partida
    ("C01", ATHC + "cee_exec.rs", "    if h != pol.ath_flow {", "    if false {", "ath-flow fixado", None),
    ("C02", ATHC + "cee_exec.rs", "            Some((o2, p2)) if &o2 == o && &p2 == pre => {}", "            Some(_) => {}", "obrigação de partida (origem e prefixo)", None),
    ("C03", ATHC + "cee_exec.rs", "    if !j.certificado() {", "    if false {", "CEE-S refeita na partida", None),
    ("C04", ATHC + "cee_exec.rs", "        if cee[\"perfil\"].as_str() != Some(\"certificado\") || cee[\"implantacao\"].as_str() != Some(&a.man.implantacao) {", "        if false {", "cabeçalho CEE do WAL na retomada", None),
    ("C10", ATHC + "cee_exec.rs", "    // fique no estado de um domínio já provisionado\n    incorpora_revogacoes(&Armazem::abre(&cfg.estado)?, &cfg.chave, &le_revogacoes(&cfg.revogacao, &cfg.chave)?)?;\n",
     "    // fique no estado de um domínio já provisionado\n", "cadeia incorporada antes das recusas da abertura (CTO-01)", None),
    ("C11", ATHC + "cee_exec.rs", "    // num domínio já provisionado (recusa adiante), a cadeia nova ainda é incorporada (CTO-01)\n    incorpora_revogacoes(&Armazem::abre(&cfg.estado)?, &cfg.chave, &le_revogacoes(&cfg.revogacao, &cfg.chave)?)?;\n",
     "    // num domínio já provisionado (recusa adiante), a cadeia nova ainda é incorporada (CTO-01)\n", "cadeia incorporada no provisionamento recusado (CTO-01)", None),
    ("C08", ATHC + "main.rs", "                        \"`--{o}` não é aceito numa recuperação certificada (canal fora do monitor); nada foi executado\"\n                    ));",
     "                        \"`--{o}` não é aceito numa recuperação certificada (canal fora do monitor); nada foi executado\"\n                    )).or(Ok::<(), String>(()))?;", "âncora e relógio na recuperação (revisão, achado 2)", None),
    ("C09", ATHC + "main.rs", "    if opts.one(\"cee\").is_some() && opts.one(\"anchor\").is_some() {", "    if false {", "âncora na retomada (revisão, achado 2)",
     ("redundante", "sem programa com autoridade temporal nos testes, o bloco da âncora do `resume` não roda, e a fase 1 (`recover`, C08) recusa `--anchor`; a recusa antecipada cobre o programa temporal, que a partida certificada recusa também")),
    ("C05", ATHC + "main.rs", "            if resumed.as_ref().is_some_and(|(_, h)| h.get(\"cee\").is_some_and(|x| x.is_object())) {",
     "            if false {", "sem rebaixamento (run/resume)",
     ("redundante", "inalcançável pela linha de comando: `athc run` recusa um WAL existente (W0004) e `athc resume` passa antes pela fase 1, que recusa sem `--cee` (C06); o binário é a única entrada desse código; fica como defesa em profundidade")),
    ("C06", ATHC + "main.rs", "        let certificada = head.get(\"cee\").is_some_and(|x| x.is_object());", "        let certificada = false;", "sem rebaixamento (recover)", None),
    ("C07", ATHC + "main.rs", "        Some(cfg) => {\n            for o in [\"host\", \"anchor\", \"clock\", \"record\", \"no-bind\", \"world\"] {", "        Some(cfg) => {\n            for o in [\"anchor\", \"clock\", \"record\", \"no-bind\", \"world\"] {", "--host recusado", None),
]


def roda(mid: str, arq: str, de: str, para: str) -> dict:
    p = os.path.join(RAIZ, arq)
    with open(p, encoding="utf-8") as f:
        orig = f.read()
    n = orig.count(de)
    if n != 1:
        return {"id": mid, "erro": f"o original ocorre {n} vezes em {arq}"}
    try:
        with open(p, "w", encoding="utf-8") as f:
            f.write(orig.replace(de, para))
        t = time.time()
        morto, compila, falhas = False, True, []
        for s in SUITES:
            r = subprocess.run(s, cwd=RAIZ, capture_output=True, text=True)
            out = r.stdout + r.stderr
            if "error[E" in out or "could not compile" in out:
                compila = False
            dentro = False
            for l in out.splitlines():
                if l.strip() == "failures:":
                    dentro = True
                elif dentro and l.startswith("    ") and l.strip().replace("_", "a").replace(":", "a").isalnum():
                    if l.strip() not in falhas:
                        falhas.append(l.strip())
                elif dentro and l.startswith("test result"):
                    dentro = False
            if r.returncode != 0:
                morto = True
                break
        return {"id": mid, "morto": morto, "compila": compila, "testes_que_falham": falhas, "segundos": round(time.time() - t, 1)}
    finally:
        with open(p, "w", encoding="utf-8") as f:
            f.write(orig)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out")
    ap.add_argument("--so", nargs="*")
    a = ap.parse_args()
    if not os.environ.get("ATH_FLOW"):
        print("defina ATH_FLOW (o binário ath-flow): os testes de ponta a ponta o exigem", file=sys.stderr)
        return 2
    res = []
    for mid, arq, de, para, regra, classif in MUTANTES:
        if a.so and mid not in a.so:
            continue
        r = roda(mid, arq, de, para)
        r["regra"] = regra
        r["arquivo"] = arq
        if classif:
            assert classif[0] in ("equivalente", "redundante", "lacuna"), classif
            r["classe"], r["justificativa"] = classif
        res.append(r)
        print(json.dumps(r, ensure_ascii=False), flush=True)
    erros = [r["id"] for r in res if "erro" in r]
    vivos = [r["id"] for r in res if "erro" not in r and not r.get("morto")]
    inesperados = [i for i in vivos if not next(r for r in res if r["id"] == i).get("classe")]
    velhos = [r["id"] for r in res if r.get("morto") and r.get("classe")]
    if a.out:
        with open(a.out, "w", encoding="utf-8") as f:
            json.dump(res, f, ensure_ascii=False, indent=1)
            f.write("\n")
    print(f"{len(res)} mutantes, {len(res) - len(vivos) - len(erros)} mortos, vivos: {vivos} "
          f"(não classificados: {inesperados}), classificados que morreram: {velhos}, erros: {erros}", file=sys.stderr)
    return 1 if inesperados or erros else 0


if __name__ == "__main__":
    sys.exit(main())
