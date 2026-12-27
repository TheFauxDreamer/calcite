# Sourced by vanilla.sh and old-vanilla.sh: downloads with a checksum, and JDKs for the system it runs on.

case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) jdk_os=windows; jdk_archive=zip; exe=.exe; separator=";" ;;
  Darwin*) jdk_os=mac; jdk_archive=tar.gz; exe=""; separator=":" ;;
  *) jdk_os=linux; jdk_archive=tar.gz; exe=""; separator=":" ;;
esac

case "$(uname -m)" in
  arm64 | aarch64) jdk_architecture=aarch64 ;;
  *) jdk_architecture=x64 ;;
esac

download() {
  local url
  url="$1"
  local dest
  dest="$2"
  local algorithm
  algorithm="$3"
  local expected
  expected="$4"
  if [[ -f "$dest" ]]; then
    return
  fi
  echo "Downloading $url" >&2
  curl -fsSL "$url" -o "$dest.part"
  if [[ $jdk_os == mac ]]; then
    echo "$expected  $dest.part" | shasum -a "${algorithm#sha}" --check --quiet >&2
  else
    echo "$expected  $dest.part" | "${algorithm}sum" --check --quiet >&2
  fi
  mv "$dest.part" "$dest"
}

# install_jdk <folder> <major version> <architecture>
install_jdk() {
  local jdk
  jdk="$1"
  if [[ -x "$jdk/bin/java$exe" ]]; then
    return
  fi
  local assets
  assets=$(curl -fsSL "https://api.adoptium.net/v3/assets/latest/$2/hotspot?architecture=$3&image_type=jdk&os=$jdk_os&vendor=eclipse")
  local url
  url=$(jq -er '.[0].binary.package.link' <<<"$assets")
  local sha256
  sha256=$(jq -er '.[0].binary.package.checksum' <<<"$assets")
  download "$url" "$jdk.$jdk_archive" sha256 "$sha256"
  rm -rf "$jdk.part"
  mkdir -p "$jdk.part"
  if [[ $jdk_archive == zip ]]; then
    unzip -q "$jdk.$jdk_archive" -d "$jdk.part"
    mv "$jdk.part"/*/ "$jdk"
    rm -rf "$jdk.part"
  elif [[ $jdk_os == mac ]]; then
    tar -xzf "$jdk.$jdk_archive" -C "$jdk.part" --strip-components=1
    mv "$jdk.part/Contents/Home" "$jdk"
    rm -rf "$jdk.part"
  else
    tar -xzf "$jdk.$jdk_archive" -C "$jdk.part" --strip-components=1
    mv "$jdk.part" "$jdk"
  fi
  rm "$jdk.$jdk_archive"
}
