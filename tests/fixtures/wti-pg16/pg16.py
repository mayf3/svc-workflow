"""Disposable PG16 lab. Local image only, no host mounts, published ports or network.
Single private socket adapter for clients on macOS whose SysV IPC is unavailable.
No packet inspection. Each docker exec is bound to the full ID of our container.
"""
import json, os, sys, time, socket, subprocess as sp, pwd, re, secrets, threading
from pathlib import Path
IMAGE='sha256:1a6ab3f5345eb6dbe04a1349529caabdb0ab09293a09590fad07b2246bfa4b54'
CLI='/Applications/Docker.app/Contents/Resources/bin/docker'
MAX_PENDING_CONNECTIONS=64
RELAY=r"""
use strict; use IO::Socket::UNIX;
my $s=IO::Socket::UNIX->new(Peer=>'/tmp/wti/.s.PGSQL.'.$ARGV[0]) or die;
my $mask=''; vec($mask,0,1)=1; vec($mask,fileno($s),1)=1;
while(1) {
 my $r=$mask; select($r,undef,undef,5) or next;
 for my $in (\*STDIN,$s) {
   next unless vec($r,fileno($in),1);
   my $buf; my $n=sysread($in,$buf,65536); exit unless $n;
   my $out=fileno($in)==0 ? $s : \*STDOUT;
   my $off=0; while($off<$n) {my $w=syswrite($out,$buf,$n-$off,$off); exit unless $w; $off+=$w}
 }
}
"""
def check(x):
    if not x: raise RuntimeError("private PG boundary")
def until(fn,secs=8):
    limit=time.monotonic()+secs
    while not fn():
        check(time.monotonic()<limit)
        time.sleep(.07)
def cmd(*args):
    return sp.check_output(docker+list(args),env=env,stderr=sp.DEVNULL,stdin=sp.DEVNULL,timeout=14,text=True).strip()
def info(cid):
    check(re.fullmatch('[0-9a-f]{64}',cid))
    c=json.loads(cmd('inspect','--type=container',cid))[0]
    check(c['Id']==cid and c['Image']==IMAGE and c['Config']['Labels']['wti.lab']==nonce)
    check(c['HostConfig']['NetworkMode']=='none' and not c['HostConfig']['PortBindings'])
    check(c['HostConfig']['ReadonlyRootfs'] and all(x['Type']=='tmpfs' for x in c['Mounts']))
    check(c['Config']['User']=='postgres' and c['State']['Running'])
def verify(cid):
    info(cid)
    read=cmd('exec',cid,'/bin/sh','-ec',
             'test -S /tmp/wti/.s.PGSQL.$1 && head -1 /tmp/wti/data/postmaster.pid && cat /proc/1/comm','pg',port)
    check(read.split()==['1','postgres'])
    return 1
def drop(cid):
    cmd('stop','--signal','SIGINT','--timeout','5',cid)
    until(lambda: cid not in cmd('ps','-aq','--no-trunc','--filter','id='+cid))
def relay(client,cid):
    with client:
        p=sp.Popen(docker+['exec','-i',cid,'perl','-e',RELAY,port],env=env,stdin=client,stdout=client,stderr=sp.DEVNULL)
        try: p.wait(timeout=3600)
        except sp.TimeoutExpired:
            p.terminate()
            p.wait(timeout=5)
def serve(cid,parent,token):
    global nonce
    nonce=token
    check(verify(cid)==1)
    with socket.socket(socket.AF_UNIX) as listener:
        listener.bind(str(sock))
        os.chmod(sock,0o700)
        listener.listen(MAX_PENDING_CONNECTIONS)
        listener.settimeout(.25)
        try:
            while state.exists():
                try: os.kill(parent,0)
                except ProcessLookupError:
                    info(cid)
                    drop(cid)
                    return
                try: client,_=listener.accept()
                except socket.timeout: continue
                threading.Thread(target=relay,args=(client,cid),daemon=True).start()
        finally:
            sock.unlink(missing_ok=True)
def start():
    global nonce
    check(not state.exists() and not sock.exists())
    nonce=secrets.token_hex(16)
    boot="""mkdir /tmp/wti; chmod 700 /tmp/wti
    initdb -D /tmp/wti/data -U "$1" --locale=C -E UTF8 --auth-local=trust --auth-host=reject --no-sync >/dev/null
    exec postgres -D /tmp/wti/data -h '' -k /tmp/wti -p "$2" -c unix_socket_permissions=0700 -c log_min_messages=panic -c log_min_error_statement=panic -c log_statement=none -c shared_buffers=32MB"""
    cid=cmd('run','--rm','-d','--pull=never','--network','none','--read-only','--cap-drop','ALL',
        '--security-opt','no-new-privileges','--user','postgres','--label','wti.lab='+nonce,
        '--tmpfs','/tmp:rw,nosuid,nodev,mode=1777,size=768m','--tmpfs','/var/lib/postgresql/data:rw,mode=0700',
        '--entrypoint','/bin/sh',IMAGE,'-ec',boot,'pg',user,port)
    try:
        info(cid)
        def ready():
            try: return verify(cid)
            except sp.CalledProcessError: return False
        until(ready)
        with state.open('x') as f: json.dump([cid,nonce,port,user],f)
        p=sp.Popen([sys.executable,'-I','-B',str(Path(__file__).resolve()),'serve',str(root),port,user,cid,str(os.getppid()),nonce],
                   cwd=root,env=env,start_new_session=True,stdin=sp.DEVNULL,stdout=sp.DEVNULL,stderr=sp.DEVNULL)
        until(lambda:sock.is_socket() or p.poll() is not None)
        check(p.poll() is None and sock.is_socket())
        print(1)
    except BaseException:
        state.unlink(missing_ok=True)
        drop(cid)
        raise
if __name__=='__main__':
    os.umask(0o077)
    action,folder,port,user=sys.argv[1:5]
    root=Path(folder).resolve(strict=True)
    check(os.getuid()>0 and root.parent==Path('/private/tmp') and root.stat().st_uid==os.getuid() and root.stat().st_mode%512==448)
    check(root.name.startswith({'wti_setup':'wti-svc-','wti_admin':'auth-wti-'}[user]) and re.fullmatch('[a-zA-Z0-9_-]+',root.name))
    check(str(int(port))==port and 1024<int(port)<65536)
    host=Path(pwd.getpwuid(os.getuid()).pw_dir)/'.docker/run/docker.sock'
    check(host.is_socket() and host.stat().st_uid==os.getuid())
    docker=[CLI,'--host','unix://'+str(host)]
    env={'HOME':str(root),'PATH':'/usr/bin:/bin:/usr/local/bin:/opt/homebrew/bin','LANG':'C'}
    state=root/'.wti-pg-lab'
    sock=root/('.s.PGSQL.'+port)
    if action=='start': start()
    elif action=='serve': serve(sys.argv[5],int(sys.argv[6]),sys.argv[7])
    else:
        check(state.is_file() and not state.is_symlink())
        cid,nonce,p,u=json.loads(state.read_text())
        check((p,u)==(port,user))
        if action=='verify':
            check(sock.is_socket())
            print(verify(cid))
        elif action=='stop':
            info(cid)
            drop(cid)
            state.unlink()
            until(lambda:not sock.exists())
        else: raise ValueError()
