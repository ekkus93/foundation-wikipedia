#!/usr/bin/env bash
# PACK-005 computer science selection, step 2 (same method as maths).
set -u
C=${CARD:?set CARD to the build card folder}/enwiki-20261101
M=$C/measure/cs
B=${REPO:?set REPO to the repository}/target/release/wiki-pack
cd "$M"
[ -f tags.pages.tsv ] || "$B" resolve-project-tags --json --manifest tags.pages.tsv "$C/tables" enwiki 20261101 Computer_science > tags.json 2> tags.err || echo "tags failed"
for d in 5 4; do
  [ -s tree-d$d.json ] && break
  if "$B" resolve-dump-topic --json --depth $d --limit 200000 "$C/tables" enwiki 20261101 Category:Computer_science > tree-d$d.json 2> tree-d$d.err; then break; fi
  echo "tree depth $d failed"
done
for d in 5 4; do
  [ -s tree-d$d.json ] || continue
  jq -r '.categories[] | select(.hidden == false and .left_out == false) | .name' tree-d$d.json > categories-d$d.txt
  "$B" add-mostly-tagged --json --manifest combined-d$d.pages.tsv tags.pages.tsv categories-d$d.txt "$C/tables" enwiki 20261101 > share-d$d.json 2> share-d$d.err || echo "share d$d failed"
  break
done
echo DONE
