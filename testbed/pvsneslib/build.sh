#!/bin/sh
# Builds PVSnesLib from source, at the version the tests are run against:
#     testbed/pvsneslib/build.sh DIR [TAG-OR-COMMIT]
# then: export PVSNESLIB_HOME=DIR
# Needs git, make, a C and C++ compiler and cmake. Takes a minute or two.
set -eu
dir=$1
rev=${2:-55a2ca825de361cbbc2c949c38329da7053fcba9} # 4.8.0
jobs=$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)
mkdir -p "$dir"
cd "$dir"
if [ ! -d .git ]; then
  git init -q
  git remote add origin https://github.com/alekmaul/pvsneslib.git
fi
git fetch -q --depth 1 origin "$rev"
git checkout -q -f FETCH_HEAD
git submodule update -q --init --depth 1
PVSNESLIB_HOME=$PWD
export PVSNESLIB_HOME
log=$PWD/build.log
: > "$log"
for part in compiler tools; do
  { make -j"$jobs" -C $part && make -C $part install; } >> "$log" 2>&1 || { tail -40 "$log"; exit 1; }
done
make -C pvsneslib >> "$log" 2>&1 || { tail -40 "$log"; exit 1; }
for f in devkitsnes/bin/816-tcc devkitsnes/bin/wla-65816 devkitsnes/bin/wlalink devkitsnes/tools/816-opt pvsneslib/lib/LoROM_FastROM/crt0_snes.obj; do
  [ -f $f ] || { echo "not built: $f"; tail -40 "$log"; exit 1; }
done
echo "PVSnesLib $(git rev-parse --short HEAD) built in $PVSNESLIB_HOME"
