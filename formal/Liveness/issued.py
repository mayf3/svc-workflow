"""Check the issuance model, including guest disclosure and admission under cancellation."""
import re

THEOREMS = "noRelease release self unchanged privateView revoked otherKey".split()
SITES = [
    ("g.direct &&", "true &&", "noRelease"),
    ("g.scope &&", "true &&", "noRelease"),
    ("g.bound &&", "true &&", "noRelease"),
    ("g.enabled &&", "true &&", "noRelease"),
    ("g.durableAudit &&", "true &&", "noRelease"),
    ("&& g.barrier", "&& true", "noRelease"),
    ("decide (s.receipt.request = q)", "true", "self"),
    ("s.issued &&", "true &&", "self"),
    ("s.integrity &&", "true &&", "self"),
    ("s.detail == q.body", "true", "self"),
    ("s.inner.subject == q.actor", "true", "self"),
    ("s.actor == q.actor", "true", "self"),
    ("s.inner.outer == s.commandId", "true", "self"),
    ("s.inner.inner == s.caseCommand", "true", "self"),
    ("s.inner.inner == s.eventCommand", "true", "self"),
    ("s.inner.caseId == s.receipt.caseId", "true", "self"),
    ("s.business &&", "true &&", "unchanged"),
    ("s.active &&", "true &&", "unchanged"),
    ("s.pending &&", "true &&", "unchanged"),
    ("s.turn == s.receipt.version", "true", "unchanged"),
    ("s.receipt.event == s.turn", "true", "unchanged"),
    ("s.currentOwner == s.receipt.owner", "true", "unchanged"),
    ("then .evidence s.receipt", "then .evidence { s.receipt with owner := s.caseCommand }", "privateView"),
    ("then .evidence s.receipt", "then .evidence { s.receipt with owner := s.privateCohort }", "privateView"),
]


def verify(lean, src, runner, audit, require):
    require(re.findall(r"^(?:theorem|lemma) (\w+)", src, re.M) == THEOREMS, "issuer proof inventory")
    require(src.startswith("import Std\n") and not re.search(
        r"\b(sorry|admit|axiom|unsafe|native_decide|implemented_by|extern|run_tac)\b|"
        r"^\s*(?:#|macro |elab |opaque |syntax |attribute )", src, re.M), "issuer source")
    names = ["Issued." + n for n in THEOREMS]
    report = audit(runner(lean, src + "".join("#print axioms " + n + "\n" for n in names)), names)
    for site, replacement, name in SITES:
        require(src.count(site) == 1, site)
        mutant = src.replace(site, replacement)
        prop = re.search(r"(?ms)^theorem " + name + r"\b.*?(?=\n\n|\Z)", mutant)
        require(prop and prop[0] in src, name)
        start = mutant.count("\n", 0, prop.start()) + 1
        stop = start + prop[0].count("\n")
        errors = [int(m[1]) for line in runner(lean, mutant, negative=True)
                  if (m := re.match(r"^<stdin>:(\d+):\d+: error:", line))]
        require(any(start <= n <= stop for n in errors), "unrefuted: " + site)
    return {"proofs": report, "mutants": len(SITES)}
