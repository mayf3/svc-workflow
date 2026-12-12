"""Compare equal-version historical participant details after a private database fork."""
import json
from pathlib import Path
import shutil
import sys
import tempfile

HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE))
from resume_check import b,isolate,REV,compiled,sign,sha,require


def run():
    b.setup()
    inputs=compiled()
    with tempfile.TemporaryDirectory(dir=b.WORK,prefix='fork-') as td:
        root=Path(td)
        b.archive(REV,root)
        tests=root/"tests"
        dest=tests/"fixture"
        dest.mkdir()
        shutil.copyfile(tests/"25_workflow_assistance/helpers.rs",dest/"mod.rs")
        (dest/"all.json").write_text(json.dumps(inputs,sort_keys=True,ensure_ascii=False))
        for file in ("reference.json","resume.rs","duplicates.rs"):
            shutil.copyfile(HERE/file,dest/file)
        (tests/"duplicates.rs").write_text((HERE/"paths.rs").read_text()+
            '\ninclude!("fixture/resume.rs");\ninclude!("fixture/duplicates.rs");\n')
        digest=b.build(root,"commitments",["duplicates"])["duplicates"]
        binary=b.WORK/"bin/commitments_duplicates"
        record,logs=isolate.run(binary,("--exact","lifecycle_fork"),source=root)
        if record["exit"] or record["failed"] or record["binary_sha256"]!=digest:
            raise RuntimeError(logs[-1500:])
        receipt,=[json.loads(l.split("FORK ",1)[1]) for l in logs.splitlines() if "FORK " in l]
        return dict(svc=REV,graph=sign(inputs),test=record,observation=receipt,
                    pins={x:sha((HERE/x).read_bytes()) for x in ("resume.rs","paths.rs","duplicates.rs")})


if __name__=="__main__":
    print(json.dumps(run(),indent=2))
