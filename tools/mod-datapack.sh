#!/usr/bin/env bash
# Turns a Fabric mod's data (recipes, loot tables, tags, advancements) into a datapack in a world, so Calcite loads it
# the way Fabric loads it from the mod jar.
#
#   tools/mod-datapack.sh <mod jar> <world dir>
#
# The pack goes to <world dir>/datapacks/<mod id>/, replacing an older one, and is enabled on the next start like any
# new datapack. Only the jar's data/ folder is copied: assets are for clients, and code needs a port.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
if [[ $# -ne 2 ]]; then
  echo "usage: $0 <mod jar> <world dir>" >&2
  exit 2
fi
jar=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
world="$2"
if [[ ! -f "$world/level.dat" ]]; then
  echo "$world is not a world: it has no level.dat" >&2
  exit 1
fi
id=$(unzip -p "$jar" fabric.mod.json | jq -r '.id // empty')
if [[ -z "$id" ]]; then
  echo "$jar is not a Fabric mod: it has no fabric.mod.json with an id" >&2
  exit 1
fi
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/vanilla.toml")
format=$(jq -r '.pack_version.data_major' "$root/.vanilla/$version/src/version.json")
if ! unzip -Z1 "$jar" | grep -q '^data/.'; then
  echo "$jar has no data to turn into a datapack" >&2
  exit 1
fi

pack="$world/datapacks/$id"
rm -rf "$pack"
mkdir -p "$pack"
(cd "$pack" && unzip -q "$jar" 'data/*')
name=$(unzip -p "$jar" fabric.mod.json | jq -r '.name // .id')
mod_version=$(unzip -p "$jar" fabric.mod.json | jq -r '.version // "?"')
jq -n --arg description "$name $mod_version, from its Fabric jar" --argjson format "$format" \
  '{pack: {description: $description, min_format: $format, max_format: $format}}' >"$pack/pack.mcmeta"
echo "Wrote $pack ($(find "$pack/data" -type f | wc -l | tr -d ' ') files)"
