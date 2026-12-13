"""Isolated comparison inputs for existing Svc predicates. No external authority."""
from dataclasses import replace

from continuity import evidence as e
from continuity.evidence import Source as S
from continuity.test_decisions import CaseTests, OperationTests
from continuity.test_evidence import key


def pack(*bits):
    if not all(type(bit) is bool for bit in bits):
        raise ValueError("unexpected fixture result")
    return sum(int(bit) << i for i, bit in enumerate(bits))


def tables():
    case, op = CaseTests(), OperationTests()
    case.setUp()
    op.setUp()
    cases, effects, questions = [], [], []
    for mask in range(1024):
        b = [bool((mask >> i) & 1) for i in range(10)]
        current = replace(case.case if b[0] else case.open, active=b[4])
        terminal = replace(
            case.end, state=e.End.SETTLED if b[1] else e.End.EVICTED,
            attempt=case.attempt if b[2] else replace(case.attempt, process=key(120)),
            receipt=case.end.receipt if b[3] else None,
        )
        run = replace(case.run, current_version=7 if b[5] else 6, unconsumed=b[6],
                      generation=1 if b[7] else 2, delivered=b[8], authorized_executor=b[9])
        result = case.decide(current, ending=case.proof(S.TERMINATION, terminal),
                             execution=case.proof(S.EXECUTION, run))
        if result.intake is not None:
            raise ValueError("unexpected intake")
        cases.append(pack(result.resume, result.open, e.Action.RESOLVE in result.owner_actions,
                          result.termination is e.End.SETTLED))

        effect = replace(op.effect, outcome=e.Outcome.ABSENT if b[0] else e.Outcome.TIMEOUT,
                         operation=op.operation if b[3] else replace(op.operation, intent=key(91)),
                         receipt=op.effect.receipt if b[4] else None)
        grant = replace(op.grant, expires=11 if b[2] else 10,
                        status=e.Authority.GRANTED if b[1] else e.Authority.REVOKED)
        guard = replace(op.guard, final_atomic=b[5], exclude_late=b[6],
                        exclude_repeat=b[7], prerequisites=b[8])
        platform = op.decide(
            effect=op.proof(S.PLATFORM, effect), approval=op.proof(S.AUTHORITY, grant),
            guard=op.proof(S.PROVIDER, guard),
            need=None if b[9] else op.proof(S.NECESSITY, op.need),
        )
        effects.append(pack(platform.native_check, platform.effect is e.Outcome.ABSENT,
                            platform.authority is e.Authority.GRANTED, platform.question is not None))
        if mask >= 128:
            continue
        need = replace(op.need, nondelegable=b[2], sole_provider=b[3], no_alternative=b[4])
        new = replace(need.question, revision=2)
        sent = e.Asked(need.question if b[5] else new, need.person, key(61), True)
        reply = e.Answer(need.question, need.person if b[6] else key(92), key(62), True)
        owner = op.decide(
            effect=op.proof(S.PLATFORM, op.effect) if b[1] else None, approval=None,
            need=op.proof(S.NECESSITY, need, expires=11 if b[0] else 10),
            delivery=op.proof(S.DELIVERY, sent), answer=op.proof(S.ANSWER, reply),
        )
        questions.append(pack(owner.question is not None, owner.asked is True,
                              owner.answered is True, owner.native_check))
    return {"assistance": cases, "operation": effects, "question": questions}


def intake_table():
    case = CaseTests()
    case.setUp()
    options = [
        case.open,
        replace(case.open, managed=True, policy_digest=key(45), linked=True,
                binding=key(46), birth=e.Birth.MANAGED, review_effect=True),
        replace(case.open, birth=e.Birth.UNKNOWN),
    ]
    table = []
    for mask in range(3 * 1024):
        b = [bool((mask >> i) & 1) for i in range(10)]
        base = options[mask // 1024]
        current = replace(base, escalation_guard=b[7], linked_acceptance=base.linked and b[8],
                          owner=base.owner if b[9] else key(105))
        fact = e.Intake(
            case.case_key if b[1] else replace(case.case_key, visit=key(52)),
            key(45 if b[2] else 55), key(46 if b[3] else 56), key(47),
            key(48) if b[4] else case.case_key.instance, key(49), b[5])
        response = case.decide(
            current, intake=case.proof(S.INTAKE, fact, expires=11 if b[6] else 10) if b[0] else None)
        if not response.open or response.resume:
            raise ValueError("unexpected open-case transition")
        table.append(pack(response.intake is True, response.intake is False,
                          e.Action.RESOLVE in response.owner_actions,
                          e.Action.ESCALATE in response.owner_actions))
    return table
