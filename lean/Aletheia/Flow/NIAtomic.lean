import Aletheia.Flow.NIAtomicN
import Aletheia.Flow.NIAtomicR
import Aletheia.Flow.NIAtomicF
import Aletheia.Flow.NIAtomicA

/-! # Ciclo 2: não-interferência no `atomic`

Os quatro desfechos do corpo do lado 1 estão em `NIAtomicN/R/F/A.lean`, em arquivos próprios por
memória (E2: o encerramento pelo tratador dobrou os casos do `atomic`). -/

namespace Aletheia.Flow

set_option maxHeartbeats 4000000 in
theorem ni_atomic (O : Obs) (o : Orc) (P : Prog) (hR : Resp o P) (n : Nat)
    (ih : ∀ (capt : Bool) (Γ : Ctx) (κ : L) (e : Ex) (r : Res) (ρ₁ ρ₂ : Env),
      chk P capt Γ κ e = some r → LowEq O Γ ρ₁ ρ₂ → Agree O P capt r (eval o P n ρ₁ e) (eval o P n ρ₂ e))
    (capt : Bool) (Γ : Ctx) (κ : L) (r : Res) (ρ₁ ρ₂ : Env) (rc body : Ex) (hf : Bool) (fx : String) (fb : Ex) (hc : Bool) (cx : String) (cb : Ex)
    (h : chk P capt Γ κ (.atomic rc body hf fx fb hc cx cb) = some r) (hlow : LowEq O Γ ρ₁ ρ₂) :
    Agree O P capt r (eval o P (n + 1) ρ₁ (.atomic rc body hf fx fb hc cx cb)) (eval o P (n + 1) ρ₂ (.atomic rc body hf fx fb hc cx cb)) := by
  have h0 := h
  simp only [chk, Option.bind_eq_bind, Option.bind_eq_some_iff, Option.pure_def, Option.some.injEq] at h
  obtain ⟨rb, hbody, _⟩ := h
  rcases ih _ _ _ _ _ _ _ hbody hlow with hL | hE | ⟨hc', _⟩ | ho
  · cases e₁ : (eval o P n ρ₁ body).r with
    | oof => exact .inr (.inr (.inr (.inl (eval_atomic_oof o P n ρ₁ rc body hf fx fb hc cx cb e₁))))
    | norm v₁ => exact ni_atomic_N O o P hR n ih capt Γ κ r ρ₁ ρ₂ rc body hf fx fb hc cx cb h0 hlow rb hbody hL v₁ e₁
    | ret v₁ => exact ni_atomic_R O o P hR n ih capt Γ κ r ρ₁ ρ₂ rc body hf fx fb hc cx cb h0 hlow rb hbody hL v₁ e₁
    | fail m₁ => exact ni_atomic_F O o P hR n ih capt Γ κ r ρ₁ ρ₂ rc body hf fx fb hc cx cb h0 hlow rb hbody hL m₁ e₁
    | abort w₁ => exact ni_atomic_A O o P hR n ih capt Γ κ r ρ₁ ρ₂ rc body hf fx fb hc cx cb h0 hlow rb hbody hL w₁ e₁
  · obtain ⟨s₁, e₁⟩ := eval_atomic_tr o P n ρ₁ rc body hf fx fb hc cx cb
    obtain ⟨s₂, e₂⟩ := eval_atomic_tr o P n ρ₂ rc body hf fx fb hc cx cb
    exact .inr (.inl (by rw [e₁, e₂, projT_append, projT_append]; exact hE.app _ _))
  · cases hc'
  · rcases ho with ho | ho
    · exact .inr (.inr (.inr (.inl (eval_atomic_oof o P n ρ₁ rc body hf fx fb hc cx cb ho))))
    · exact .inr (.inr (.inr (.inr (eval_atomic_oof o P n ρ₂ rc body hf fx fb hc cx cb ho))))

end Aletheia.Flow
