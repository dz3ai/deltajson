# deltajson-tui (`djdb`)

**Interactive terminal debugger for
[deltajson](https://crates.io/crates/deltajson) streaming parses**, built
with ratatui.

![djdb — three-pane debugger](https://raw.githubusercontent.com/dz3ai/deltajson/main/blog/assets/djdb-v2ex.png)

Watch a parse unfold chunk by chunk: the event batches the parser emitted,
the live snapshot tree, and the status line (`chunk k/N`, stop reason,
finish result).

## Install

```sh
cargo install deltajson-tui
```

Provides the `djdb` binary.

## Usage

```sh
djdb --sample              # built-in sample, no file needed
djdb myfile.json           # debug a JSON file
cat stream.jsonl | djdb --stdin
djdb --sample --chunk-size 6   # smaller chunks = more steps
```

**Keys**: `n` step · `N` step 10 · `space` play/pause · `r` reset · `q` quit

Playback does not start automatically — press `n` or `space` first.

## Links

[docs.rs](https://docs.rs/deltajson-tui) ·
[GitHub](https://github.com/dz3ai/deltajson) ·
[Blog: v0.4 introducing djdb](https://dz3ai.github.io/blog/2025/12/25/) ·
MIT OR Apache-2.0.
