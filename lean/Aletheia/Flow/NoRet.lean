import Aletheia.Flow.Core

/-!
# Decisão 1: a hipótese da supressão, conferível no termo

`Aletheia.Flow.S.flow_integrity_sup` (`NISup.lean`) vale para termos sem `return` no corpo de um
`atomic`. Sem a hipótese, a supressão é falsa (`Decisao1.term₃`): um `return` no corpo sai do
`atomic` de um lado, e a falha do provedor do outro lado leva ao tratador, que tem efeito. A
superfície já proíbe `return` dentro de `atomic` (E0602); o `ath-flow check` informa, para cada
unidade, se o termo traduzido satisfaz a hipótese (`"sem_ret_atomic"`).

**E2.** O encerramento pelo tratador de `TimeoutUnknown` sai do `atomic` como um `return`; a
hipótese passa a excluir também a chamada com chave com tratador no corpo de um `atomic`. A
extensão é suficiente para a prova; **não está demonstrado que seja necessária**: o contraexemplo
do `return` (`term₃`) não se transpõe direto, porque o `chk` põe o contexto da recuperação na
dependência de saída do `atomic` quando o corpo pode encerrar (`Ex.mab`).
-/

namespace Aletheia.Flow

/-- O termo não contém `return` em nenhuma posição que possa sair dele. A sonda de um `atomic` não
conta: o desfecho dela não sai do `atomic`. -/
def noRet : Ex → Bool
  | .ret _ => false
  | .let_ _ e b => noRet e && noRet b
  | .ite _ t f => noRet t && noRet f
  | .refine _ _ _ _ _ els body => noRet els && noRet body
  | .atomic _ body _ _ fb _ _ cb => noRet body && noRet fb && noRet cb
  | .await _ c => noRet c
  | .for_ _ _ b => noRet b
  | .quant _ _ _ b => noRet b
  -- E2: o encerramento pelo tratador de `TimeoutUnknown` sai do termo como um `return`
  | .kcall _ _ _ h => h.isNone
  | _ => true

/-- **E2.** Sem `return` nem chamada com chave com tratador, sem encerramento pelo tratador. -/
theorem noRet_mab : ∀ e : Ex, noRet e = true → e.mab = false := by
  intro e
  induction e with
  | let_ _ e b ihe ihb =>
    intro h; simp only [noRet, Bool.and_eq_true] at h; simp [Ex.mab, ihe h.1, ihb h.2]
  | ite _ t f iht ihf =>
    intro h; simp only [noRet, Bool.and_eq_true] at h; simp [Ex.mab, iht h.1, ihf h.2]
  | refine _ _ _ _ _ els body ihe ihb =>
    intro h; simp only [noRet, Bool.and_eq_true] at h; simp [Ex.mab, ihe h.1, ihb h.2]
  | atomic _ body _ _ fb _ _ cb _ ihb ihf ihc =>
    intro h; simp only [noRet, Bool.and_eq_true] at h; simp [Ex.mab, ihb h.1.1, ihf h.1.2, ihc h.2]
  | await _ c ih => intro h; simp only [noRet] at h; simp [Ex.mab, ih h]
  | for_ _ _ b ih => intro h; simp only [noRet] at h; simp [Ex.mab, ih h]
  | quant _ _ _ b ih => intro h; simp only [noRet] at h; simp [Ex.mab, ih h]
  | kcall _ _ _ h =>
    intro hn; simp only [noRet, Option.isNone_iff_eq_none] at hn; subst hn; rfl
  | _ => intro _; rfl

/-- Todo `atomic` do termo tem corpo sem `return`. -/
def atomicNoRet : Ex → Bool
  | .let_ _ e b => atomicNoRet e && atomicNoRet b
  | .ite _ t f => atomicNoRet t && atomicNoRet f
  | .refine _ _ _ _ _ els body => atomicNoRet els && atomicNoRet body
  | .atomic rc body _ _ fb _ _ cb =>
    noRet body && atomicNoRet rc && atomicNoRet body && atomicNoRet fb && atomicNoRet cb
  | .await _ c => atomicNoRet c
  | .for_ _ _ b => atomicNoRet b
  | .quant _ _ _ b => atomicNoRet b
  | _ => true

end Aletheia.Flow
