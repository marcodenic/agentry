#!/bin/sh
set -eu
cd "$(dirname "$0")"
rev=44ca45e882efaaf1c73add90af9e0ef26294b344
if [ ! -f ".deps/rune/.revision" ] || [ "$(cat .deps/rune/.revision)" != "$rev" ]; then
  mkdir -p .deps
  curl -fsSL "https://codeload.github.com/anomalyco/rune/tar.gz/$rev" -o .deps/rune.tar.gz
  echo 'f03c8bfa046815a5534f50fbf5e2be9aaa17aa2ca9c561f26f676bb8fa2ab912  .deps/rune.tar.gz' | shasum -a 256 -c -
  tar -xzf .deps/rune.tar.gz -C .deps
  mv ".deps/rune-$rev" .deps/rune
  echo "$rev" > .deps/rune/.revision
fi
