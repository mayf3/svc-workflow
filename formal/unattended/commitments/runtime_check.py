"""Isolated Core delivery classification and the workbench's own Lean audit."""
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile

HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE))
from scheduler_check import APP,CORE,REV
from exchange_check import CURRENT,WB,POLICY,sha
from check import LEAN,DISALLOWED
from routes import require


def read(repo,rev,path):
    return sp.check_output(["git","--no-optional-locks","-C",repo,"show",rev+":"+path],
            env=dict(PATH="/usr/bin:/bin",GIT_ALLOW_PROTOCOL="",GIT_NO_LAZY_FETCH="1",
                     GIT_TERMINAL_PROMPT="0"),timeout=14)


def run():
    os.umask(0o077)
    files={}
    suites={"reentry":"workflow-execution/test/delivery-reentry.test.js",
            "kernel":"workflow-execution/test/responsibility-kernel.test.js",
            "owner":"production-runtime/test/workflow-owner-assistance-wake.test.js",
            "resume":"workflow-execution/test/owner-assistance-resume.test.js",
            "engine":"workflow-execution/test/owner-assistance-resume-engine.test.js"}
    for rel in [*suites.values(),"workflow-execution/src/engine.js","workflow-execution/src/delivery-reentry.js",
                "workflow-execution/src/responsibility-kernel.js","workflow-execution/src/owner-assistance-resume.js",
                "workflow-execution/src/owner-assistance-resume-engine.js","production-runtime/src/workflow-execution-runtime.js"]:
        path="packages/"+rel
        data=read(CORE,REV,path)
        require(data==(APP/path).read_bytes(),path+" drift")
        files[path]=sha(data)
    node=Path(os.environ.get("CORE_NODE","/usr/local/libexec/agent-core/node-runtime/bin/node"))
    with tempfile.TemporaryDirectory() as td:
        work=Path(td).resolve()
        env=dict(HOME=str(work),TMPDIR=str(work),PATH="/usr/bin:/bin",LC_ALL="C")
        def call(*args):
            cmd=["/usr/bin/sandbox-exec","-D","WORK="+str(work),"-D",
                 "REAL="+str(Path.home()/".local/services"),"-p",POLICY,node,*args]
            r=sp.run(cmd,cwd=work,env=env,capture_output=True,text=True,timeout=110)
            require(not r.returncode,r.stderr[-520:]+r.stdout[-500:])
            return r.stdout
        results={}
        for name,path in suites.items():
            # The sixth kernel test binds an HTTP server. Scope this run to
            # the five pure kernel tests. Web I/O stays disabled throughout.
            filters=["--test-name-pattern=^WPB-B2-JS"] if name=="kernel" else []
            logs=call("--test","--test-reporter=tap",*filters,APP/"packages"/path)
            counts={k:int(v) for k,v in re.findall(r"^# (pass|fail|cancelled|skipped) (\d+)",logs,re.M)}
            require(counts["pass"]>0 and counts["fail"]==0 and counts["cancelled"]==0,path+" count")
            results[name]=counts
        actual=json.loads(call(HERE/"runtime.mjs",APP))
        wb=read(WB,CURRENT,"tools/workbench-provisioner/Manifest.lean")
        require(not re.search(DISALLOWED,wb),"workbench proof")
        (work/"Manifest.lean").write_bytes(wb)
        env["LEAN_PATH"]=str(work)
        logs=sp.check_output([LEAN,"-j1","-DwarningAsError=true","Manifest.lean"],
                             cwd=work,env=env,text=True,timeout=60)
        names=re.findall(r"^theorem (\w+)",wb.decode(),re.M)
        require(len(names)==7 and all(name+"'" in logs for name in names) and "sorryAx" not in logs, "theorem check")
        uses={a.strip() for group in re.findall(r"\[([^\]]+)\]",logs) for a in group.split(",")}
        require(uses<={"propext","Classical.choice","Quot.sound"},"workbench assumptions")
        pin=read(WB,"21ef42bd6ab6a58a24307477608eb0c47ee8c612","projects/blog-publishing/workbench.manifest.json")
        require(pin==read(WB,CURRENT,"projects/blog-publishing/workbench.manifest.json"),"referenced manifest")
        return dict(core=REV,files=files,probeSha256=sha((HERE/"runtime.mjs").read_bytes()),tests=results,
                    node=call("--version").strip(),control=actual,wb=CURRENT,wbSha256=sha(wb),
                    committedManifest=sha(pin),theorems=names,audit=logs.splitlines())


if __name__=="__main__":
    print(json.dumps(run(),ensure_ascii=False,indent=2))
