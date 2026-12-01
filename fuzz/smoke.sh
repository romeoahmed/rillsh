#!/usr/bin/env bash
# Run from the fuzz workspace with instrumented binaries in target/debug.
set -euo pipefail
out=${1:?expected a findings directory}
seconds=${2:-30}
mkdir -p "$(dirname -- "$out")"
mkdir -- "$out"
export AFL_EXIT_ON_SEED_ISSUES=1 AFL_NO_UI=1
# Content hashes are portable artifact filenames.
export AFL_SHA1_FILENAMES=1

for source in src/bin/*.rs; do
  target=${source##*/}
  target=${target%.rs}
  min=1
  case "$target" in
    equality) min=2; max=74 ;;
    evaluation) max=128 ;;
    json|syntax) max=8192 ;;
    lines) min=2; max=4096 ;;
    producer) max=4 ;;
    *) echo "Missing input bounds for $target" >&2; exit 1 ;;
  esac
  cargo afl fuzz -i "corpus/$target" -o "$out/$target" -V "$seconds" \
    -g "$min" -G "$max" -- "target/debug/$target"
done

# A timed campaign can exit successfully after saving crashes or hangs.
shopt -s nullglob
findings=("$out"/*/default/{crashes,hangs}/*)
if (( ${#findings[@]} )); then
  printf 'Fuzz finding: %s\n' "${findings[@]}" >&2
  exit 1
fi
