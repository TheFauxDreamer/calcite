#!/bin/sh
# Usage: triage-mods.sh <folder of Fabric mod jars>
# One line per jar: file, id, version, environment, Mixin configs, class count, data JSON count,
# and how many blocks, items and entities its en_us lang file names (a sign it adds content).
for j in "$1"/*.jar; do
  meta=$(unzip -p "$j" fabric.mod.json 2>/dev/null)
  [ -z "$meta" ] && { printf '%s\tnot a Fabric mod\n' "$(basename "$j")"; continue; }
  field() { printf '%s' "$meta" | jq -r "$1" 2>/dev/null; }
  list=$(unzip -Z1 "$j" 2>/dev/null)
  lang=$(unzip -p "$j" 'assets/*/lang/en_us.json' 2>/dev/null \
    | jq -rs '[.[] | keys[]] | [(map(select(startswith("block."))) | length),
                                (map(select(startswith("item."))) | length),
                                (map(select(startswith("entity."))) | length)] | @tsv' 2>/dev/null)
  set -- $lang
  printf '%s\t%s\t%s\tenv=%s\tmixins=%s\tclasses=%s\tdata=%s\tblocks=%s\titems=%s\tentities=%s\n' \
    "$(basename "$j")" "$(field '.id // "?"')" "$(field '.version // "?"')" "$(field '.environment // "*"')" \
    "$(field '[.mixins[]? | if type=="string" then . else .config end] | length')" \
    "$(printf '%s\n' "$list" | grep -c '\.class$')" \
    "$(printf '%s\n' "$list" | grep -c '^data/.*\.json$')" \
    "${1:-0}" "${2:-0}" "${3:-0}"
done
