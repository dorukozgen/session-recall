#!/bin/sh
# Builds the programs of a release for every platform into dist/ and writes
# their checksums. Runs on Linux and needs the Zig cross linker:
#
#   pip install cargo-zigbuild ziglang
#
# Commit checksums.txt, tag that commit, and attach the files in dist/ to the
# release. bin/session-recall only runs a download that matches checksums.txt.
set -eu

cd "$(dirname -- "$0")/.."

# Panic messages name source files; keep the builder's folders out of them.
registry="${CARGO_HOME:-$HOME/.cargo}/registry/src"
toolchain=$(rustc --print sysroot)
export RUSTFLAGS="--remap-path-prefix=$registry=crates --remap-path-prefix=$toolchain=rust --remap-path-prefix=$PWD=."

# build <rust target> <suffix of the file name> [what the linker should aim for]
build() {
    rustup target add "$1"
    # Cargo does not notice a change of linker settings by itself.
    cargo clean --quiet --release --package session-recall --target "$1"
    cargo zigbuild --release --locked --target "${3:-$1}"
    cp "target/$1/release/session-recall$2" "dist/session-recall-$1$2"
}

rm -rf dist
mkdir dist
# glibc 2.17 is from 2012, so this runs on practically every distribution that uses glibc.
build x86_64-unknown-linux-gnu "" x86_64-unknown-linux-gnu.2.17
build aarch64-unknown-linux-gnu "" aarch64-unknown-linux-gnu.2.17
build x86_64-pc-windows-gnu .exe
# Apple Silicon only runs signed programs, and the linker signs them. So the
# linker has to strip them as well: doing it afterwards could break the signature.
export CARGO_PROFILE_RELEASE_STRIP=false RUSTFLAGS="$RUSTFLAGS -Clink-arg=-s"
# The first version for Apple Silicon. Without this only the newest macOS would do.
export MACOSX_DEPLOYMENT_TARGET=11.0
build x86_64-apple-darwin ""
build aarch64-apple-darwin ""

if grep -l "$HOME" dist/*; then
    echo "these files still name $HOME" >&2
    exit 1
fi
(cd dist && sha256sum session-recall-*) > checksums.txt
cat checksums.txt
