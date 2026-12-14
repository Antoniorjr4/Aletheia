/-!
# Sprint 1: cotas de efeito

O modelo da decisão de `arx::quota` (`Quota::used`, `QuotaLedger::admit`, e a contagem em
memória de `Arx::call_tool`): o registro das chamadas admitidas de **uma** ferramenta é a lista
dos seus instantes, a mais recente primeiro; uma chamada no instante `now` é admitida se menos de
`n` das registradas estão na janela, e só então entra no registro.

| `arx` | aqui |
|---|---|
| `Quota { n, per }` | `n`, `per : Option Nat` |
| `Quota::used` | `used` |
| a seção crítica de `admit` (conta, e acrescenta se cabe) | `admit` |

Provado:

* `admit_keeps`: a recusa não escreve; a admissão acrescenta exatamente o instante da chamada;
* `total_bounded`: sem janela, o registro nunca passa de `n` chamadas;
* `window_bounded`: com janela `w > 0`, toda chamada admitida tem, contando com ela, no máximo
  `n` chamadas na janela que termina nela (`Ok`), e isso se preserva por qualquer sequência de
  pedidos.

O que **não** está aqui: o relógio que não volta (`now.max(último)` no registro durável: o
teorema vale para qualquer sequência de instantes, e o que o ajuste acrescenta, que a janela
não reabre com o relógio atrasado, é testado); que o registro em disco é o da lista (cadeia de hashes, `flock`,
`fsync`: testado, não provado); que o registro não foi retrocedido (não é ancorado); e as
chamadas de obrigação (compensação, reconciliação), que a cota não barra por desenho.
-/

namespace Aletheia.Quota

/-- A chamada em `t` conta para uma chamada em `now`? Sem janela, sempre; com janela `w`, se
`now < t + w` (o `t + w > now` de `Quota::used`). -/
def inWindow (per : Option Nat) (now t : Nat) : Bool :=
  match per with
  | none => true
  | some w => decide (now < t + w)

/-- `Quota::used`: quantas das chamadas registradas contam em `now`. -/
def used (per : Option Nat) (log : List Nat) (now : Nat) : Nat :=
  (log.filter (inWindow per now)).length

/-- A seção crítica: admite (e registra) se cabe mais uma; senão recusa e não escreve. -/
def admit (n : Nat) (per : Option Nat) (log : List Nat) (now : Nat) : List Nat × Bool :=
  if used per log now < n then (now :: log, true) else (log, false)

theorem admit_keeps (n : Nat) (per : Option Nat) (log : List Nat) (now : Nat) :
    ((admit n per log now).2 = true → (admit n per log now).1 = now :: log) ∧
    ((admit n per log now).2 = false → (admit n per log now).1 = log) := by
  unfold admit
  split <;> simp

/-- O registro depois de uma sequência de pedidos (os instantes em que foram feitos). -/
def run (n : Nat) (per : Option Nat) : List Nat → List Nat → List Nat
  | log, [] => log
  | log, now :: rest => run n per (admit n per log now).1 rest

/-- **Sem janela, o total nunca passa de `n`.** -/
theorem total_step (n : Nat) (log : List Nat) (now : Nat) (h : log.length ≤ n) :
    (admit n none log now).1.length ≤ n := by
  unfold admit
  have hu : used none log now = log.length := by
    simp [used, inWindow]
  split
  · rename_i hlt
    rw [hu] at hlt
    simp
    omega
  · simpa using h

theorem total_bounded (n : Nat) (reqs log : List Nat) (h : log.length ≤ n) :
    (run n none log reqs).length ≤ n := by
  induction reqs generalizing log with
  | nil => simpa [run] using h
  | cons now rest ih => exact ih _ (total_step n log now h)

/-- O invariante com janela: cada chamada registrada tem, contando com ela, no máximo `n`
chamadas na janela que termina no seu instante. -/
def Ok (n : Nat) (per : Option Nat) : List Nat → Prop
  | [] => True
  | t :: rest => used per (t :: rest) t ≤ n ∧ Ok n per rest

theorem window_step (n w : Nat) (hw : 0 < w) (log : List Nat) (now : Nat) (h : Ok n (some w) log) :
    Ok n (some w) (admit n (some w) log now).1 := by
  unfold admit
  split
  · rename_i hlt
    refine ⟨?_, h⟩
    have hin : inWindow (some w) now now = true := by
      simp [inWindow]
      omega
    have : used (some w) (now :: log) now = used (some w) log now + 1 := by
      simp [used, List.filter, hin]
    omega
  · exact h

/-- **Com janela, nenhuma chamada admitida passa da cota**, qualquer que seja a sequência. -/
theorem window_bounded (n w : Nat) (hw : 0 < w) (reqs log : List Nat) (h : Ok n (some w) log) :
    Ok n (some w) (run n (some w) log reqs) := by
  induction reqs generalizing log with
  | nil => simpa [run] using h
  | cons now rest ih => exact ih _ (window_step n w hw log now h)

/-- O caso do achado S-1: três chamadas por hora; a quarta na mesma hora é recusada, e a
primeira depois da janela volta a ser admitida. -/
example : (admit 3 (some 3600) [1002, 1001, 1000] 1003).2 = false := by decide
example : (admit 3 (some 3600) [1002, 1001, 1000] 4601).2 = true := by decide

end Aletheia.Quota
