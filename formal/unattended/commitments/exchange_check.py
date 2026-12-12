"""Read two explicit Git revisions. Execute only in a private network-free fixture."""
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import tempfile

HERE = Path(__file__).resolve().parent
CORE = Path(os.environ.get("CORE_SOURCE", Path.home()/"workspace/project/dsh-agent-core"))
WB = Path(os.environ.get("WORKBENCH_SOURCE", Path.home()/".codex/worktrees/hybrid-manifest-20261212/mayf3-hybrid-workbench"))
DECLARED="12ebeadb5aa04b9425b2eafb1e5e47e8918b4c06"
CURRENT="c8b6e8e10cea536f2a8b926a7d0f95c1045a77e6"
TRANSPORT="5d0ef12edd5d718d82eb6c7b1e1ab9d7c8c3e805"
NODE=shutil.which("node")
POLICY="""(version 1)
(allow default)
(deny network*)
(deny file-write*)
(allow file-write* (subpath (param "WORK")) (literal "/dev/null"))
(deny file-read* (subpath (param "REAL")))
"""


def sha(b):
    return hashlib.sha256(b).hexdigest()


def take_input(binding):
    if binding is not None:
        # Optional in-memory material supplied by a separate private reader.
        return binding
    data=b"fixture note"
    return dict(domain="f9b5682c",owner="8b44befd",root="local",sourceVisit="from",
                version="example",bytes=base64.b64encode(data).decode(),hash=sha(data))


def execute(binding):
    os.umask(0o077)
    pins={}
    def read(repo,rev,name):
        data=sp.check_output(["git","--no-optional-locks","-C",repo,"show",rev+":"+name],
            env=dict(PATH="/usr/bin:/bin",GIT_ALLOW_PROTOCOL="",GIT_NO_LAZY_FETCH="1",
                     GIT_TERMINAL_PROMPT="0"),timeout=12)
        pins[rev[:8]+"/"+name]=sha(data)
        return data

    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp).resolve()
        env=dict(HOME=str(root),TMPDIR=str(root),PATH=str(Path(NODE).parent)+":/usr/bin:/bin",
                 GIT_CONFIG_NOSYSTEM="1",GIT_CONFIG_GLOBAL="/dev/null",GIT_CEILING_DIRECTORIES=str(root),
                 GIT_ALLOW_PROTOCOL="",GIT_NO_LAZY_FETCH="1",GIT_TERMINAL_PROMPT="0",LC_ALL="C")
        def write(name,b):
            path=root/name
            path.parent.mkdir(parents=True,exist_ok=True)
            path.write_bytes(b)
        def call(*args, stdin=None):
            result=sp.run(["/usr/bin/sandbox-exec","-D","WORK="+str(root),"-D",
                "REAL="+str(Path.home()/".local/services"),"-p",POLICY,NODE,*args],
                cwd=root,env=env,capture_output=True,input=stdin,timeout=100)
            if result.returncode:
                # No raw attachment or body bytes in error reports.
                if stdin is not None and binding is not None:
                    raise RuntimeError("exchange assertion failed, inspect synthetic controls first")
                text=(result.stdout+result.stderr).decode(errors="replace")
                raise RuntimeError("\n".join(l for l in text.splitlines() if "not ok" in l or
                                              "error:" in l or "Error:" in l)[-1100:] or text[-480:])
            return result.stdout

        def suite(name):
            tap=call("--test","--test-reporter=tap",name).decode()
            fields={k:int(v) for k,v in re.findall(r"^# (pass|fail|cancelled|skipped) (\d+)",tap,re.M)}
            if not fields.get("pass") or fields["fail"] or fields["cancelled"] or fields["skipped"]:
                raise RuntimeError("incomplete suite " + name)
            return fields
        tests={}
        for name,rev in (("declared",DECLARED),("current",CURRENT)):
            sub="tools/workbench-provisioner/"
            for file in ("provisioner.mjs","cli.mjs","fixtures/blog-domain.spec.json",
                         "workbench.spec.schema.json","provisioner.test.mjs"):
                data=read(WB,rev,sub+file)
                write(name+"/"+sub+file,data)
                if file in ("provisioner.mjs","fixtures/blog-domain.spec.json"):
                    write(name+"/"+file,data)
            if name=="current":
                for file in ("workbench.spec.json","workbench.manifest.json","itops-fragments.json"):
                    data=read(WB,rev,"projects/blog-publishing/"+file)
                    write(name+"/projects/blog-publishing/"+file,data)
                    write(name+"/"+file,data)
            tests[name]=suite(name+"/"+sub+"provisioner.test.mjs")
        for f in ("src/index.js","test/transport-morphism.test.js"):
            write("core/"+f,read(CORE,TRANSPORT,"packages/transport-morphism/"+f))
        write("core/package.json",b'{"type":"module"}')
        tests["core"]=suite("core/test/transport-morphism.test.js")
        write("exchange.mjs",(HERE/"exchange.mjs").read_bytes())
        data=take_input(binding)
        result=json.loads(call("exchange.mjs",stdin=json.dumps(data).encode()))
        if not result["sameContent"] or result["sourceDigest"]!=data["hash"]:
            raise ValueError("exchange parity")
        return dict(commits=[DECLARED,CURRENT,TRANSPORT],inputs=pins,tests=tests,
                    probeSha256=sha((HERE/"exchange.mjs").read_bytes()),exchange=result,
                    material="referenced bytes" if binding else "synthetic")


if __name__=="__main__":
    print(json.dumps(execute(None),ensure_ascii=False,indent=2))
