#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cache="$root/.vanilla"
source "$root/tools/jdk.sh"
version="$1"
out="$cache/old/$version"
mkdir -p "$out"

if [[ ! -f "$out/version.json" ]]; then
  manifest=$(curl -fsSL https://piston-meta.mojang.com/mc/game/version_manifest_v2.json)
  version_url=$(jq -er --arg v "$version" '.versions[] | select(.id == $v) | .url' <<<"$manifest")
  curl -fsSL "$version_url" -o "$out/version.json.part"
  mv "$out/version.json.part" "$out/version.json"
fi
server_url=$(jq -er '.downloads.server.url' "$out/version.json")
server_sha1=$(jq -er '.downloads.server.sha1' "$out/version.json")
java_major=$(jq -r '.javaVersion.majorVersion // 8' "$out/version.json")
download "$server_url" "$out/server.jar" sha1 "$server_sha1"

jdk="$cache/jdk-$java_major"
if [[ ! -x "$jdk/bin/java$exe" ]]; then
  # Beside the old versions: `Vanilla::java` takes any `jdk-` folder of the cache itself for the current version's.
  jdk="$cache/old/jdk-$java_major"
  if [[ $jdk_os == mac && $java_major == 8 ]]; then
    # Java 8 was never built for ARM Macs.
    jdk_architecture=x64
  fi
  install_jdk "$jdk" "$java_major" "$jdk_architecture"
fi

echo "$jdk/bin/java$exe"
echo "$out/server.jar"
