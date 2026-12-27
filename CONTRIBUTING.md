# Contributing to FolderWeave

Read the [task index](docs-dev/tasks/README.md), the task card and its prerequisite evidence, and the [frozen decisions](docs-dev/decisions.md) before proposing a change. Use the task or decision identifier in your report so maintainers can trace the intended behavior. Check for existing changes and agree on one owner per write path before changing shared interfaces, manifests, or migrations.

## Project scope

Product priority (Q149) sets the order of work. It preserves the full scope of the first release.

| Priority | Work |
| --- | --- |
| P0 | File safety and recovery |
| P1 | Files, canvas, search, previews, and versions |
| P2 | Knowledge, reference materials, annotations, and backlinks |
| P3 | Projects, reviews, to-dos, and handoffs |
| P4 | Appearance, integrations, and assistance |

Rate verification separately using Q130 and the highest actual risk. P0 includes deletion, overwrite, moves, encryption, migration, recovery, and access isolation. Verify failure and recovery on the affected storage and obtain independent in-depth review. P1 includes versions, indexes, references, rules, and batch operations. Verify the module, its contracts, integration, and adjacent regressions, with an independent reviewer. P2 includes canvas, editor, preview, and project workflows. Check rendered behavior and interactions and obtain independent review for nontrivial changes. P3 covers localized style, icon, and copy changes. Verify the affected UI and adjacent states. File loss, corruption, unauthorized access, and failed recovery block release. Record other failed checks or missing evidence against the task.

Under Q150, proposals for new features go into the future backlog. Supporting capabilities essential to frozen work may be added. Cite the original Q identifiers and record the reason, impact, and confirmation when proposing a change to a frozen decision. Obtain maintainer agreement on substantial changes before implementation.

## Community and integration

The repository plan (Q132) places development branches, integration, and builds on CNB, with GitHub for community issues, pull requests, and release visibility. Contributions accepted through the community channel enter the single integration source after review. Check the project's published entry points before filing publicly. A local remote configuration alone establishes neither synchronization nor an active release or build pipeline. Creating repositories, mirroring, syncing, committing, pushing, merging, tagging, and releasing require the corresponding maintainer authorization.

For a public issue or pull request, include the affected version and platform, the decision or task when known, steps using a generated sample, expected and observed behavior, and verification results. If a report contains security-sensitive details or private data, discuss it with a maintainer through an available private channel before sharing anything publicly.

## Local checks

Use Node.js 24, pnpm 11, stable Rust, and the platform requirements in the [engineering guide](docs-dev/engineering.md). Start with a failing behavior test on synthetic data. Run the smallest relevant tests and finish with the applicable integration and regression checks. Include actual commands and results, untested platforms, and independent review status.

Run the contribution tests from the project root. They use temporary synthetic repositories and work from a source export with Git installed. These tests also run as part of `pnpm check`.

```sh
pnpm test:contribution
```

Before sharing a change, run the contribution check separately from the root of a Git checkout.

```sh
pnpm check:contribution
```

The contribution check reads the Git index and the working tree, including new files eligible to add. It also checks tracked files covered by ignore rules. It reports only categories and counts. Review your own candidate file list and diff locally to locate and resolve a reported issue. A nonzero exit means a policy violation or an incomplete check. Review binary files, non-UTF-8 files, and files over 2 MiB manually when the check reports `manual-content-review`. The text heuristics cover common credential patterns. Manually review all proposed content for sensitive data, history, embedded metadata, or material whose source or distribution rights are uncertain.

The default macOS installer build targets Apple Silicon only. Keep the native Cargo target directory for reuse and check free space before large builds. See [offline installers](docs-dev/installation.md).

Recreate `tests/smart-v1.json` by hand with one invented name and query, followed by a rename and a removal at successive revisions. For `tests/graph-v1.json`, use an empty drawing, one topic, one unavailable reference, one placeholder, a connecting edge and a fictional source page. Match the versioned DTOs in `crates/weave-app/src/` and `desktop/src/bridge/`. Both fixtures are original project examples with fictional identifiers and paths. They contain no third-party content or user files and may be redistributed with the source.

Recreate `tests/directory-links-v1.json` by hand with a fictional record in a source tab, a node in a second tab referencing that record, and a direct attachment child. Include a synthetic subscription UUID and the stale revision and changed identity errors. These original examples contain no real paths, access tokens, or third-party material and may be redistributed with the source.

Build `tests/inbox-v1.json` by hand with a synthetic code snippet, a pending item, a classification and a stale revision. For `tests/graph-search-v1.json`, invent a topic and canvas, then reuse their IDs for exact lookup and backlinks. Use a fictional smart folder UUID. Do not use real clipboard data, names or local folders.

Recreate `tests/graph-edits-v1.json` by hand using the graph edit DTOs. Use fictional nodes n1 and n2 and edge e1, add a child and rename a node, assign a color and a tag, rewire a hidden two-way edge, then provide a one-line code sample and a dummy file token. The fixture is original, contains no real tokens, user data or third-party assets, and may be redistributed with this repository.

The search and overview fixtures in `tests/` use invented file names and metadata. Recreate them by hand from the versioned Rust and TypeScript contracts. The Chinese query corpus uses synthetic strings. The offline matcher uses the [Unicode Unihan index](crates/weave-app/data/README.md), the `fast2s` crate, and the existing `regex` engine. Retain dependency notices with distributions.

## Public files and private work

Keep shared project rules, product and architecture decisions, design and security guidance, tests, dependency locks, and reproducible synthetic fixtures in the repository. Document how to regenerate synthetic fixtures and why they can be redistributed. Generate native workspace, project, and backup examples into temporary directories.

Keep personal Agent settings, prompts and sessions, memory, task notes, review reports, screenshots and recordings, credentials, local paths, caches, live project data, and real input files outside the repository or in ignored local storage. Use `AGENTS.override.md` for private Agent instructions. Review the index as well as the working copy before sharing a candidate, and keep private material out of issues, attachments, and review comments.

Recreate `tests/identity-v1.json` by hand with a fictional project UUID, topic and revision token, the three identity choices and a changed-storage conflict. Use a synthetic scan ID, counts, revision, status, resource mode and limits for `tests/tasks-v1.json`. These original fixtures include no real directories, credentials or third-party material and may be redistributed with the source.

The hand-written `tests/file-review-v1.json` fixture uses synthetic paths and short placeholder IDs for a replacement, two separate records with equal contents, a disconnected folder, a hard link, and a prior location. Recreate it with fictional names and placeholder revisions. It contains no user files or third-party content and can be distributed with the source.

Recreate `tests/versions-v1.json` with two fictional project files, a group and a final selection followed by an explicit clear request. Recreate `tests/rename-v1.json` with two synthetic relative paths, a placeholder preview token and a completed operation. These hand-written fixtures contain no user content and may be redistributed with the source.
