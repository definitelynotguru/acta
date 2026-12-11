# Local packaging entry points. Run from this directory with `make -C packaging`.
# These targets never upload, sign, publish, or mutate git state.

SHELL := /usr/bin/env bash

.PHONY: validate build macos linux windows all-local clean-dist notices

validate:
	./scripts/validate.sh

build:
	./scripts/build-release.sh

macos:
	./scripts/package-macos.sh

linux:
	./scripts/package-linux.sh

windows:
	./scripts/package-windows.sh

# Only the host-native layout can be executed locally. Cross-layouts are still
# composable from prebuilt artifacts with AW_ALLOW_CROSS_LAYOUT=1.
all-local: validate
	case "$$(uname -s)" in \
		Darwin) ./scripts/package-macos.sh ;; \
		Linux) ./scripts/package-linux.sh ;; \
		MSYS*|MINGW*) ./scripts/package-windows.sh ;; \
		*) echo "unsupported host for all-local" >&2; exit 1 ;; \
	esac

notices:
	python3 ./scripts/generate_notices.py .. ./notices/THIRD_PARTY_NOTICES.txt

# Removes only packaging outputs under dist/. This is not a git clean.
clean-dist:
	rm -rf ../dist/macos ../dist/linux ../dist/windows
