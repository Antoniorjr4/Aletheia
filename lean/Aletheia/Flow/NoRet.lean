import Aletheia.Flow.Core

/-!
# Decisão 1: a hipótese da supressão, conferível no termo

`Aletheia.Flow.S.flow_integrity_sup` (`NISup.lean`) vale para termos sem `return` no corpo de um
`atomic`. Sem a hipótese, a supressão é falsa (`Decisao1.term₃`): um `return` no corpo sai do
`atomic` de um lado, e a falha do provedor do outro lado leva ao tratador, que tem efeito. A
superfície já proíbe `return` dentro de `atomic` (E0602); o `ath-flow check` informa, para cada
unidade, se o termo traduzido satisfaz a hipótese (`"sem_ret_atomic"`).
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
  | _ => true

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
