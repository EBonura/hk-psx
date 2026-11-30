#!/bin/zsh
# Build the inventory database from the generated tables.
#
#   build-db.sh <inventory dir> <port ref for "today">
#
# <inventory dir> holds raw/ (hk-inventory extract) and one port-*/ directory per measured
# git ref (hk-inventory port). The database is written to <inventory dir>/inventory.db and
# derives from the original game's data: keep it out of the repository.
set -eu
dir=$1
ref=$2
here=${0:A:h}
db=$dir/inventory.db
[[ -e $db ]] && mv -f $db $db.old
{
  print ".mode tabs"
  for t in scenes gates objects fsm_instances fsm_defs fsm_states fsm_actions refs flags errors; do
    print ".import $dir/raw/$t.tsv $t"
  done
  typeset -A seen
  for p in $dir/port-*(/); do
    for t in port_scenes port_flags port_fsm_ops port_walks port_sids port_regions port_objects; do
      [[ -s $p/$t.tsv ]] || continue
      # Header line only: nothing to import.
      [[ $(wc -l < $p/$t.tsv) -gt 1 ]] || continue
      if (( ${+seen[$t]} )); then
        print ".import --skip 1 $p/$t.tsv $t"
      else
        print ".import $p/$t.tsv $t"
        seen[$t]=1
      fi
    done
  done
  print "insert into settings values ('ref', '$ref');"
} > $dir/import.sql
sqlite3 $db <<EOF
create table settings(key text primary key, value text);
.read $dir/import.sql
.read $here/coverage.sql
EOF
print "wrote $db"
