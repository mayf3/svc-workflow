import Cohort

/-!
Projection of well-typed fixture payloads on eight frozen schemas. 'base'
covers the non-verdict, non-transport fields. The Python extractor checks each
mandatory field, type and pattern, and the Rust probe compares commits to this
decision. No general JSON Schema semantics or validator soundness is assumed.
-/
set_option autoImplicit false
namespace Admission

inductive Edge where
  | outline9 | outline10 | verdict9 | verdict10 | approval9 | approval10 | consent7 | readback7
  deriving DecidableEq, Repr

def label : Edge → String
  | .outline9 => "outline9"
  | .outline10 => "outline10"
  | .verdict9 => "verdict9"
  | .verdict10 => "verdict10"
  | .approval9 => "approval9"
  | .approval10 => "approval10"
  | .consent7 => "consent7"
  | .readback7 => "readback7"

structure Claim where
  base : Bool
  transport : Bool
  passed : Bool
  failed : Bool
  deriving DecidableEq, Repr

def admits (e : Edge) (c : Claim) :=
  c.base && match e with
  | .outline9 | .approval9 | .consent7 => true
  | .outline10 | .approval10 => c.transport
  | .verdict9 => c.passed || c.failed
  | .verdict10 => c.passed && c.transport
  | .readback7 => c.passed

theorem legacy_negative (hasEnvelope : Bool) :
    admits .verdict9 ⟨true,hasEnvelope,false,true⟩ = true ∧
    admits .verdict10 ⟨true,hasEnvelope,false,true⟩ = false := by
  exact ⟨rfl,rfl⟩

theorem envelope_not_material :
    ∃ c : Claim, ∃ m : Cohort.Material, admits .outline10 c = true ∧
      c.transport = true ∧ m.boundHash = true ∧ Cohort.intact m = false := by
  exact ⟨⟨true,true,false,false⟩,⟨false,true,true,false⟩,rfl,rfl,rfl,rfl⟩

/-- Identical payloads may be associated with different independently
verified worlds. No function of the payload can certify both worlds. -/
theorem unsupported_claim (e : Edge) (c : Claim) (ok : admits e c = true)
    (decideFromClaim : Claim → Bool) :
    ¬ ∀ grant : Bool, decideFromClaim c = (admits e c && grant) := by
  intro h
  have eq := (h true).symm.trans (h false)
  simp [ok] at eq

/-- If a job's contract demands a Git receipt and only a configuration
observation exists, the contract cannot be met by repeating the latter. -/
def repairShape (summary gitRef sha tests evidence : Bool) :=
  summary && gitRef && sha && tests && evidence

theorem config_only (summary tests evidence : Bool) :
    repairShape summary false false tests evidence = false := by simp [repairShape]

theorem exhausted_observations (summary tests evidence : Nat → Bool) :
    ∀ t, repairShape (summary t) false false (tests t) (evidence t) = false :=
  fun _ => config_only _ _ _

end Admission
