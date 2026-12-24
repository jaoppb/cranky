### Description

Release `{tag}` from `{base}` (currently `{previous}`), following [Releasing](../blob/main/CONTRIBUTING.md#releasing). It ships the `{milestone}` milestone, whose other issues and pull requests are closed or moved before the bump.

1. `just release-bump {version} <this issue>` opens the bump pull request.
2. Merge it once the checks pass, leaving the milestone open on GitHub. The merge tags `{tag}` and publishes the release.
3. Once the release is published, run `just repo-milestones-sync` from an up-to-date `main`.

### Dependencies

None.

### Definition of Done

- [ ] The bump pull request is merged with every check green, and the `## [{version}]` section of `CHANGELOG.md` lists the milestone's changes, with breaking ones marked
- [ ] Tag `{tag}` is on `{base}`, and the GitHub release and the `cranky` and `cranky-bin` AUR packages are published
- [ ] The `{milestone}` milestone is closed in `tools.toml` and on GitHub
- [ ] `just repo-check` and `just issues-check` pass
