#!/bin/sh
# Links a macOS binary without Xcode: LLVM's Mach-O linker plus the stub libraries in scripts/sdk.
here=$(cd "$(dirname "$0")" && pwd)
lld=$(find "$(rustc --print sysroot)" -path '*gcc-ld/ld64.lld' | head -1)
[ "$1" = "-flavor" ] && shift 2
# Say we were built against the macOS 26 SDK, so windows get current behaviour.
exec "$lld" -syslibroot "$here/sdk" "$@" -platform_version macos 13.0 26.0
