# Project Documentation

Start with the document for your task.

## User Guides

- [`../README.md`](../README.md): build, install, and use this macOS fork of Hex.
- [`transforms.md`](transforms.md): TypeScript transformation API (`~/.config/hex/hex.config.ts`).
- [`admin.md`](admin.md): macOS managed-preference feature locks (`anomaly.hex`).

## Engineering Reference & Contracts

- [`../AGENTS.md`](../AGENTS.md): workflow, repo layout, cross-cutting invariants, and verification commands.
- [`design-system.md`](design-system.md): Rune + `rune-kit` + OpenCode theme tokens, shared UI pieces, copy rules, and `--snap` scenes.
- [`cli.md`](cli.md): `hex` control CLI and `POST /control` protocol contract.
- [`transcript-cli.md`](transcript-cli.md): read-only `hex history` and `hex meetings` JSON contracts.
- [`streams.md`](streams.md): live `/streams` pushed-audio transcription contract.
- [`hex-annotation.md`](hex-annotation.md): `.hexannotation` v1 package format, legacy `.scrawl` discovery, and router boundaries.
- [`opencode-compatibility.md`](opencode-compatibility.md): OpenCode loopback service discovery and HTTP generation contract.
- [`specs/hex-words.md`](specs/hex-words.md): cross-platform `.hexwords` v1 vocabulary and word-replacement file spec.
- [`perf.md`](perf.md): strobe benchmark harness and isolated desktop benchmark cases.

## Releases

`releases/` contains versioned release notes (`docs/releases/<X.Y.Z>.md`) from upstream, kept as history.
