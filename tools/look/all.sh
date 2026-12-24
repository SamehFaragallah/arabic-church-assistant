#!/bin/bash
# every pair again, and docs/look from them
cd "$(dirname "$0")/../.." || exit 2
for l in en ar; do for s in s1 s2 s3 s4; do python tools/look/$s.py $l; done; done > target/look/docs.log 2>&1
python tools/look/s5.py en >> target/look/docs.log 2>&1
python tools/look/docs.py
