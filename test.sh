#!/usr/bin/env bash
set -euo pipefail

# Build
cargo build --release

# Unit tests
cargo test

# Acceptance tests
if ! command -v bats &>/dev/null; then
    echo "bats not found — skipping acceptance tests (install bats to run them)"
    exit 0
fi

if ! grep -q '^user_allow_other' /etc/fuse.conf 2>/dev/null; then
    echo "ERROR: /etc/fuse.conf must contain 'user_allow_other' for the acceptance tests."
    echo "       Run install.sh (or sudo sed -i 's/#user_allow_other/user_allow_other/' /etc/fuse.conf)"
    exit 1
fi

SUT_BIN=./target/release/iamfs bats tests/acceptance/iamfs-read-only-tests.bats
