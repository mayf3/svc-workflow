"""Replay real serialized application responses through Core without a delivery service."""
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE),str(HERE.parent)]
from svc_probe import b, isolate, REV
from cohort_input import compiled, sign, require
from scheduler_check import APP, CORE, REV as INSTALLED
from runtime_check import read
from exchange_check import POLICY, sha

def modules():
    prefix="packages/workflow-execution/src/"
    files=sp.check_output(["git","--no-optional-locks","-C",CORE,"ls-tree","-r","--name-only",
                           INSTALLED,"--",prefix,"packages/scheduler/src/store/lock.js"],
                          env=dict(PATH="/usr/bin:/bin",GIT_ALLOW_PROTOCOL="",GIT_NO_LAZY_FETCH="1",
                                   GIT_TERMINAL_PROMPT="0"),text=True,timeout=12).splitlines()
    require(len(files)==33,"pinned module list")
    return files


def observe():
    b.setup()
    inputs=compiled()
    with tempfile.TemporaryDirectory(dir=b.WORK,prefix="res-") as td:
        root=Path(td)
        b.archive(REV,root)
        tests=root/"tests"
        dest=tests/"fixture"
        dest.mkdir()
        shutil.copyfile(tests/"25_workflow_assistance/helpers.rs",dest/"mod.rs")
        (dest/"all.json").write_text(json.dumps(inputs,sort_keys=True,ensure_ascii=False))
        shutil.copyfile(HERE/"reference.json",dest/"reference.json")
        shutil.copyfile(HERE/"resume.rs",dest/"resume.rs")
        (tests/"resume.rs").write_text((HERE/"paths.rs").read_text()+'\ninclude!("fixture/resume.rs");\n')
        digest=b.build(root,"commitments",["resume"])["resume"]
        binary=b.WORK/"bin/commitments_resume"
        record,logs=isolate.run(binary,("--exact","resume_contract"),source=root)
        if record["exit"] or record["failed"] or record["binary_sha256"]!=digest:
            raise RuntimeError(logs[-1850:])
        records=[json.loads(l.split("RESUME ",1)[1]) for l in logs.splitlines() if "RESUME " in l]
        require(len(records)==4 and all(len(r["views"])==6 for r in records),"input coverage")
        caps=[json.loads(l.split("CAP ",1)[1]) for l in logs.splitlines() if "CAP " in l]
        require(len(caps)==1 and len(caps[0]["views"])==11,"cap coverage")
        return record,dict(records=records,budget=caps[0])


def consume(records):
    with tempfile.TemporaryDirectory() as td:
        home=Path(td).resolve()
        hashes={}
        for path in modules():
            s=read(CORE,INSTALLED,path)
            require((APP/path).read_bytes()==s,"installed engine mismatch")
            (home/path).parent.mkdir(parents=True,exist_ok=True)
            (home/path).write_bytes(s)
            hashes[path]=sha(s)
        (home/"package.json").write_text('{"type":"module"}')
        shutil.copyfile(HERE/"resume.mjs",home/"resume.mjs")
        node=Path(os.environ.get("CORE_NODE","/usr/local/libexec/agent-core/node-runtime/bin/node"))
        env=dict(PATH="/usr/bin:/bin",HOME=td,TMPDIR=td,LC_ALL="C")
        cmd=["/usr/bin/sandbox-exec","-D","WORK="+str(home),"-D","REAL="+str(Path.home()/".local/services"),
             "-p",POLICY,node,home/"resume.mjs"]
        result=sp.check_output(cmd,cwd=home,env=env,input=json.dumps(records).encode(),timeout=90)
        return hashes,json.loads(result)


def main():
    suite,observed=observe()
    pins,result=consume(observed)
    print(json.dumps({"svc":REV,"core":INSTALLED,"modules":pins,"test":suite,"graph":sign(compiled()),
                      "probes":{k:sha((HERE/k).read_bytes()) for k in ("resume.rs","resume.mjs","paths.rs")},
                      "observed":result},indent=2))


if __name__=="__main__":
    main()
