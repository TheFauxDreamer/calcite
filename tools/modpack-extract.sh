#!/usr/bin/env bash
# Extracts what a modpack build of Calcite needs from a Fabric server running the modpack.
#
#   tools/modpack-extract.sh <modpack dir> <mod jar>...
#
# The mod jars must include Fabric API. The script:
#   1. lets the build list the extractors it runs (crates/vanilla/src/modpack.rs writes them to <modpack dir>/jobs/),
#   2. sets up a throwaway Fabric server in <modpack dir>/server with the jars and tools/modpack-extract,
#   3. runs it once: vanilla's reports and Calcite's extractors run against the modded game, into
#      <modpack dir>/reports and <modpack dir>/extracted, and the server stops. It also exports what Fabric API loads
#      from the jars: the mods' data packs (<modpack dir>/packs), their English text (<modpack dir>/language), and what
#      its configuration handshake and world files need (<modpack dir>/fabric).
# Then build with CALCITE_MODPACK=<modpack dir>. Running the server accepts Mojang's EULA for it, as Calcite's own
# benchmark and parity tools do.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
if [[ $# -lt 2 ]]; then
  echo "usage: $0 <modpack dir> <mod jar>..." >&2
  exit 2
fi
mkdir -p "$1"
pack=$(cd "$1" && pwd)
shift

fabric_loader=0.20.1
fabric_installer=2.0.1
# Extractors whose output must describe the plain game, not the modded one.
vanilla_jobs="CommandTrees.java"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/vanilla.toml")
vanilla="$root/.vanilla/$version"
jdk=$(find "$root/.vanilla" -maxdepth 1 -name 'jdk-*' | sort | tail -1)
if [[ ! -d "$vanilla/generated/reports" || -z "$jdk" ]]; then
  echo "vanilla $version is missing: run tools/vanilla.sh" >&2
  exit 1
fi
java="$jdk/bin/java"
javac="$jdk/bin/javac"
jar="$jdk/bin/jar"
for mod in "$@"; do
  [[ -f "$mod" ]] || { echo "no such jar: $mod" >&2; exit 1; }
done
fabric_api=""
for mod in "$@"; do
  case "$(basename "$mod")" in fabric-api-*.jar) fabric_api="$mod" ;; esac
done
if [[ -z "$fabric_api" ]]; then
  echo "the mod jars must include Fabric API (fabric-api-*.jar)" >&2
  exit 1
fi

echo "Listing the extractors the build runs"
rm -rf "$pack/jobs" "$pack/extracted" "$pack/reports"
# The build reads the reports before it lists its extractors, so start from vanilla's.
cp -R "$vanilla/generated/reports" "$pack/reports"
(cd "$root" && CALCITE_MODPACK="$pack" CALCITE_MODPACK_LISTING=1 CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target/modpack}" \
  cargo check --release -p calcite-data -p calcite-physics -p calcite-pathfinding -p calcite-worldgen \
  >"$pack/jobs.log" 2>&1) || true
if ! ls "$pack/jobs/"*.txt >/dev/null 2>&1; then
  echo "the build listed no extractors; see $pack/jobs.log" >&2
  exit 1
fi
echo "  $(ls "$pack/jobs" | wc -l | tr -d ' ') extractors"

echo "Setting up a Fabric $version server in $pack/server"
server="$pack/server"
mkdir -p "$server/mods"
if [[ ! -f "$server/fabric-server-launch.jar" ]]; then
  curl -fsSL -o "$server/fabric-server-launch.jar" \
    "https://meta.fabricmc.net/v2/versions/loader/$version/$fabric_loader/$fabric_installer/server/jar"
fi
cp "$vanilla/server.jar" "$server/server.jar"
printf 'eula=true\n' >"$server/eula.txt"
printf 'level-type=minecraft\\:flat\nonline-mode=false\nserver-ip=127.0.0.1\nserver-port=0\nsync-chunk-writes=false\n' \
  >"$server/server.properties"
rm -rf "$server/world" "$server/mods/"*.jar
cp "$@" "$server/mods/"
: >"$pack/mods.txt"
for mod in "$@"; do
  printf '%s  %s\n' "$(shasum -a 256 "$mod" | cut -d' ' -f1)" "$(basename "$mod")" >>"$pack/mods.txt"
done

echo "Starting it once to unpack its libraries and check the mods load"
(cd "$server" && echo stop | "$java" -Xmx4G -jar fabric-server-launch.jar nogui >"$pack/first-start.log" 2>&1) || {
  echo "the Fabric server did not start; see $pack/first-start.log" >&2
  exit 1
}
game_jar="$server/versions/$version/server-$version.jar"
if [[ ! -f "$game_jar" ]]; then
  echo "the Fabric server did not unpack $game_jar; see $pack/first-start.log" >&2
  exit 1
fi
classpath="$game_jar"
while IFS= read -r library; do
  classpath="$classpath:$library"
done < <(find "$server/libraries" -name '*.jar' | sort)

echo "Building the extract mod"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/api" "$work/classes"
(cd "$work/api" && unzip -q -j "$fabric_api" 'META-INF/jars/fabric-lifecycle-events-v1-*.jar' 'META-INF/jars/fabric-api-base-*.jar')
api=$(find "$work/api" -name '*.jar' | sort | tr '\n' ':')
"$javac" -nowarn -d "$work/classes" -cp "$classpath:$api" "$root/tools/modpack-extract/ModpackExtract.java"
cp "$root/tools/modpack-extract/fabric.mod.json" "$work/classes/"
(cd "$work/classes" && "$jar" cf "$server/mods/calcite-modpack-extract.jar" .)

echo "Extracting"
rm -rf "$server/world"
(cd "$server" && "$java" -Xmx4G -Dcalcite.extract.out="$pack" -Dcalcite.extract.classpath="$classpath" \
  -Dcalcite.extract.plain="${vanilla_jobs// /,}" \
  -jar fabric-server-launch.jar nogui </dev/null >"$pack/extract.log" 2>&1) || true
if [[ "$(cat "$pack/extracted/status.txt" 2>/dev/null)" != "ok" ]]; then
  echo "extraction failed; see $pack/extracted/status.txt and $pack/extract.log" >&2
  exit 1
fi
rm -f "$server/mods/calcite-modpack-extract.jar"

# The command tree stays vanilla's: commands a mod adds come back through its port, never from the Fabric server, where
# they have no executor in Calcite. Run its extractor again on the plain game, outside Fabric.
for name in $vanilla_jobs; do
  job="$pack/jobs/$name.txt"
  [[ -f "$job" ]] || continue
  source=$(head -1 "$job")
  arguments=()
  while IFS= read -r output; do
    [[ -n "$output" ]] || continue
    if [[ "$output" == dir:* ]]; then
      rm -rf "$pack/extracted/${output#dir:}"
      mkdir -p "$pack/extracted/${output#dir:}"
      arguments+=("$pack/extracted/${output#dir:}")
    else
      arguments+=("$pack/extracted/$output")
    fi
  done < <(tail -n +2 "$job")
  (cd "$pack/extracted" && "$java" -cp "$classpath" "$source" "${arguments[@]}" >>"$pack/extract.log" 2>&1) || {
    echo "$name failed on the plain game; see $pack/extract.log" >&2
    exit 1
  }
  cp "$source" "$pack/extracted/sources/$name"
done
echo "Done. Build with:"
echo "  CALCITE_MODPACK=$pack CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target/modpack} cargo build --release -p calcite-server --features mods"
