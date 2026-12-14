#!/bin/sh
# Drives all r29 variants sequentially, then summarizes. Log: drive-r29.log
HERE=$(cd "$(dirname "$0")" && pwd)
cd "$HERE"
for v in clean n1 n2 n3 n4 n5 n6 n7 n8 n9 n10 n11 n12; do
  echo "== $v $(date +%T)" >> drive-r29.log
  sh run29.sh "$v" >> drive-r29.log 2>&1
done
/usr/bin/python3 -I summarize29.py | tee SUMMARY-r29.txt
echo "ALL DONE $(date +%T)" >> drive-r29.log
