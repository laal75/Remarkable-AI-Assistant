#!/bin/sh
# Build ghostwriter for the reMarkable Paper Pro Move.
#
# The same code as the Paper Pro's, built with the "move" feature: the Move's smaller page
# gets a working page of 395 x 698 (instead of 768 x 1024), so that what ghostwriter writes is
# the same size on the paper as on the Paper Pro. A Move build refuses to run on a Paper Pro,
# and a Paper Pro build on a Move.
#
# It is built into target/move, apart from the Paper Pro's build in target/release.
set -e
cd "$(dirname "$0")/.."

case "$(uname -m)" in
    aarch64|arm64)
        cargo build --release --features move --target-dir target/move
        echo "built: $(pwd)/target/move/release/ghostwriter"
        ;;
    *)
        # On an x86 PC, cross-compile with cross (cargo install cross)
        cross build --release --features move --target aarch64-unknown-linux-gnu --target-dir target/move
        echo "built: $(pwd)/target/move/aarch64-unknown-linux-gnu/release/ghostwriter"
        ;;
esac
