#!/bin/sh
# Re-drives the serve-side variants (clean n1..n7) after the ui copy fix.
HERE=$(cd "$(dirname "$0")" && pwd)
cd "$HERE"
for v in clean n1 n2 n3 n4 n5 n6 n7; do
  echo "== $v $(date +%T)" >> drive-r29.log
  sh run29.sh "$v" >> drive-r29.log 2>&1
done
/usr/bin/python3 -I summarize29.py > SUMMARY-r29.txt
echo "REDO DONE $(date +%T)" >> drive-r29.log
