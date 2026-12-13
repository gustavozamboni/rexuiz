# Porting the DarkPlacesRM engine to Rust

The PK3 module finds and decodes the end of the ZIP central directory and
the headers of its entries. It also reads the lengths of the local header to
find the first bytes of a file in the archive.
It keeps looking for the last signature followed by a complete header,
including with a ZIP comment of maximum length. It recomputes the positions
when bytes precede the ZIP, as in a self-extracting archive. The engine
checks the directory's bounds and mounts the files with the usual file
system. Walking the entries follows the full length of ZIP names, extra
fields and comments, even when DarkPlacesRM shortens a name for its file
system. File sizes are still read from the central directory, including for
ZIPs written as a stream with data descriptors.

Whole reads of compressed PK3 files can use the native Rust DEFLATE decoder
of `miniz_oxide`. This path checks the declared sizes and only applies to
files of 32 MiB or less, compressed and decompressed. Comparison mode checks
the bytes against zlib. Rust mode uses zlib if decoding fails or the file is
over the limit. Reads in chunks and seeks within a file use zlib.

The classic PAK module decodes the position of the directory and the
positions of the files. DarkPlacesRM keeps the handling of names, the
priority order of packs and the empty entries used by existing
configurations. The engine checks the bounds against the archive's size and
skips an out-of-bounds entry while keeping the pack's other files.

From the root, `cargo test --workspace --locked` checks both Rust modules.
`cargo build --workspace --release --locked` builds the libraries for the
system and architecture of the Rust toolchain used. On Linux,
`make -C rust-engine check all` is still available.

| System | Engine module in `target/release/` | Game module in `target/release/` |
| --- | --- | --- |
| Linux | `librexuiz_engine.so` | `librexuiz_game.so` |
| macOS | `librexuiz_engine.dylib` | `librexuiz_game.dylib` |
| Windows | `rexuiz_engine.dll` | `rexuiz_game.dll` |

Use a library with the same architecture as the DarkPlacesRM process, for
example ARM64 or x86_64. After rebuilding DarkPlacesRM, pass the absolute
path to the system's library. On Windows, an absolute path starts with a
drive and a separator, or a UNC prefix. Put the path in quotes if it
contains spaces.

| Option | Effect |
| --- | --- |
| `-rust-engine-library <absolute-path>` | Compare the Rust and C archive readers |
| `-rust-engine-authority` | Use the Rust result when it is available and its bounds are valid |
| `-rust-engine-no-inflate` | Keep zlib for decompression while enabling the other Rust steps |

A library may support only PAK or PK3. Older libraries stay compatible with
the steps they export. When a decoder is missing or returns an
out-of-bounds result, the engine uses the C decoding for that step. The
exported interfaces describe the sizes, units and lifetime of the data
exchanged.

The choice of the engine module is independent of the choice of the game
rules. It is made at startup because the engine mounts the archives before
the VM and before reading `server.cfg`. The format and priority of custom
PK3s still follow the file system's existing rules.

Native loading on mobile targets remains to be validated separately with
their toolchain and distribution mechanism.

The [GitHub Actions matrix](../.github/workflows/rust-portability.yml) is
meant to build and test the Rust modules on Linux x86_64, Windows x86_64,
macOS ARM64 and macOS Intel. It covers the Rust libraries. Loading by the
DarkPlacesRM client or server is checked during trials with the game
binaries on each system.
