#!/usr/bin/env bash
# The laws hold, a weakened kernel is caught, and the shipped module is the proven one.
set -euo pipefail; cd "$(dirname "$0")"; B=../../.tools/bend/bend/bin/bend; T=$(mktemp -d); trap 'rm -rf "$T"' EXIT; export BEND_NO_TELEMETRY=1
$B PROOF.bend | grep -qx 'ALL PROOFS CHECK' || { echo 'motion: a law is open or false'; exit 1; }
for cut in 's/Bool.and(step_ok(l, prev, h), \(.*\))$/\1/' 's/Bool.and(pose_ok(l, h), go(t, l, to, h))/go(t, l, to, h)/' 's/^      covers(l, to, prev)/      True{}/'; do
  cp ./*.bend "$T"; sed "$cut" motion.bend > "$T/motion.bend"; cmp -s motion.bend "$T/motion.bend" && { echo "motion: sabotage did not apply: $cut"; exit 1; }
  if $B "$T/PROOF.bend" 2>&1 | grep -qx 'ALL PROOFS CHECK'; then echo "motion: sabotage survived: $cut"; exit 1; fi
done
$B motion.bend -o "$T/motion.mjs" >/dev/null; cmp "$T/motion.mjs" ../../packages/agon-ts/src/motion.mjs; echo 'motion: 4 laws proven, 3 sabotages caught, shipped module matches'
