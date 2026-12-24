# Source this before cross-building: tells cargo to use scripts/ld-mac.sh for both Mac architectures.
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
export MACOSX_DEPLOYMENT_TARGET=13.0 SDKROOT="$here/sdk"
for a in AARCH64 X86_64; do
  export CARGO_TARGET_${a}_APPLE_DARWIN_LINKER="$here/ld-mac.sh" CARGO_TARGET_${a}_APPLE_DARWIN_RUSTFLAGS="-C linker-flavor=ld64.lld"
done
