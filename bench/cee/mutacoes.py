#!/usr/bin/env python3
"""E7.2b: teste de mutação dirigido do crate `ath-cee`.

    python3 bench/cee/mutacoes.py [--out ARQUIVO.json]

Cada mutante enfraquece ou inverte **uma** regra do juízo, do manifesto, do formato canônico ou do
decisor. Para cada um: aplica a troca (o texto original tem de ocorrer exatamente uma vez), roda
`cargo test -p ath-cee` e restaura o arquivo. Um mutante é **morto** se algum teste falha. Um
mutante vivo é um buraco nos testes e faz o script sair com erro.

Não altera nada de forma permanente: o arquivo é restaurado mesmo com interrupção.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time

RAIZ = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
SRC = os.path.join(RAIZ, "crates", "ath-cee", "src")

MUTANTES = [
    # (id, arquivo, original, mutado, regra)
    ("M01", "modelo.rs", "(_, true) => self.segs.starts_with(&outro.segs),", "(_, true) => outro.segs.starts_with(&self.segs),", "prefixo invertido (o erro da v1)"),
    ("M02", "modelo.rs", "(true, false) => false,", "(true, false) => self.segs == outro.segs,", "p.* cabe em p"),
    ("M03", "modelo.rs", "(false, false) => self.segs == outro.segs,", "(false, false) => self.segs.starts_with(&outro.segs),", "exato contido por prefixo"),
    ("M04", "modelo.rs", "phi2.iter().all(|(c, v)| phi.get(c) == Some(v))", "phi.iter().all(|(c, v)| phi2.get(c) == Some(v))", "implicação de escopo invertida"),
    ("M05", "modelo.rs", "phi.iter().all(|(c, v)| c.avaliavel() && r.get(c) == Some(v))", "phi.iter().all(|(c, v)| !c.avaliavel() || r.get(c) == Some(v))", "campo do mundo satisfeito"),
    ("M06", "modelo.rs", "if !g.keys().all(Campo::avaliavel) {", "if false {", "Γ não avaliável aceito"),
    ("M07", "modelo.rs", "b.modo == a.modo && b.dominio == a.dominio && a.recurso.contido(&b.recurso) && !contradiz(&b.escopo, &g)", "b.dominio == a.dominio && a.recurso.contido(&b.recurso) && !contradiz(&b.escopo, &g)", "candidato de outro modo"),
    ("M08", "modelo.rs", "b.modo == a.modo && b.dominio == a.dominio && a.recurso.contido(&b.recurso) && !contradiz(&b.escopo, &g)", "b.modo == a.modo && b.dominio == a.dominio && a.recurso.contido(&b.recurso)", "candidato contraditório com Γ"),
    ("M09", "modelo.rs", "if cand.iter().any(|b| implica(&g, &b.escopo)) {", "if cand.iter().any(|b| implica(&b.escopo, &g)) {", "descarga invertida"),
    ("M10", "modelo.rs", "if resto.keys().all(Campo::avaliavel) && !phi.contains(&resto) {", "if !phi.contains(&resto) {", "resíduo não avaliável aceito"),
    ("M11", "modelo.rs", "    satisfaz(r, gamma)\n", "    true\n", "conferência sem r ⊨ Γ"),
    ("M12", "catalogo.rs", "(1, _) => Resolucao::Parcial(pode[0].id.clone()),", "(1, _) => Resolucao::Unica(pode[0]),", "resolução parcial aceita"),
    ("M13", "catalogo.rs", "_ => Resolucao::Ambigua(pode.iter().map(|o| o.id.clone()).collect()),", "_ => Resolucao::Unica(pode[0]),", "resolução ambígua aceita"),
    ("M14", "catalogo.rs", "(Seg::Lit(_), Seg::Var) => certo = false,", "(Seg::Lit(_), Seg::Var) => {}", "variável da rota casa literal"),
    ("M15", "juizo.rs", "EffClass::Reversible => o.desfaz == Desfaz::SemEfeito,", "EffClass::Reversible => true,", "tabela de classes: reversible"),
    ("M16", "juizo.rs", "if ot.desfaz != Desfaz::Por(oc.id.clone()) {", "if false {", "regra do par"),
    ("M17", "juizo.rs", "if !o.so_observa() || o.desfaz != Desfaz::SemEfeito {", "if false {", "consulta administrativa com efeito"),
    ("M18", "juizo.rs", "&& !self.diretas.contains(&t.name.name);", ";", "compensador chamado direto sem tabela"),
    ("M19", "juizo.rs", "if lig.credencial != b.auth {", "if false {", "credencial divergente"),
    ("M20", "manifesto.rs", "if &chave != confiavel {", "if false {", "chave do operador"),
    ("M21", "manifesto.rs", "if m.k != k.hash {", "if false {", "vínculo com K"),
    ("M22", "manifesto.rs", "if agora < m.emitido_em || agora > m.valido_ate {", "if agora < m.emitido_em {", "validade vencida"),
    ("M23", "manifesto.rs", "(None, Partida::Retomada) => return Err(RecusaEstado::EstadoPerdido),", "(None, Partida::Retomada) => return Err(RecusaEstado::JaProvisionado),", "perda de estado (troca de motivo)"),
    ("M24", "manifesto.rs", "if m.seq == e.seq_max && m.hash != e.vigente {", "if false {", "equívoco"),
    ("M25", "manifesto.rs", "if e.revogados.contains(&m.hash) || m.seq < e.seq_min {", "if m.seq < e.seq_min {", "revogação por hash"),
    ("M26", "manifesto.rs", "if r.anterior != e.cabeca {", "if false {", "encadeamento da revogação"),
    ("M27", "canonico.rs", "if serializa(&v).as_bytes() != bytes {", "if false {", "forma canônica"),
    ("M28", "canonico.rs", "if vistos.insert(k.clone(), ()).is_some() {", "if vistos.insert(k.clone(), ()).is_some() && false {", "chave duplicada"),
    ("M29", "matcher.rs", "if !r.segmentos.starts_with(&lig.prefixo) {", "if false {", "prefixo da ligação"),
    ("M30", "matcher.rs", "if man.dominios.get(&lig.dominio) != Some(&r.origem) {", "if false {", "origem do domínio"),
    ("M31", "matcher.rs", "if !satisfaz(&c, &a.escopo) {", "if false {", "decisor sem r ⊨ φ_a"),
    ("M32", "matcher.rs", "if !CABECALHOS.contains(&k.as_str()) {", "if false {", "credencial no registro"),
    ("M33", "matcher.rs", "b.modo == a.modo && b.dominio == a.dominio && a.recurso.contido(&b.recurso) && satisfaz(&c, &b.escopo)", "b.dominio == a.dominio && a.recurso.contido(&b.recurso) && satisfaz(&c, &b.escopo)", "decisor sem modo"),
    ("M35", "juizo.rs", "        if let (Some(s), true) = (&b.status, t.keyed()) {", "        if let (Some(s), true, true) = (&b.status, t.keyed(), !b.finds.iter().any(|(n, _)| n.name == t.name.name)) {", "status não julgado quando há busca (achado 1)"),
    ("M36", "matcher.rs", "s.is_empty() || s == \".\" || s == \"..\" || s.chars().any(|c| c == '/' || c == '\\\\' || c.is_control())", "s.is_empty() || s == \".\" || s == \"..\"", "segmento com barra (achado 2)"),
    ("M37", "catalogo.rs", "if alvo.dominio != o.dominio || alvo.id == o.id || alvo.so_observa() {", "if alvo.dominio != o.dominio || alvo.id == o.id {", "desfazedor só de leitura (achado 4)"),
    ("M38", "matcher.rs", "                    if !unicas(&ks) {", "                    if false && !unicas(&ks) {", "corpo JSON com chave repetida (achado 5)"),
    ("M34", "manifesto.rs", "vk.verify_strict(&mensagem(rotulo, corpo.as_bytes()), &Signature::from_bytes(&sig))\n        .map_err(|_| RecusaManifesto::Assinatura)?;", "let _ = vk.verify_strict(&mensagem(rotulo, corpo.as_bytes()), &Signature::from_bytes(&sig));", "assinatura ignorada"),
]


def roda(mid: str, arq: str, de: str, para: str) -> dict:
    p = os.path.join(SRC, arq)
    with open(p, encoding="utf-8") as f:
        orig = f.read()
    n = orig.count(de)
    if n != 1:
        return {"id": mid, "erro": f"o original ocorre {n} vezes em {arq}"}
    try:
        with open(p, "w", encoding="utf-8") as f:
            f.write(orig.replace(de, para))
        t = time.time()
        r = subprocess.run(["cargo", "test", "-q", "-p", "ath-cee"], cwd=RAIZ, capture_output=True, text=True)
        out = r.stdout + r.stderr
        compila = "error[E" not in out and "could not compile" not in out
        falhas, dentro = [], False
        for l in out.splitlines():
            if l.strip() == "failures:":
                dentro = True
            elif dentro and l.startswith("    ") and l.strip().replace("_", "a").isalnum() and l.strip() not in falhas:
                falhas.append(l.strip())
            elif dentro and l.startswith("test result"):
                dentro = False
        return {"id": mid, "morto": r.returncode != 0, "compila": compila, "testes_que_falham": falhas, "segundos": round(time.time() - t, 1)}
    finally:
        with open(p, "w", encoding="utf-8") as f:
            f.write(orig)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out")
    ap.add_argument("--so", nargs="*")
    a = ap.parse_args()
    res = []
    for mid, arq, de, para, regra in MUTANTES:
        if a.so and mid not in a.so:
            continue
        r = roda(mid, arq, de, para)
        r["regra"] = regra
        res.append(r)
        print(json.dumps(r, ensure_ascii=False), flush=True)
    vivos = [r["id"] for r in res if not r.get("morto")]
    if a.out:
        with open(a.out, "w", encoding="utf-8") as f:
            json.dump(res, f, ensure_ascii=False, indent=1)
            f.write("\n")
    print(f"{len(res)} mutantes, {len(res) - len(vivos)} mortos, vivos: {vivos}", file=sys.stderr)
    return 1 if vivos else 0


if __name__ == "__main__":
    sys.exit(main())
