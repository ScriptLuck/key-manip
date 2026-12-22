#!/usr/bin/env bash
# Builds key-manip (if the code changed), lets it open the keyboard, runs it.
set -euo pipefail
cd "$(dirname "$0")"

cargo build --release --quiet
bin=target/release/key-manip

# Reading /dev/input/* normally needs root. Instead of running the whole
# program with sudo, we give this one binary the cap_dac_override capability
# ("ignore file permissions"), so it can open the keyboard as your user.
# A rebuild replaces the binary and drops the capability, so sudo asks for
# your password only then, not on every run.
if ! getcap "$bin" | grep -q cap_dac_override; then
    sudo setcap cap_dac_override+ep "$bin"
fi

exec "$bin"
