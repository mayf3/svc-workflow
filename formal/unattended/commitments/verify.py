"""Recompute and compare typed observations, without opening any live store."""
import argparse
from collections import Counter, defaultdict
from copy import deepcopy
from itertools import product
import json
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
import check
import cohort_input
import material
import routes
from routes import require

SVC = "6ba73344cb572ccdff78e2bf5221cba350fb7002"
CORE = "dffd802369f0633bc8bf09211989dc9526dac576"
RANK = {"config": "repair", "review": "review", "full": "article", "old-negative": "article",
        "candidate": "candidate", "platform-one": "distribution", "platform-two": "distribution",
        "failed-terminal": "failed"}


def bits(*conditions):
    return "".join("1" if b else "0" for b in conditions)


def conformance(x, schema):
    """Only the types used by the eight scalar probe schemas are supported."""
    if schema.get("type") == "string":
        if type(x) is not str or len(x) < schema.get("minLength",0):
            return False
        if "pattern" in schema and re.fullmatch(schema["pattern"],x) is None:
            return False
    elif schema.get("type") == "object":
        if type(x) is not dict or set(schema["required"]) - set(x):
            return False
        if any(not conformance(x[k],v) for k,v in schema["properties"].items() if k in x):
            return False
    elif "const" not in schema:
        raise ValueError("unsupported scalar schema")
    return ("const" not in schema or x == schema["const"]) and ("enum" not in schema or x in schema["enum"])


def vectors(proof):
    require(proof["foundation"] == check.REV and set(proof["local"]) == set(check.MODULES), "proof pin")
    lock = json.loads((HERE / "foundation.lock.json").read_bytes())
    require(lock["commit"]==proof["foundation"] and
            re.fullmatch(r"Lean \(version 4\.19\.0, [^,]+, commit 6caaee842e94, Release\)",proof["compiler"]),
            "proof toolchain")
    assets = {**proof["readings"], **{n.replace(".","/")+".lean":h for n,h in proof["imports"].items()
                                    if n not in check.ADJACENT}}
    require(set(proof["readings"])==set(check.READINGS) and
            assets=={k:v for k,v in lock["sha256"].items() if k!="lean-toolchain"},"missing formal dependency")
    for mod,(folder,h) in check.ADJACENT.items():
        require(proof["imports"][mod]==h==material.sha((HERE.parents[1]/folder/(mod+".lean")).read_bytes()),
                "adjacent proof "+mod)
    expected_names = []
    for name in check.MODULES:
        content = (HERE / (name+".lean")).read_bytes()
        declarations = re.findall(r"^theorem (\w+)",content.decode(),re.M)
        expected_names.extend(name+"."+n for n in declarations)
        require(proof["local"][name]==dict(sha256=material.sha(content),count=len(declarations)), "stale proof " + name)
    require(material.sha((HERE/"Replay.lean").read_bytes()) == proof["replaySha256"], "replay hash")
    require((HERE/"Routes.lean").read_text() == routes.generate(), "certificate changed")
    require(len(proof["audit"]) == proof["count"] == sum(m["count"] for m in proof["local"].values()),
            "theorem audit count")
    dependencies=set()
    for name,line in zip(expected_names,proof["audit"],strict=True):
        match=re.fullmatch(r"'([^']+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]+)\])",line)
        require(match is not None and match[1]==name,"bad proof audit")
        if match[2]:
            dependencies.update(match[2].split(", "))
    require(proof["axioms"]==sorted(dependencies) and
            dependencies <= {"propext","Classical.choice","Quot.sound"}, "unexpected dependency")
    rows = defaultdict(list)
    for line in proof["replay"]:
        kind,*args = line.split(",")
        rows[kind].append(args)
    require({k:len(v) for k,v in rows.items()} ==
            dict(dupe=64,retention=516,resume=36,limits=7,roster=16,chain=512,read=112,journal=16,effect=16,boot=5,wire=128,bytes=16,goal=16,worker=12,close=1,schedule=1,source=3,
                 exchange=4, allowed=1, required=1, route=64, unknown=2, patrol=32, receipt=28,
                 ask=48,retry=32,capacity=312,repair=2,distances=1), "projection coverage")
    require(rows["read"] == [[str(value),str(missed),str(budget),str(value) if budget>missed else "?"]
                              for value in range(2) for missed in range(7) for budget in range(8)],
            "bounded recovery")
    lists = ["noSource","emptyView","omitted","duplicate","old","foreign","reordered","complete"]
    require(rows["roster"]==[[key,str(paid),str(1-paid) if key in lists[-2:] else "?"]
                             for key in lists for paid in range(2)],"entry enumeration mismatch")
    require(rows["boot"] == [["unavailable","?"],["old","?"],["unsettled","4"],["partial","1"],["all","0"]],
            "fresh roster")
    for values,receipt,step in zip(product([False,True], repeat=4),rows["journal"],rows["effect"],strict=True):
        require(receipt==[bits(*values),bits(all(values))],"two-authority acceptance")
        fresh,allowed,unknown,fenced=values
        require(step==[bits(*values),bits(fresh and allowed and not unknown and fenced),"1","1","?","?"],
                "atomic effect, acknowledgment and collision")
    wire = {}
    for name,flags,result in rows["wire"]:
        base, envelope, passed, failed = (c=="1" for c in flags)
        expected = dict(outline9=True,outline10=envelope,verdict9=passed or failed,
                        verdict10=passed and envelope,approval9=True,approval10=envelope,
                        consent7=True,readback7=passed)
        require(result == bits(base and expected[name]),"shape truth table")
        wire[name,flags] = result == "1"
    require(len(wire)==128, "shape duplicates")
    tables = {k:dict(rows[k]) for k in ["bytes","goal","repair"]}
    for values in product([False,True],repeat=4):
        a,b,c,d = values
        k = bits(*values)
        require(tables["bytes"][k]==bits(all(values)), "bytes decision")
        require(int(tables["goal"][k])==(0 if a and not b and not c and d else 6), "goal decision")
    require(tables["repair"]=={"0":"0","1":"1"}, "config-only")
    for kind in ("ask","retry","capacity"):
        require(len({tuple(r[:-1]) for r in rows[kind]})==len(rows[kind]),"duplicate " + kind)
    for value,key,decision in rows["ask"]:
        require(decision == bits(value=="0" and key=="1111"),"human readiness")
    for applied,key,decision in rows["retry"]:
        require(decision == bits(applied=="0" and key=="1111"),"trusted negative")
    for rate,arrival,count,cleared in rows["capacity"]:
        q=20
        for _ in range(int(count)):
            q=max(0,q+int(arrival)-int(rate))
        require(cleared==bits(q==0), "sampled crossing")
    require(rows["source"]==[["1","1"],["2","0"],["2","0"]],"revocation or cycle")
    require(len({r[0] for r in rows["route"]})==64,"action coverage")
    for key,o,i,w in rows["route"]:
        due,prereq,active,policy,_,remedy=(k=="1" for k in key)
        original=due and prereq and not active
        intake=active and policy
        require([o,i,w]==[bits(original),bits(intake),bits(original or intake or (active and remedy))],
                "different eligibilities")
    require(len({(r[0],r[1]) for r in rows["patrol"]})==32,"patrol combinations")
    for source,key,asked,issued in rows["patrol"]:
        due,prereq,held,current=(b=="1" for b in key)
        require(asked==bits(due and (source=="dispatch" or not held)) and
                issued==bits(due and prereq and not held and current),"patrol contradiction")
    require(len({tuple(r[:3]) for r in rows["receipt"]})==28,"receipt coverage")
    for completed,status,match,advances in rows["receipt"]:
        require(advances==bits(completed=="1" and 200<=int(status)<300 and match=="1"),"receipt interpretation")
    return rows,wire,tables["bytes"]


def compare_service(svc, rows, wire, material_table):
    require(svc["rev"]==SVC and len(svc["probes"])==20, "service coverage")
    for f,h in svc["inputs"].items():
        require(f in ("worker.rs","compare.rs","schemas.json") and material.sha((HERE/f).read_bytes())==h, "stale probe")
    require(len(svc["inputs"])==3, "probe hashes")
    schemas=json.loads((HERE/"schemas.json").read_bytes())
    byhash={cohort_input.sign(v):k for k,v in schemas.items()}
    results=[]
    for r in svc["probes"]:
        name=byhash[r["schemaHash"]]
        schema=schemas[name]
        p=r["syntheticPayload"]
        base=all(k in p and conformance(p[k],schema["properties"][k])
                 for k in schema["required"] if k not in ("artifactTransport","verificationResult"))
        transport="artifactTransport" in p and conformance(
            p["artifactTransport"], schemas["outline10"]["properties"]["artifactTransport"])
        key=bits(base,transport,p.get("verificationResult")=="passed",p.get("verificationResult")=="failed")
        ok=wire[name,key]
        require(r["result"]==("admitted" if ok else "schema_rejected") and r["fixtureTerminal"] is ok and
                r["submissions"]==int(ok), "service decision " + r["probe"])
        item={"name":r["probe"],"schema":name,"vector":key,"admitted":ok}
        if name in ("outline9","outline10"):
            facts=material.inspect(p,"local.md",material.sha(b"fixture note"))
            item["locallyRecoverable"]=material_table[bits(*facts.values())]=="1"
        results.append(item)
    require(len({r["name"] for r in results})==20, "probe identity")
    require({r["name"] for r in results if r.get("locallyRecoverable")}=={"new-match","new-base64"},
            "independent byte controls")
    worker=svc["worker"]
    require(len(worker)==13,"worker rows")
    traces=[[bits(r["activeCase"]),str(r["takeovers"]),str(r["epoch"]),bits(r["open"]),
             bits(r["unknown"]),str(r["wakes"])] for r in worker[:-1]]
    require(sorted(traces)==sorted(rows["worker"]),"worker transition projection")
    require([bits(worker[-1][k]) for k in ("stale","close","duplicate","unknown")]==rows["close"][0],
            "close projection")
    for r in svc["checks"].values():
        require(not (r["failed"] or r["exit"] or r["failures"]) and r["passed"]>0,"suite failed")
    return results


def compare_paths(paths,rows):
    require(paths["rev"]==SVC and paths["inputHash"]==cohort_input.sign(cohort_input.compiled()) and
            paths["sourceHash"]==material.sha((HERE/"paths.rs").read_bytes()),"path inputs")
    record=paths["record"]
    require(record["exit"]==0 and record["failed"]==0 and record["passed"]==1, "path suite")
    mapping=dict(zip(["config","full","platform-one","platform-two","review","failed-terminal","candidate"],
                     map(int,rows["distances"][0]),strict=True))
    mapping["old-negative"]=mapping["full"]
    graphs=json.loads((HERE/"graphs.json").read_bytes())
    observed=paths["paths"]
    require(len(observed)==8 and {r["mode"] for r in observed}==set(mapping), "path coverage")
    for r in observed:
        mode=r["mode"]
        name,source,target=routes.OBJECTIVES[RANK[mode]]
        g=graphs[name]
        s,t,edges,rank,_=routes.certificate(g,source,target)
        route=list(map(g["nodes"].index,r["trail"]))
        require(route[0]==s and route[-1]==t and all(e in edges for e in zip(route,route[1:])), "bad walk")
        require(r["cut"]==source and r["version"]==int(re.search(r"\d+$",name)[0]),"path binding")
        require(r["blockedAt"]==(4 if name.startswith("article") else 3) and r["intakes"]==0 and
                r["blockedGuard"]=="assistance_open" and r["sameActor"]==name.startswith("distribution"),
                "blocked cut")
        require(r["resolvedControl"] and not r["externalEvidence"] and r["terminal"]==(target in g["terminal"]),
                "endpoint distinction")
        require(len(route)-1==mapping[mode]==rank[s]==r["delta"]-1,"wrong path length")
        require(r["rejected"]=={"config":["config-without-git"],
                                "candidate":["old-payload","candidate-failed"]}.get(mode,[]),
                "negative controls")
    return {"full":sum(mapping[k]+1 for k in ("config","full","platform-one","platform-two")),
            "atReview":sum(mapping[k]+1 for k in ("config","review","platform-one","platform-two")),
            "cases":len(observed)}


def compare_matrix(paths, rows):
    test = paths["matrixTest"]
    require(test["binary_sha256"]==paths["record"]["binary_sha256"] and
            test["passed"]==1 and test["exit"]==test["failed"]==test["ignored"]==0 and
            paths["matrixHash"]==material.sha((HERE/"matrix.rs").read_bytes()),"matrix sources")
    observed = paths["matrix"]
    require([x["mask"] for x in observed]==list(range(16)), "missing input combination")
    names=["config","review","platform-one","platform-two"]
    paths_by_name={r["mode"]:r["trail"] for r in paths["paths"]}
    runs=[]
    actions=Counter()
    for sample in observed:
        mask=sample["mask"]
        frames=sample["frames"]
        require(sample["external"] is False and len(frames)==8,"round coverage")
        for step,frame in enumerate(frames):
            require(len(frame)==4,"roster")
            for i,(node,count,held,hit,action) in enumerate(frame):
                ready=bool(mask & 1<<i)
                trail=paths_by_name[names[i]]
                expected=min(step,len(trail)) if ready else 0
                phase=("init" if not step else "held" if not ready else "resolved" if step==1
                       else "commit" if step<=len(trail) else "stop")
                require(type(count) is int and count==expected and held is (not count) and
                        hit is (count==len(trail)) and node==trail[max(0,count-1)] and action==phase,
                        f"unexpected committed state {mask} {step} {i}")
                runs.append([str(mask),str(step),str(i),str(count),bits(held),bits(hit)])
                actions[action]+=1
    require(rows["chain"]==runs and actions["commit"]==96 and actions["resolved"]==32,
            "Lean versus PostgreSQL")
    return dict(samples=len(observed),observations=len(runs),actions=dict(actions),
                allSuppliedFirstGoalRound=next(n for n,f in enumerate(observed[-1]["frames"]) if all(t[3] for t in f)),
                realDelivery=False)


def compare_scheduler(sc,rows):
    require(sc["rev"]==CORE and sc["probeSha256"]==material.sha((HERE/"scheduler.mjs").read_bytes()),
            "scheduler code")
    o=sc["observation"]
    require([o[k] for k in ("foreign","owner","stale","rollback","delayed")] +
            list(map(str,o["revisions"])) == rows["schedule"][0], "scheduler differential")
    require(o["messageRoundTrip"] and o["sameId"] and o["sameSchedule"] and o["jobs"]==1 and
            o["occurrences"]==0 and not o["delivered"] and not o["actualWorkflowStarted"], "scheduler scope")


def compare_mission(exercise,svc):
    import differential
    m=exercise["mission"]
    require(exercise["svc"]==SVC and m["predecessor"]=="906e4e99a471b1241ba7c21e1b3cb41cf2c4551b",
            "exercise versions")
    require(exercise["controls"]==json.loads(json.dumps(differential.ablation())),"adviser controls")
    digest=svc["checks"]["49_assistance_decision_handoff_v1"]["binary_sha256"]
    images=exercise["images"]
    require(images["from"]==m["predecessor"] and images["to"]==SVC and
            images["current"]==digest and re.fullmatch(r"[a-f0-9]{64}",images["old"]) and
            images["old"]!=digest, "compiled artifacts")
    rejected=differential.compare_exercise(m,exercise["controls"],digest,images["old"])
    require(len(rejected)==14 and rejected==exercise["rejected"],"supervisor integrity")



def compare_cross_repo(ex,core,paths,rows):
    require(paths["thinReferenceRejected"] and not paths["record"]["exit"], "v10 rejected reference")
    require(ex["commits"]==["12ebeadb5aa04b9425b2eafb1e5e47e8918b4c06",
                             "c8b6e8e10cea536f2a8b926a7d0f95c1045a77e6",
                             "5d0ef12edd5d718d82eb6c7b1e1ab9d7c8c3e805"],"workbench sources")
    require(ex["probeSha256"]==material.sha((HERE/"exchange.mjs").read_bytes()),"exchange probe")
    result=ex["exchange"]
    thin=json.loads((HERE/"reference.json").read_bytes())
    require(result["localRef"]==thin and set(thin)==set(result["allowed"]),"exchange wire identity")
    controls=result["oldAfterNew"]
    require([controls[k] for k in ("duplicate","restart","revision","otherRoot")] ==
            [v[0] for v in rows["exchange"]],"exchange behavior")
    require(result["allowed"]==rows["allowed"][0],"reference vocabulary")
    shape=json.loads((HERE/"schemas.json").read_bytes())["outline10"]["properties"]["artifactTransport"]
    require(shape["required"]==rows["required"][0] and not conformance(thin,shape),"direct compatibility")
    require(result["conflicts"]==["CONTROL_PLANE_FIELD_NOT_ALLOWED","INLINE_BODY_FORBIDDEN"],"opposite direction")
    require(result["committedManifestMatches"] and result["sameContent"] and result["wireBytes"]<=4096 and
            not result["sentToRealConsumer"] and result["pinnedWithCurrent"]=="UNKNOWN_SPEC_FIELD",
            "manifest or transfer scope")
    require(result["rejected"]==["EMPTY_ARTIFACT","ROOT_MISMATCH","VERSION_EXPIRED","HASH_MISMATCH",
                                 "VERSION_MISMATCH"],"exchange controls")
    old,new=result["declared"],result["current"]
    require(old["workbenchId"]==new["workbenchId"] and old["manifestHash"]!=new["manifestHash"] and
            all(p["sameId"] and p["sameHash"] and p["budget"]==[1,0] for p in (old,new)),"spec version distinction")
    require(core["core"]==CORE and core["wb"]==ex["commits"][1] and
            core["probeSha256"]==material.sha((HERE/"runtime.mjs").read_bytes()),"runtime sources")
    require(core["committedManifest"]==ex["inputs"]["c8b6e8e1/projects/blog-publishing/workbench.manifest.json"],
            "fragment referenced bytes")
    require(len(core["theorems"])==len(core["audit"])==7 and "sorryAx" not in str(core["audit"]),
            "workbench theorem audit")
    require({k:v["pass"] for k,v in ex["tests"].items()}=={"declared":12,"current":37,"core":17}
            and {k:v["pass"] for k,v in core["tests"].items()}==
            {"reentry":14,"kernel":5,"owner":6,"resume":10,"engine":20},"upstream test coverage")
    for suite in [*ex["tests"].values(),*core["tests"].values()]:
        require(not any(suite[k] for k in ("fail","cancelled","skipped")), "upstream failures")
    control=core["control"]
    expect="open_durable_reconciliation_no_redispatch"
    require(not control["newPrompt"] and control["decision"]==expect and control["wake"] is None
            and control["effect"]=="effect_unknown","runtime reentry")
    unknown=dict(rows["unknown"])
    require(len({(r["state"],r["satisfied"]) for r in control["tests"]})==12 and
            all(unknown[bits(r["satisfied"])]==bits(r["action"]==expect) for r in control["tests"]),
            "unknown under terminal state")
    return {"coreDecisionTests":sum(v["pass"] for v in core["tests"].values()),
            "workbenchAndExchangeTests":sum(v["pass"] for v in ex["tests"].values()),
            "workbenchTheorems":len(core["theorems"]), "directFormatCompatible":False,
            "storeReopen":controls["restart"],"knownEffects":False}


def compare_resume(x, rows):
    require(x["svc"]==SVC and x["core"]==CORE and len(x["modules"])==33 and
            x["graph"]==cohort_input.sign(cohort_input.compiled()) and
            x["test"]["exit"]==x["test"]["failed"]==0 and x["test"]["passed"]==1,
            "resume build")
    require(x["probes"]=={k:material.sha((HERE/k).read_bytes())
                           for k in ("resume.rs","resume.mjs","paths.rs")},"resume adapters")
    data=x["observed"]
    require(data["deliveries"]==0 and data["outcomesAreSimulated"] is True,"live delivery")
    modes=("settled","fallback","evicted","lost","absent","pending")
    phases=[0,1,1,2,2,2,3,4,4,5]
    retry={2,4}
    require(rows["resume"]==[[mode,str(i),bits(mode in modes[:2]),bits(i in (0,2,4)),
                           bits(mode in modes[:2] and i in retry)]
                          for mode in modes for i in range(6)],"resume projection")
    limits=[[str(n),str(min(5,n)),str(1+min(5,n)),str(2+2*min(5,n)),"1",bits(n<5)] for n in range(7)]
    require(rows["limits"]==limits,"assistance limit projection")
    def ledger(item,mode,base,steps,advancing):
        settles=mode in modes[:2]
        sends=[]
        reads=[]
        trace=[]
        for i,phase in enumerate(steps):
            due=phase%2==0
            if phase and due and settles:
                reads.append([phase,base+2*(len(sends)-1)])
            add=i==0 or (settles and due and phase not in sends)
            if add:
                sends.append(phase)
            gen=len(sends)
            trace.append(dict(phase=phase,generation=gen,previous=base+2*(gen-1),
                    count=gen,seen=[gen-1] if gen>1 else [],
                    state="ACTIVE" if add else "NEEDS_REVIEW",
                    judgment=None if add else "run_ended_no_submission",
                    admissions=["admitted"] if add else ["already_attempted"] if due else []))
        require(item==dict(mode=mode,sends=sends,reads=reads,trace=trace), "ledger replay "+mode)
        if not advancing:
            require([(str(t["generation"]),str(t["previous"])) for t in trace if t["admissions"]==["admitted"]]
                    ==[(u[2],u[3]) for u in rows["limits"][:-1]],"loop counter")
    require([(r["family"],r["baseline"]) for r in data["results"]]==
            [("repair9",2),("article9",3),("distribution7",2),("distribution7",2)],"family coverage")
    for r in data["results"]:
        same=r["family"]=="distribution7"
        base=r["baseline"]
        require(r["management"]=="owner_obligation_not_managed" and r["stock"]=="assistance_status_conflict" and
                len(r["stages"])==len(r["experiments"])==6,"stock or management")
        for i,stage in enumerate(r["stages"]):
            available=(i!=5 or same)
            held=i in (1,3)
            proof=i in retry
            expected=dict(version=base+i,sameVisit=i!=5,timer="ACTIONABLE_NOW" if available else None,
                  due=i in (0,2,4),status=(None if not available else
                        "NONE_FOR_ACTOR" if held and not same else "AVAILABLE"),
                  readOnly="MISSING_EXECUTE_SCOPE" if available else None,readOnlyActions=0,
                  actorTransition=available and not held,ownerResolve=held,actorResolve=held and same,
                  evidence=[base+1,base+2] if proof else None,caseOrdinal=int(proof),
                  shiftedOrdinal=2 if i==4 else 0,sameVersionEvidence=False,
                  checks=[[m,m in modes[:2],proof,proof,proof,proof and m in modes[:2]] for m in modes])
            if i==2:
                expected["changed"]=[False]*6
            require(stage==expected,"authority or evidence at "+r["family"]+" "+str(i))
        for mode,item in zip(modes,r["experiments"],strict=True):
            ledger(item,mode,base,phases,True)
    cap=data["capped"]
    require(cap["management"]=="owner_obligation_not_managed" and cap["rejection"]=="assistance_limit_exceeded"
            and cap["baseline"]==2 and cap["views"]==
            [[2+i,True,i%2==0,i%2==0,i%2!=0] for i in range(11)],"cap or authorization")
    steps=[0,1,1,2,2,3,4,4,5,6,6,7,8,8,9,10,10,10]
    ledger(cap["trial"],"settled",2,steps,False)
    return dict(modules=33,stages=24,planChecks=144,staleChecks=24,isolatedPolls=24*len(phases),
                limitPolls=len(steps),limitGenerations=len(cap["trial"]["sends"]),
                visitChangedAtLimit=False,realDelivery=False)


def compare_retention(x, rows):
    require(x["core"]==CORE and x["probe"]==material.sha((HERE/"retention.mjs").read_bytes()) and
            len(x["pins"])==16 and x["control"]["cap"]==256,"retention test")
    expected=[]
    series=[]
    for same in (False,True):
        checks=[]
        for n in range(258):
            kept=not same or n<256
            checks.append(["settled","settled",True,True] if kept else ["evicted","never_existed",False,False])
            expected.append([bits(same),str(n),bits(kept),bits(kept)])
        series.append(dict(shared=same,rows=checks,restarts=[[n,*checks[n]] for n in [0,255,256,257]]))
    require(x["control"]["series"]==series and rows["retention"]==expected, "coupled key eviction")
    return dict(checks=len(expected),restarts=8,firstLoss=256,underCountPressureOnly=True)


def compare_duplicates(x,rows):
    require(x["svc"]==SVC and x["graph"]==cohort_input.sign(cohort_input.compiled()) and
            x["test"]["exit"]==x["test"]["failed"]==0 and x["test"]["passed"]==1 and
            x["pins"]=={k:material.sha((HERE/k).read_bytes()) for k in ("resume.rs","paths.rs","duplicates.rs")},
            "fork build")
    expected=[]
    for flags in product([False,True],repeat=6):
        fresh,complete,same,terminal,cancelled,archived=flags
        live=not (terminal or cancelled or archived)
        verdict="?" if not fresh else "1" if same and live else "0" if complete else "?"
        expected.append([bits(*flags),bits(live),verdict])
    require(rows["dupe"]==expected,"duplicate decision")
    decisions={s:(active,choice) for s,active,choice in rows["dupe"]}
    def snapshot(version,cancelled=False,archived=False):
        active,choice=decisions[bits(True,True,True,False,cancelled,archived)]
        require(active==choice, "lifecycle and domain differ")
        return dict(version=version,terminal=False,cancelled=cancelled,archived=archived,
                    assigned=0,denied=True,ownerActive=int(active),restrictedFields=9)
    require(x["observation"]==dict(before=snapshot(3),live=[snapshot(4),snapshot(5)],
            other=[snapshot(4,True),snapshot(5,True,True)],voided=snapshot(5,True),
            byteEquality=[True]*3,caseStatus="VOIDED",creatorAndPriorActor=True),"historical views")
    return dict(branches=3,sameBytes=3,schematicRows=len(expected),authoritativeSeparation=True)


def verify(evidence):
    proof,svc,paths,sc,exercise = (evidence[k] for k in ("proof","service-v3","paths","scheduler","exercise"))
    pins=json.loads((HERE/"sources.lock.json").read_bytes())
    core=evidence["runtime"]
    require(pins==dict(retention=evidence["retention"]["pins"],resume=evidence["resume"]["modules"],scheduler=sc["moduleHashes"],runtime=core["files"],workbench=core["wbSha256"],
                       audit=core["audit"],exchange=evidence["exchange-test"]["inputs"],svcHelper=svc["fixture_sha256"]),
            "different fixture or upstream source")
    require(all(r["postgres"].startswith("16") and re.fullmatch(r"[0-9a-f]{64}",r["binary_sha256"])
                for r in [*svc["checks"].values(),paths["record"],paths["matrixTest"],evidence["resume"]["test"],evidence["duplicates"]["test"]]),"database or build receipt")
    rows,wire,table=vectors(proof)
    probes=compare_service(svc,rows,wire,table)
    bounds=compare_paths(paths,rows)
    matrix=compare_matrix(paths,rows)
    compare_scheduler(sc,rows)
    cross=compare_cross_repo(evidence["exchange-test"],evidence["runtime"],paths,rows)
    compare_mission(exercise,svc)
    require({k:(r["passed"],r["ignored"]) for k,r in svc["checks"].items()}==
            {"08_responsibility_register_guards":(5,0),"41_responsibility_lease_and_archive":(2,0),
             "25_workflow_assistance":(33,0),"46_owner_obligations":(54,0),
             "49_assistance_decision_handoff_v1":(16,1),"worker":(1,0),"compare":(1,0)}, "suite counts")
    return {"duplicates":compare_duplicates(evidence["duplicates"],rows),"retention":compare_retention(evidence["retention"],rows),"resume":compare_resume(evidence["resume"],rows),"cross":cross,"theorems":proof["count"],"vectorCount":len(proof["replay"]),
            "families":{k:len(v) for k,v in rows.items()},"pathBounds":bounds,"recoveryMatrix":matrix,"probes":probes,
            "admittedByteClaims":sum(r["admitted"] and "locallyRecoverable" in r for r in probes),
            "matchedBytes":sum(bool(r.get("locallyRecoverable")) for r in probes),
            "projectTests":sum(r["passed"] for k,r in svc["checks"].items() if k not in ("worker","compare")),
            "differentialTestBinaries":5,"mission":{"executions":1,"rejected":len(exercise["rejected"])},
            "schedulerModules":len(sc["moduleHashes"]),"productionAcceptance":"UNPROVEN"}


def reject_changes(evidence):
    negatives=[]
    def mutate(name,component,path,change):
        altered=deepcopy(evidence)
        target=altered[component]
        for step in path[:-1]:
            target=target[step]
        target[path[-1]]=change(target[path[-1]])
        try:
            verify(altered)
        except (ValueError,KeyError,RuntimeError):
            negatives.append(name)
        else:
            raise AssertionError("missed " + name)

    mutate("missing-cancellation","duplicates",["observation","voided","cancelled"],lambda _:False)
    mutate("restricted-overreach","duplicates",["observation","other",0,"restrictedFields"],lambda _:11)
    mutate("phantom-duplicate","duplicates",["observation","other",1,"ownerActive"],lambda _:1)
    mutate("worklist-as-roster","duplicates",["observation","live",0,"assigned"],lambda _:1)
    mutate("different-visibility","duplicates",["observation","byteEquality",2],lambda _:False)
    mutate("lost-terminal-proof","retention",["control","series",1,"rows",256,3],lambda _:True)
    mutate("independent-lookup","retention",["control","series",1,"restarts",2,2],lambda _:"settled")
    mutate("unrelated-eviction","retention",["control","series",0,"rows",256,0],lambda _:"evicted")
    mutate("pending-overridden","resume",["observed","results",0,"stages",2,"checks",5,5],lambda _:True)
    mutate("wrong-cut","resume",["observed","results",2,"stages",4,"shiftedOrdinal"],lambda _:1)
    mutate("duplicate-resume","resume",["observed","results",0,"experiments",0,"sends"],lambda a:a+[4])
    mutate("unsettled-resume","resume",["observed","results",3,"experiments",4,"trace",3,"generation"],lambda _:2)
    mutate("stale-plan","resume",["observed","results",1,"stages",2,"changed",0],lambda _:True)
    mutate("stock-on-owner-pending","resume",["observed","results",3,"stock"],lambda _:"ok")
    mutate("unbounded-help","resume",["observed","capped","rejection"],lambda _:"ok")
    mutate("receipt-as-delivery","resume",["observed","outcomesAreSimulated"],lambda _:False)
    mutate("missing-scheduler-module","scheduler",["moduleHashes"],lambda m:dict(list(m.items())[1:]))
    mutate("mixed-build","exercise",["mission","predecessor_sha256"],lambda x:"0"*64)
    mutate("unearned-unblock","paths",["matrix",0,"frames",1,0,2],lambda _:False)
    mutate("progress-for-neighbor","paths",["matrix",1,"frames",2,1,1],lambda _:1)
    mutate("draft-auto-publish","paths",["matrix",15,"frames",6,1,0],lambda _:"publishing")
    mutate("early-success","paths",["paths",0,"trail"],lambda t:[t[0],t[-1]])
    mutate("false-receipt","paths",["paths",1,"externalEvidence"],lambda _:True)
    mutate("failure-as-success","paths",["paths",7,"trail"],lambda t:t[:-1]+["done"])
    mutate("duplicate","service-v3",["probes",0,"submissions"],lambda n:n+1)
    mutate("accepted-without-body","service-v3",["probes",1,"result"],lambda _:"admitted")
    mutate("tampered-bytes","service-v3",["probes",4,"syntheticPayload","artifactTransport","body"],lambda s:s+"!")
    mutate("wake-instead-of-receipt","service-v3",["worker",0,"wakes"],lambda n:n+1)
    mutate("unknown-as-done","service-v3",["worker",12,"unknown"],lambda _:False)
    mutate("rollback-ABA","scheduler",["observation","revisions",2],lambda _:1)
    mutate("stale-owner","scheduler",["observation","delayed"],lambda _:"ok")
    def row(start):
        return next(i for i,item in enumerate(evidence["proof"]["replay"]) if item.startswith(start+","))
    mutate("wire-version","proof",["replay",row("wire")],lambda _:"wire,outline9,0000,1")
    mutate("omitted-order","proof",["replay",row("roster,omitted")],lambda _:"roster,omitted,0,0")
    mutate("outage-as-empty","proof",["replay",row("boot")],lambda _:"boot,unavailable,0")
    mutate("blind-decision","proof",["replay",row("read")],lambda _:"read,0,0,0,0")
    mutate("unreviewed","proof",["replay",row("journal")],lambda _:"journal,0000,1")
    mutate("late-effect","proof",["replay",row("effect")],lambda _:"effect,0000,0,2,1,?,?")
    mutate("modified-audit","proof",["audit",0],lambda line:line.replace("Route.lower","Route.false"))
    mutate("foundation-drift","proof",["imports","Agent.Readback"],lambda h:"0"*64)
    mutate("untracked-assumption","proof",["axioms"],lambda x:x+["opaqueFact"])
    mutate("forged-acceptance","exercise",["mission","original","submissions"],lambda _:2)
    mutate("unproved-delivery","exchange-test",["exchange","sentToRealConsumer"],lambda _:True)
    mutate("lost-on-restart","exchange-test",["exchange","oldAfterNew","restart"],lambda _:"ok")
    mutate("exchange-scope","exchange-test",["exchange","localRef","version"],lambda _:"changed")
    mutate("unknown-replayed","runtime",["control","newPrompt"],lambda _:True)
    mutate("field-contract","paths",["thinReferenceRejected"],lambda _:False)
    return negatives


def load(folder):
    return {k:json.loads((folder/(k+".json")).read_bytes())
            for k in ("proof","service-v3","paths","scheduler","exercise","exchange-test","runtime","resume","retention","duplicates")}


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("evidence",type=Path)
    parser.add_argument("--reprove",action="store_true")
    a=parser.parse_args()
    data=load(a.evidence)
    if a.reprove:
        replay=check.verify()
        # The checked release and its commit must match. Its platform may differ.
        require(replay | {"compiler":data["proof"]["compiler"]} == data["proof"], "proof replay changed")
    result=verify(data)
    result["negativeControls"]=reject_changes(data)
    print(json.dumps(result,ensure_ascii=False,indent=2))


if __name__=="__main__":
    main()
