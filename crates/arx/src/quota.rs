//! **Cotas de efeito** (Sprint 1): o raio de explosão *dentro* da política.
//!
//! Uma política decide se **uma** ação é aceitável. Não vê a sequência: `Scale(api, 64)` pode
//! ser legítimo uma vez e um ataque dez vezes seguidas, e capacidades de ferramenta são
//! reutilizáveis no ARX. A cota é a parte do contrato da ferramenta que limita a sequência:
//!
//! ```text
//! tool scale(…) -> Text ! { Cluster.Write } compensable by unscale quota 3 per 3600
//! ```
//!
//! No máximo `n` chamadas em qualquer janela de `per` segundos (`quota n`, sem janela: `n` no
//! total). A conferência é na fronteira do efeito, depois do `requires` e antes da reserva e do
//! host: a chamada que passaria da cota não acontece (`R0660`).
//!
//! **Onde a contagem mora.** Sem registro, na memória da execução (fecha o laço dentro de uma
//! execução). Com `--quotas <arquivo>`, num registro só de acréscimos, encadeado por hash,
//! travado (`flock`) e sincronizado **antes** de o efeito ser enviado: a cota vale entre
//! execuções, entre processos e através de quedas. Uma queda entre o registro e o envio gasta a
//! cota sem o efeito (falha fechado). O registro de cotas não é ancorado: quem escreve no disco
//! do executor pode retrocedê-lo; a defesa contra isso é a mesma do registro de consumo e fica
//! para quando as cotas entrarem no escopo da âncora.

use serde_json::{json, Value as Json};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const ZERO: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// A cota de uma ferramenta: no máximo `n` chamadas por janela de `per` segundos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quota {
    pub n: u64,
    /// `None`: sem janela (no total)
    pub per: Option<u64>,
}

impl Quota {
    /// Quantos dos instantes `ts` contam para uma chamada feita em `now`.
    pub fn used(&self, ts: impl Iterator<Item = u64>, now: u64) -> u64 {
        ts.filter(|&t| self.per.is_none_or(|w| t + w > now)).count() as u64
    }
}

/// O registro durável das chamadas com cota.
#[derive(Debug)]
pub struct QuotaLedger {
    path: PathBuf,
}

fn line_hash(body: &Json) -> String {
    blake3::hash(body.to_string().as_bytes()).to_hex().to_string()
}

/// O registro lido: as chamadas (ferramenta, instante), a cabeça e os bytes das linhas inteiras.
type Read = (Vec<(String, u64)>, String, usize);

/// Lê e confere o registro: os (ferramenta, instante) e a cabeça. `Q0001` se a cadeia quebra.
/// Uma última linha sem `\n` é de um escritor que morreu antes do `fsync` (e do envio).
fn read(bytes: &[u8], name: &str) -> Result<Read, String> {
    let (mut rows, mut head, mut good, mut n) = (Vec::new(), ZERO.to_string(), 0usize, 0u64);
    let mut rest = bytes;
    while let Some(nl) = rest.iter().position(|&b| b == b'\n') {
        let (line, tail) = rest.split_at(nl);
        rest = &tail[1..];
        good += nl + 1;
        let bad = || format!("Q0001: cotas `{name}`: linha {} ilegível, adulterada ou fora da cadeia", n + 1);
        let mut e: Json = std::str::from_utf8(line).ok().and_then(|t| serde_json::from_str(t).ok()).ok_or_else(bad)?;
        let h = e.as_object_mut().and_then(|o| o.remove("hash")).ok_or_else(bad)?;
        if e["seq"].as_u64() != Some(n) || e["prev"].as_str() != Some(&head) || h.as_str() != Some(&line_hash(&e)) {
            return Err(bad());
        }
        let (Some(tool), Some(t)) = (e["tool"].as_str(), e["t"].as_u64()) else { return Err(bad()) };
        rows.push((tool.to_string(), t));
        head = h.as_str().unwrap_or_default().to_string();
        n += 1;
    }
    Ok((rows, head, good))
}

impl QuotaLedger {
    pub fn new(path: &Path) -> QuotaLedger {
        QuotaLedger { path: path.to_path_buf() }
    }

    /// **Confere e registra, numa seção crítica.** Trava o registro, relê, conta as chamadas de
    /// `tool` na janela e, se cabe mais uma, acrescenta a linha desta e sincroniza. `Ok(false)`:
    /// a cota está esgotada e nada foi escrito. O efeito só é enviado depois de `Ok(true)`.
    pub fn admit(&self, tool: &str, q: Quota, now: u64, run: &str) -> Result<bool, String> {
        let name = self.path.display().to_string();
        let err = |e: std::io::Error| format!("Q0002: cotas `{name}`: {e}");
        let created = !self.path.exists();
        let mut f = std::fs::OpenOptions::new().create(true).read(true).append(true).open(&self.path).map_err(err)?;
        crate::lock::exclusive(&f, true).map_err(err)?;
        if created {
            f.sync_all().map_err(err)?;
            let dir = self.path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
            std::fs::File::open(dir).and_then(|d| d.sync_all()).map_err(err)?;
        }
        let bytes = std::fs::read(&self.path).map_err(err)?;
        let (rows, head, good) = read(&bytes, &name)?;
        if good < bytes.len() {
            f.set_len(good as u64).and_then(|_| f.sync_all()).map_err(err)?;
        }
        // um relógio que andou para trás não reabre a janela: o instante nunca é menor que o
        // da última linha
        let now = rows.last().map_or(now, |(_, t)| now.max(*t));
        if q.used(rows.iter().filter(|(t, _)| t == tool).map(|(_, t)| *t), now) >= q.n {
            return Ok(false);
        }
        let mut line = json!({ "tool": tool, "t": now, "run": run, "seq": rows.len(), "prev": head });
        let h = line_hash(&line);
        line["hash"] = json!(h);
        f.write_all(format!("{line}\n").as_bytes()).and_then(|_| f.sync_all()).map_err(err)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("arx-quota-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("q.jsonl")
    }

    #[test]
    fn the_window_slides_and_the_total_does_not() {
        let w = Quota { n: 2, per: Some(10) };
        assert_eq!(w.used([0, 5, 9].into_iter(), 10), 2);
        assert_eq!(w.used([0, 5, 9].into_iter(), 19), 0);
        let total = Quota { n: 2, per: None };
        assert_eq!(total.used([0, 5, 9].into_iter(), 1 << 40), 3);
    }

    /// A cota vale entre "execuções" (dois registros abertos sobre o mesmo arquivo), por
    /// ferramenta, e a janela reabre com o tempo.
    #[test]
    fn the_ledger_counts_across_runs_and_refuses_past_the_quota() {
        let p = tmp("runs");
        let q = Quota { n: 3, per: Some(3600) };
        let (a, b) = (QuotaLedger::new(&p), QuotaLedger::new(&p));
        assert!(a.admit("scale", q, 1000, "r1").unwrap());
        assert!(b.admit("scale", q, 1001, "r2").unwrap());
        assert!(a.admit("scale", q, 1002, "r1").unwrap());
        assert!(!b.admit("scale", q, 1003, "r2").unwrap(), "a quarta na janela é recusada");
        assert!(a.admit("restart", q, 1003, "r1").unwrap(), "outra ferramenta, outra conta");
        assert_eq!(std::fs::read_to_string(&p).unwrap().lines().count(), 4, "a recusa não escreve");
        assert!(a.admit("scale", q, 1000 + 3601, "r3").unwrap(), "a janela reabriu");
        // o relógio que volta não reabre a janela
        assert!(a.admit("scale", q, 4602, "r3").unwrap());
        assert!(a.admit("scale", q, 4603, "r3").unwrap());
        assert!(!a.admit("scale", q, 0, "r4").unwrap());
    }

    #[test]
    fn a_tampered_ledger_fails_closed_and_a_torn_tail_counts_nothing() {
        let p = tmp("tamper");
        let q = Quota { n: 1, per: None };
        let l = QuotaLedger::new(&p);
        assert!(l.admit("pay", q, 1, "r").unwrap());
        let good = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, format!("{good}{{\"tool\":\"pa")).unwrap();
        assert!(!l.admit("pay", q, 2, "r").unwrap());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), good);
        std::fs::write(&p, good.replace("\"pay\"", "\"pax\"")).unwrap();
        assert!(l.admit("pay", q, 3, "r").unwrap_err().starts_with("Q0001"));
    }
}
