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
