"""A synthetic FIFO pressure control using only the installed, pinned modules."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import sys
import tempfile

HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE))
from runtime_check import APP,CORE,REV,read,sha,POLICY,require


def exercise():
    pins={}
    with tempfile.TemporaryDirectory() as td:
        root=Path(td).resolve()

        def copy(path):
            rel=str(path)
            if rel in pins:
                return
            require(not path.is_absolute() and path.parts[0]=="packages" and ".." not in path.parts,"module path")
            data=read(CORE,REV,rel)
            require(data==(APP/path).read_bytes(),"installed code differs")
            pins[rel]=sha(data)
            (root/path).parent.mkdir(parents=True,exist_ok=True)
            (root/path).write_bytes(data)
            for name in re.findall(r"""(?:from |import )['"](\.[^'"]+\.js)['"]""",data.decode()):
                copy((root/path.parent/name).resolve().relative_to(root))

        for name in ("store","capacity","durable-file"):
            copy(Path("packages/agent-router/src/reconciliation")/(name+".js"))
        copy(Path("packages/workflow-execution/src/owner-assistance-resume-engine.js"))
        (root/"package.json").write_text('{"type":"module"}')
        source=HERE/"retention.mjs"
        shutil.copyfile(source,root/source.name)
        node=Path(os.environ.get("CORE_NODE","/usr/local/libexec/agent-core/node-runtime/bin/node"))
        cmd=["/usr/bin/sandbox-exec","-D","WORK="+str(root),"-D","REAL="+str(Path.home()/".local/services"),
             "-p",POLICY,node,source.name]
        result=sp.check_output(cmd,cwd=root,env=dict(PATH="/usr/bin:/bin",HOME=td,TMPDIR=td),
                               stdin=sp.DEVNULL,timeout=60)
        return dict(core=REV,pins=pins,probe=sha(source.read_bytes()),control=json.loads(result))


if __name__=="__main__":
    print(json.dumps(exercise(),indent=2))
