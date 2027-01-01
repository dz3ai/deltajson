# Releasing deltajson

## Hard gate: CI must be green before any `v0.x` tag

**Never create or push a `v0.x.y` tag (and never `cargo publish`) while CI on
the target commit is red or still running.** CI is the release gate; a red
pipeline means the release does not happen until it is fixed.

```bash
# 1. commit + push to main
# 2. wait for CI on that commit to finish, then verify:
gh run list --commit "$(git rev-parse HEAD)" --limit 1 --json name,status,conclusion
# or run the guard script (exits non-zero unless the latest CI run for HEAD succeeded):
scripts/release-check.sh
# 3. only then tag:
git tag v0.x.y && git push origin v0.x.y
```

## Pitfalls (learned the hard way, 2027-01-01)

- **Workspace members don't inherit the root README.** The workspace
  `README.md` lives outside every published package root, so each member
  needs its own `README.md` plus `readme = "README.md"` in its Cargo.toml —
  otherwise the crates.io page renders empty (all four pages were empty
  from 0.1.0 to 0.6.1; nobody noticed for months).
- **Verify the crates.io readme properly.** The crate-level `readme_url`
  field can be stale, and the page HTML is JS-rendered (grepping it finds
  nothing). The reliable check follows the redirect:
  `curl -sL https://crates.io/api/v1/crates/<crate>/<version>/readme`
  — missing readme returns `NoSuchKey`; present returns rendered HTML.
- **`scripts/release-check.sh` matches CI by file name** (`--workflow
  ci.yml`). A loose name filter once matched the "Mirror to Gitee" run,
  which could pass the gate while CI was still running (fixed in
  a521156; keep it that way).
- **Watch for an extra `"` after raw strings** (`br#"…"#"`). The
  E0765/E0766 error points *after* the real mistake because the string
  swallows the rest of the snippet. Doc additions are where this usually
  bites — grep for `#""` first when a doctest fails to parse.

## Release checklist

- [ ] `cargo test --workspace --all-features` green locally
- [ ] `cargo clippy --workspace -- -D warnings` clean
- [ ] `cargo fmt --all --check` clean
- [ ] `cargo doc --no-deps` no warnings
- [ ] MSRV (`rust-version`) still covers the dependency tree (re-check after
      dependency bumps; see the 1.75→1.88 incident in CHANGELOG/commits)
- [ ] CHANGELOG updated (new version at top)
- [ ] version bumped in the published crate(s)' `Cargo.toml`
- [ ] **CI green on the commit to be tagged** — `scripts/release-check.sh`
      (hard gate; applies to every `v0.x` release)
- [ ] `cargo publish --dry-run` (core first, then dependents)
- [ ] `cargo publish` in dependency order (e.g. `deltajson` → wait → `deltajson-tui`)
- [ ] `git tag v0.x.y` + `git push origin v0.x.y`
      (a push to `main` or any tag auto-mirrors to Gitee via the
      `Mirror to Gitee` workflow, using the `GITEE_TOKEN` secret)
- [ ] release post: write `blog/<date>-<slug>.md`, then
      `scripts/sync-blog-to-site.sh <file> <date> "<title>"`
- [ ] announcement (GitHub Discussions / channels per `docs/` notes)
