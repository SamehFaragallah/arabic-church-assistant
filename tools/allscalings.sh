#!/bin/bash
# tools/scalings.sh at every scaling Windows offers, 100 to 300 %, both ways of drawing and once in Arabic (6 minutes):
#   bash tools/allscalings.sh       -> windows that do not lie inside their screen, and where the two ways differ
cd "$(dirname "$0")/.." || exit 2
p=5500
for k in 1 1.25 1.5 1.75 2 2.25 2.5 3; do
  ( bash tools/scalings.sh $k $p card en > target/rel/sc-$k-card.txt 2>&1 ) & ( bash tools/scalings.sh $k $((p+4)) processor en > target/rel/sc-$k-processor.txt 2>&1 ) & ( bash tools/scalings.sh $k $((p+8)) processor ar > target/rel/sc-$k-ar.txt 2>&1 ) &
  p=$((p+12)); wait
done
grep -h "OUT OF" target/rel/sc-*.txt; echo "windows looked at: $(cat target/rel/sc-*.txt | grep -c 'in its screen\|full screen\|OUT OF')"; python tools/twoways.py target/rel | tail -n 12
