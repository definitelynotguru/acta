#!/usr/bin/env bash
# Generate a Tauri updater keypair outside the repository and print the exact
# GitHub configuration instructions. This helper never uploads the keypair and
# never writes it into the repository. It is an operator tool; release tests use
# fake keys or mocked signatures instead.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=common.sh
source "$SCRIPT_DIR/common.sh"

if [[ $# -ne 1 ]]; then
    cat >&2 <<'EOF'
usage: packaging/scripts/generate-updater-keypair.sh SECURE_OUTPUT_DIR

Generate a real Tauri/minisign updater keypair in SECURE_OUTPUT_DIR. The output
directory must be outside this repository. Copy the private key only into the
GitHub Secrets UI, then delete the local private-key file when your organization's
key-retention policy allows it. Never commit either generated file.
EOF
    exit 2
fi

output_dir="$1"
repo="$(repo_root)"
mkdir -p "$output_dir"
output_dir="$(cd "$output_dir" && pwd)"
case "$output_dir" in
    "$repo"|"$repo"/*)
        die "refusing to write updater keys inside the repository: $output_dir"
        ;;
esac
chmod 700 "$output_dir" 2>/dev/null || true

private_key="$output_dir/acta-updater-private.key"
public_key="$output_dir/acta-updater-public.key.pub"
if [[ -e "$private_key" || -e "$public_key" ]]; then
    die "refusing to overwrite an existing updater key in $output_dir"
fi

cli_version="${ACTA_TAURI_CLI_VERSION:-2.13.0}"
npm_exec=(npm exec --yes "--package=@tauri-apps/cli@${cli_version}" -- tauri)
if ! command -v npm >/dev/null 2>&1; then
    die "npm is required to run the pinned official Tauri signer"
fi

# If TAURI_SIGNING_PRIVATE_KEY_PASSWORD is set, use it non-interactively. If it
# is unset, the official signer prompts in the operator's terminal. The script
# deliberately does not echo or store the password anywhere else.
if [[ -n "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" ]]; then
    "${npm_exec[@]}" signer generate -w "$private_key" -p "$TAURI_SIGNING_PRIVATE_KEY_PASSWORD"
else
    "${npm_exec[@]}" signer generate -w "$private_key"
fi
chmod 600 "$private_key" 2>/dev/null || true
chmod 644 "$public_key" 2>/dev/null || true

cat <<EOF

Generated a new updater keypair outside the repository:
  private: $private_key
  public:  $public_key

Configure GitHub before the first signed release:

1. Repository Settings -> Secrets and variables -> Actions -> Secrets:
   TAURI_SIGNING_PRIVATE_KEY          = exact contents of acta-updater-private.key
   TAURI_SIGNING_PRIVATE_KEY_PASSWORD = key password, if one was used
2. Repository Settings -> Secrets and variables -> Actions -> Variables:
   ACTA_UPDATE_PUBLIC_KEY             = exact contents of acta-updater-public.key.pub
3. Compile-time public key validation:
   packaging/scripts/updater_signing.py validate-public-key
4. For an upstream-style Research Edition channel, generate a second unrelated
   keypair in a different secure directory and configure:
   secret  TAURI_SIGNING_PRIVATE_KEY_RESEARCH
   secret  TAURI_SIGNING_PRIVATE_KEY_PASSWORD_RESEARCH (if used)
   variable ACTA_UPDATE_PUBLIC_KEY_RESEARCH

Do not paste the private key into documentation, issues, workflow files, shell
history, or source control. Rotate both the public variable and private secret
together if the private key is ever exposed.
EOF
