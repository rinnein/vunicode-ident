#!/bin/sh
set -eu

cd "$(dirname "$0")"
tmp=$(mktemp -d)
mkdir "$tmp/ucd"
file="$tmp/ucd/DerivedCoreProperties.txt"
trap 'rm -f "$file" "$tmp/check-ucd"; rmdir "$tmp/ucd" "$tmp"' EXIT
curl -fsS --retry 3 --max-time 60 -o "$file" \
    https://www.unicode.org/Public/18.0.0/ucd/DerivedCoreProperties.txt
printf '%s  %s\n' 09c928886a178fcafd93c29e4bd59073a058e5a100b716d425cb563ab50f68c9 "$file" | sha256sum -c -
rustc --edition=2021 check-ucd.rs -o "$tmp/check-ucd"
"$tmp/check-ucd" "$file"
