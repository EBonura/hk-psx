#!/bin/zsh
# Full inventory run: original-game tables, port tables for each ref, database, measure.
#
#   run.sh <out dir> <hollow_knight_Data dir> <repo> <cook dir (.hkpsx) of the "today" ref> <today ref> [other ref ...]
#
# Writes only under <out dir>. Everything there derives from the original game's data:
# keep <out dir> outside the repository. Reads the install and the cook dir in place.
set -eu
out=$1 data=$2 repo=$3 cook=$4 today=$5
shift 5
here=${0:A:h}
mkdir -p $out
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$out/target}
cargo build --release --manifest-path $here/Cargo.toml -j ${HK_INVENTORY_JOBS:-3}
bin=$CARGO_TARGET_DIR/release/hk-inventory
RAYON_NUM_THREADS=${RAYON_NUM_THREADS:-3} $bin extract $data $out/raw
$bin port $repo $today $cook $out/port-today
for r in "$@"; do
  $bin port $repo $r - $out/port-${${r##*/}//[^A-Za-z0-9_-]/_}
done
zsh $here/build-db.sh $out $today
sqlite3 $out/inventory.db "select scene from scope where first_part" >| $out/scope-first-part.txt
sqlite3 $out/inventory.db "select scene from scope" >| $out/scope-whole.txt
for s in first-part whole; do
  $bin measure $out $out/port-today $today $out/scope-$s.txt $out/measure-$s
done
sqlite3 $out/inventory.db < $here/summary.sql >| $out/summary.tsv
print "done: $out/summary.tsv"
