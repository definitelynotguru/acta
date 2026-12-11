#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
.venv-tools/bin/python tools/capture-oracle.py "$@"
