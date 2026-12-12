## What this changes

<!-- What the change does and why. Link the issue it fixes, such as "Fixes #12". -->

## Public API

<!-- Pick one and delete the others. From 1.0.0 a breaking change waits for 2.0.0. -->

- No change to the public API.
- Additions only.
- Breaking change, for 2.0.0.

## How it was tested

<!-- Which tests were added or changed, and in which layer: unit, conformance, mocked, live. For a new venue answer, which fixture was recorded and from which network. For signing, which implementation produced the vectors. -->

## Checklist

- [ ] `just check` passes.
- [ ] `just live` passes, if the change reads a venue answer the live suite covers.
- [ ] `CHANGELOG.md` has the change under `## Unreleased`.
- [ ] The README, doc comments and `MIGRATION.md` are updated where the change affects them.
- [ ] No private key, API key or address I want kept private is in the code, fixtures or logs.
