#!/bin/sh
# Stages the pinned PsychoScript sources, and the Blood `regex` package they need, under pkg/.
# Blood's own package manager fetches everything else. Nothing under pkg/ is committed.
set -eu
script=430022e57b26604c9ea329e3c05abd0f8b3e83ba
blood=2d107f137191b2c89b36998034017627a48fbf34 # v0.0.19
cd "$(dirname "$0")"
# Our fixes to PsychoScript, in the order they apply. Each says at its top what it fixes.
fixes="heap-walk string-length safe-collection arrays limits regular-expressions text buffers urls"
pins="$script $blood"
for fix in $fixes; do pins="$pins $(git hash-object "patches/psychoscript-$fix.patch")"; done
[ "$(cat pkg/.pins 2>/dev/null)" = "$pins" ] && exit 0
stage=$(mktemp -d "${TMPDIR:-/tmp}/holoblood-deps.XXXXXX")
trap 'rm -rf "$stage"' EXIT
fetch() { # repository commit path...
  repo=$1 commit=$2; shift 2
  git init -q "$stage/$repo"
  git -C "$stage/$repo" fetch -q --depth 1 "https://github.com/anomalyco/$repo.git" "$commit"
  git -C "$stage/$repo" archive FETCH_HEAD "$@" | tar xf - -C "$stage/out"
}
mkdir "$stage/out"
fetch psychoscript "$script" LICENSE blood/psychoscript
fetch blood "$blood" pkg/regex pkg/verify
mkdir "$stage/vendor"
mv "$stage/out/blood/psychoscript" "$stage/vendor/psychoscript"
mv "$stage/out/LICENSE" "$stage/vendor/psychoscript/LICENSE"
mv "$stage/out/pkg/regex" "$stage/out/pkg/verify" "$stage/vendor/"
# Only the pure interpreter is used; its host, C and test packages stay out of the workspace.
rm -rf "$stage/vendor/psychoscript/host" "$stage/vendor/psychoscript/ffi"
for fix in $fixes; do
  patch -p1 -F0 -f -s -d "$stage/vendor/psychoscript" < "patches/psychoscript-$fix.patch" || {
    echo "deps.sh: patches/psychoscript-$fix.patch does not apply to PsychoScript $script" >&2
    exit 1
  }
done
echo "$pins" > "$stage/vendor/.pins"
rm -rf pkg
mv "$stage/vendor" pkg
