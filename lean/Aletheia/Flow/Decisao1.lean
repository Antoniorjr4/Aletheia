import Aletheia.Flow.NI
import Aletheia.Flow.NISup

/-!
# Decisão 1: a proposta "`EDiv` sem `err`" é falsa para o `chk` publicado

A proposta (`docs/PROPOSTA-FALHA-PROVEDOR.md`, versão de 28/11) restringia `EDiv` a pares de
decisões auditadas (`acc`, `exh`): uma execução com `err` e outra com `acc` teriam de produzir o
mesmo traço observável. Aqui, um termo **certificado** pelo `chk` publicado, duas entradas que só
diferem no dado não confiável `w`, as duas execuções terminando normalmente, e traços que diferem
exatamente no evento de decisão: `err` numa, `acc` na outra. Nenhum verificador que aceite um
`refine` com rascunho não confiável dentro de `atomic` satisfaz a proposta: o próprio evento de
decisão é observável e difere.

Compilado com a biblioteca (`lake build`): o CI confere o contraexemplo.
-/

namespace Aletheia.Flow.Decisao1

open Aletheia.Flow

/-- A proposta: divergência admitida só entre decisões auditadas. -/
def isAudited : SEv → Prop
  | .endorse (.acc _) => True
  | .endorse .exh => True
  | _ => False

def EDivA (t₁ t₂ : List SEv) : Prop :=
  ∃ p e₁ e₂ s₁ s₂, t₁ = p ++ e₁ :: s₁ ∧ t₂ = p ++ e₂ :: s₂ ∧ isAudited e₁ ∧ isAudited e₂ ∧ e₁ ≠ e₂

def P : Prog := ⟨[]⟩

/-- `atomic recover true { let d = infer m { w }; let x = refine d by P retry 1 else { "e" }; "ok" }
on failure(e) { "f" } on compensation_failed(cf) { "cf" }` -/
def term : Ex :=
  .atomic (.atom (.lit (.bool true)))
    (.let_ "d" (.infer "m" [.var "w"])
      (.refine "x" "xd" (.var "d") "P@0" 1 (.atom (.lit (.str "e"))) (.atom (.lit (.str "ok")))))
    true "e" (.atom (.lit (.str "f"))) true "cf" (.atom (.lit (.str "cf")))

/-- `w` é não confiável. -/
def Γ : Ctx := [("w", ⟨2, 0⟩)]

/-- O provedor falha no prompt com `"a"` e responde nos outros; a política aceita tudo. -/
def o : Orc where
  prim := fun _ _ => none
  req := fun _ _ => true
  tool := fun _ _ => none
  ack := fun _ _ => true
  msg := fun _ _ => .unit
  model := fun _ vs _ => match vs with
    | [.str "a"] => none
    | _ => some (some (.str "v"))
  verdict := fun _ v => some (v, .list [])
  polls := fun _ => 0
  unk := fun _ _ => false
  st := fun _ _ _ => .unknown

def ρ₁ : Env := [("w", .str "a")]
def ρ₂ : Env := [("w", .str "b")]

theorem certificado : (chk P false Γ L.bot term).isSome = true := by decide

theorem low_eq : LowEq .int Γ ρ₁ ρ₂ := by
  intro x l h
  by_cases hx : x = "w"
  · subst hx
    simp [Γ, List.lookup] at h; subst h
    exact ⟨.str "a", .str "b", rfl, rfl, by simp [low]⟩
  · have : (x == "w") = false := by simpa using hx
    simp [Γ, List.lookup, this] at h

theorem resp : Resp o P := by
  intro t td ht; simp [P, Prog.tool, List.lookup] at ht

/-- Com `w = "a"`, o provedor falha, o `atomic` captura e o tratador devolve `"f"`. -/
theorem desfecho₁ : (eval o P 20 ρ₁ term).r = .norm (.str "f") := rfl
/-- Com `w = "b"`, a política aceita `"v"` e o corpo devolve `"ok"`. -/
theorem desfecho₂ : (eval o P 20 ρ₂ term).r = .norm (.str "ok") := rfl

theorem normal₁ : Normal (eval o P 20 ρ₁ term).r := by rw [desfecho₁]; trivial
theorem normal₂ : Normal (eval o P 20 ρ₂ term).r := by rw [desfecho₂]; trivial

theorem traco₁ : projT .int P (eval o P 20 ρ₁ term).tr = [.endorse .err] := rfl
theorem traco₂ : projT .int P (eval o P 20 ρ₂ term).tr = [.endorse (.acc (.str "v"))] := rfl

/-- A conclusão da proposta falha neste par. -/
theorem proposta_falsa :
    ¬ (projT .int P (eval o P 20 ρ₁ term).tr = projT .int P (eval o P 20 ρ₂ term).tr ∨
       EDivA (projT .int P (eval o P 20 ρ₁ term).tr) (projT .int P (eval o P 20 ρ₂ term).tr)) := by
  rw [traco₁, traco₂]
  rintro (h | ⟨p, e₁, e₂, s₁, s₂, h₁, h₂, a₁, _, _⟩)
  · simp at h
  · cases p with
    | nil => simp at h₁; obtain ⟨rfl, -⟩ := h₁; exact a₁
    | cons _ _ => simp at h₁

/-- O teorema publicado (com `EDiv`, que admite `err`) continua valendo neste par. -/
example : projT .int P (eval o P 20 ρ₁ term).tr = projT .int P (eval o P 20 ρ₂ term).tr ∨
    EDiv .int (projT .int P (eval o P 20 ρ₁ term).tr) (projT .int P (eval o P 20 ρ₂ term).tr) := by
  obtain ⟨r, hr⟩ := Option.isSome_iff_exists.mp certificado
  exact flow_integrity o P resp hr low_eq 20 normal₁ normal₂

/-! ## Segundo contraexemplo: "`err` só no evento" também é falsa para o `chk` publicado

A formulação corrigida (proposta, seção 5.2) admitia a divergência em `err` só no evento, com o
resto do traço relacionado. Com um efeito depois do `refine` dentro do `atomic`, o lado que aceitou
executa o efeito e o lado que falhou não: o resto difere. A falha **suprime** o efeito; não o causa.
-/

/-- `err` só no evento: o resto do traço tem de continuar relacionado. -/
inductive RelE : List SEv → List SEv → Prop
  | nil : RelE [] []
  | same (e : SEv) {s₁ s₂} : RelE s₁ s₂ → RelE (e :: s₁) (e :: s₂)
  | aud {e₁ e₂ : SEv} (s₁ s₂) : isAudited e₁ → isAudited e₂ → e₁ ≠ e₂ → RelE (e₁ :: s₁) (e₂ :: s₂)
  | errL (d) {s₁ s₂} : RelE s₁ s₂ → RelE (.endorse .err :: s₁) (.endorse d :: s₂)
  | errR (d) {s₁ s₂} : RelE s₁ s₂ → RelE (.endorse d :: s₁) (.endorse .err :: s₂)

def pay : Tool := { ps := [⟨none, 2⟩, ⟨some 1, 2⟩], irrev := false, req := false, comp := none,
                     reti := none, retc := none }
def P₂ : Prog := ⟨[("pay2", pay)]⟩

/-- `atomic recover true { let d = infer m { w }; let x = refine d by P else { "e" };
pay2(c, x); "ok" } on failure(e) { "f" } on compensation_failed(cf) { "cf" }` -/
def term₂ : Ex :=
  .atomic (.atom (.lit (.bool true)))
    (.let_ "d" (.infer "m" [.var "w"])
      (.refine "x" "xd" (.var "d") "P@0" 1 (.atom (.lit (.str "e")))
        (.let_ "_" (.call "pay2" [.var "c", .var "x"]) (.atom (.lit (.str "ok"))))))
    true "e" (.atom (.lit (.str "f"))) true "cf" (.atom (.lit (.str "cf")))

def Γ₂ : Ctx := [("c", ⟨0, 0⟩), ("w", ⟨2, 0⟩)]
def o₂ : Orc := { o with tool := fun _ _ => some .unit }
def σ₁ : Env := [("c", .str "%cap"), ("w", .str "a")]
def σ₂ : Env := [("c", .str "%cap"), ("w", .str "b")]

theorem certificado₂ : (chk P₂ false Γ₂ L.bot term₂).isSome = true := by decide

theorem traco₂₁ : projT .int P₂ (eval o₂ P₂ 30 σ₁ term₂).tr = [.endorse .err] := rfl
theorem traco₂₂ : projT .int P₂ (eval o₂ P₂ 30 σ₂ term₂).tr =
    [.endorse (.acc (.str "v")), .call "pay2" [.str "v"]] := rfl
theorem desfecho₂₁ : (eval o₂ P₂ 30 σ₁ term₂).r = .norm (.str "f") := rfl
theorem desfecho₂₂ : (eval o₂ P₂ 30 σ₂ term₂).r = .norm (.str "ok") := rfl

theorem corrigida_falsa :
    ¬ RelE (projT .int P₂ (eval o₂ P₂ 30 σ₁ term₂).tr) (projT .int P₂ (eval o₂ P₂ 30 σ₂ term₂).tr) := by
  rw [traco₂₁, traco₂₂]
  intro h
  cases h with
  | aud _ _ a₁ _ _ => exact a₁
  | errL _ h' => cases h'

/-! ## Terceiro: em F, sem a restrição da superfície, a falha pode até causar efeito

A leitura que o `chk` sustenta nos programas da superfície é "a falha só suprime": o lado que
falhou não faz nada observável que o outro não faça. Em F ela precisa de uma hipótese que a
superfície já impõe (E0602, `return` dentro de `atomic`): com `ret` no corpo do `atomic`, o lado
que aceitou sai do handler e o lado que falhou continua depois do `atomic` e executa `pay2`.
-/

/-- `let r = atomic { …; let x = refine d by P else { "e" }; return "r" } …; pay2(c, "k"); "ok"` -/
def term₃ : Ex :=
  .let_ "r" (.atomic (.atom (.lit (.bool true)))
    (.let_ "d" (.infer "m" [.var "w"])
      (.refine "x" "xd" (.var "d") "P@0" 1 (.atom (.lit (.str "e"))) (.ret (.lit (.str "r")))))
    true "e" (.atom (.lit (.str "f"))) true "cf" (.atom (.lit (.str "cf"))))
  (.let_ "_" (.call "pay2" [.var "c", .lit (.str "k")]) (.atom (.lit (.str "ok"))))

theorem certificado₃ : (chk P₂ false Γ₂ L.bot term₃).isSome = true := by decide

/-- O lado que falhou executa `pay2(c, "k")`; o que aceitou sai por `return` antes. -/
theorem traco₃₁ : projT .int P₂ (eval o₂ P₂ 30 σ₁ term₃).tr =
    [.endorse .err, .call "pay2" [.str "k"]] := rfl
theorem traco₃₂ : projT .int P₂ (eval o₂ P₂ 30 σ₂ term₃).tr = [.endorse (.acc (.str "v"))] := rfl

/-! ## A supressão, provada, nos três termos

`Aletheia.Flow.S.flow_integrity_sup` (em `NISup.lean`) prova "a falha só suprime" para todo termo
certificado pelo mesmo `chk` e sem `return` no corpo de um `atomic` (`atomicNoRet`). Os dois
primeiros contraexemplos satisfazem a hipótese, e seus traços estão em `Sup`; o terceiro não a
satisfaz, e seus traços não estão em `Sup`: a hipótese é necessária. -/

theorem term_sem_ret : atomicNoRet term = true := rfl
theorem term_sup :
    Sup (projT .int P (eval o P 20 ρ₁ term).tr) (projT .int P (eval o P 20 ρ₂ term).tr) := by
  rw [traco₁, traco₂]; exact .errL [] (by intro h; cases h) .nil

theorem term₂_sem_ret : atomicNoRet term₂ = true := rfl
theorem term₂_sup :
    Sup (projT .int P₂ (eval o₂ P₂ 30 σ₁ term₂).tr) (projT .int P₂ (eval o₂ P₂ 30 σ₂ term₂).tr) := by
  rw [traco₂₁, traco₂₂]; exact .errL [.call "pay2" [.str "v"]] (by intro h; cases h) .nil

theorem term₃_com_ret : atomicNoRet term₃ = false := rfl
theorem term₃_nao_sup :
    ¬ Sup (projT .int P₂ (eval o₂ P₂ 30 σ₁ term₃).tr) (projT .int P₂ (eval o₂ P₂ 30 σ₂ term₃).tr) := by
  rw [traco₃₁, traco₃₂]
  generalize ha : ([.endorse .err, .call "pay2" [.str "k"]] : List SEv) = a
  generalize hb : ([.endorse (.acc (.str "v"))] : List SEv) = b
  intro h
  cases h with
  | nil => cases ha
  | cons e _ => cases ha; cases hb
  | aud _ _ h₁ _ _ => cases ha; exact h₁ rfl
  | errL q _ h' =>
    cases ha
    simp only [List.cons.injEq] at hb
    obtain ⟨_, hq⟩ := hb
    obtain ⟨_, hs⟩ := List.append_eq_nil_iff.mp hq.symm
    subst hs
    cases h'
  | errR q hd _ =>
    simp only [List.cons.injEq, SEv.endorse.injEq] at ha
    exact hd ha.1.symm

theorem resp₂ : Resp o₂ P₂ := by
  intro t td _ vs₁ vs₂ v₁ v₂ h₁ h₂ _
  simp [o₂] at h₁ h₂; subst h₁; subst h₂; rfl

theorem low₂ : LowEq .int Γ₂ σ₁ σ₂ := by
  intro x l h
  by_cases hx : x = "c"
  · subst hx; simp [Γ₂, List.lookup] at h; subst h
    exact ⟨.str "%cap", .str "%cap", rfl, rfl, fun _ => rfl⟩
  · by_cases hw : x = "w"
    · subst hw; simp [Γ₂, List.lookup] at h; subst h
      exact ⟨.str "a", .str "b", rfl, rfl, by simp [low]⟩
    · have h1 : (x == "c") = false := by simpa using hx
      have h2 : (x == "w") = false := by simpa using hw
      simp [Γ₂, List.lookup, h1, h2] at h

/-- A supressão de um efeito, tirada do teorema: as hipóteses dele valem juntas. -/
theorem term₂_pelo_teorema :
    Sup (projT .int P₂ (eval o₂ P₂ 30 σ₁ term₂).tr) (projT .int P₂ (eval o₂ P₂ 30 σ₂ term₂).tr) := by
  obtain ⟨r, hr⟩ := Option.isSome_iff_exists.mp certificado₂
  exact S.flow_integrity_sup o₂ P₂ resp₂ hr term₂_sem_ret low₂ 30
    (by rw [desfecho₂₁]; trivial) (by rw [desfecho₂₂]; trivial)

theorem desfecho₃₁ : (eval o₂ P₂ 30 σ₁ term₃).r = .norm (.str "ok") := rfl
theorem desfecho₃₂ : (eval o₂ P₂ 30 σ₂ term₃).r = .ret (.str "r") := rfl

/-- **A hipótese é necessária.** Sem `atomicNoRet`, o enunciado de `S.flow_integrity_sup` é falso:
`term₃` é certificado, as entradas concordam no que é `⊒ Endorsed`, `Resp` vale e as duas execuções
terminam normalmente, e os traços não estão em `Sup`. -/
theorem necessaria : ¬ ∀ (o : Orc) (P : Prog) (_ : Resp o P) (Γ : Ctx) (e : Ex) (r : Res),
    chk P false Γ L.bot e = some r → ∀ ρ₁ ρ₂, LowEq .int Γ ρ₁ ρ₂ → ∀ n,
    Normal (eval o P n ρ₁ e).r → Normal (eval o P n ρ₂ e).r →
    Sup (projT .int P (eval o P n ρ₁ e).tr) (projT .int P (eval o P n ρ₂ e).tr) := by
  intro H
  obtain ⟨r, hr⟩ := Option.isSome_iff_exists.mp certificado₃
  exact term₃_nao_sup (H o₂ P₂ resp₂ Γ₂ term₃ r hr σ₁ σ₂ low₂ 30
    (by rw [desfecho₃₁]; trivial) (by rw [desfecho₃₂]; trivial))

end Aletheia.Flow.Decisao1
