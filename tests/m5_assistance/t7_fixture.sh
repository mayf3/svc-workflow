#!/bin/sh
case "$1:$2:$3" in
  check-escalate:--node-key:external)
    echo '{"allowed":true,"effect":"external"}'
    exit 0 ;;
  check-escalate:--node-key:task)
    echo '{"allowed":false,"effect":"pureInternal","code":"t3_escalation_locked"}'
    exit 2 ;;
  *) exit 3 ;;
esac
