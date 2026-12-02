# Install the Boundra CLI

## npm Package (Recommended)

The `boundra` package includes a cross-platform launcher for the matching native
CLI. The first invocation downloads the GitHub Release archive and verifies its
SHA-256 checksum. The launcher makes the binary available in the cache after
extraction completes, so simultaneous first runs can safely share the cache.

```bash
pnpm add boundra zod
pnpm exec boundra --version
```

Set `BOUNDRA_CLI_PATH` to an existing binary for controlled or offline
environments.

## Native Release

Download the archive for your platform from the matching GitHub Release, verify
it against `checksums-sha256.txt`, and place `boundra` on your `PATH`.

Supported preview archives:

- Linux x64: `x86_64-unknown-linux-gnu`
- macOS Intel: `x86_64-apple-darwin`
- macOS Apple Silicon: `aarch64-apple-darwin`
- Windows x64: `x86_64-pc-windows-msvc`

Verify installation:

```bash
boundra --version
boundra --help
```

## Source Fallback

With a stable Rust toolchain:

```bash
cargo install --git https://github.com/Oddmash/boundra boundra-cli
```

The native release is preferred because it does not require a Rust toolchain.
