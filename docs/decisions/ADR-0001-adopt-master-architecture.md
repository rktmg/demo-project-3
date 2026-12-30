# ADR-0001 — Adopt the Master Architecture direction

Status: Accepted – design pending. Date: 2026-12-09.

## Context
`VISION.md` and the Master Architecture Blueprint describe one DAW, one canonical Project, one State Manager, one engine, one global Mixer/Routing model, one command-based undo/redo, and two workspaces (Studio, Beat Lab). The audit (`AUDIT_2026-12-09.md`) found the codebase is a strong, tested, legacy-compatible Studio/Beat Lab engine whose data model differs from the target in the points listed there (L1–L13).

## Decision
The owner approves the *direction*. Implementation is staged (P0–P3, `ROADMAP.md`), each stage separately approved. No Clip Launcher or Session Grid is introduced. The 24-crate layout is kept; responsibilities move *inside* crates (see `FILE_BY_FILE_PLAN.md`).

## Current verified behaviour
See audit sections B–L. Notably: UI `StudioState` is the working copy (`yamaar-app/src/project_view/to_project.rs:46,82`), `yamaar-edit` has no dependants, `insert_index` has no Unassigned value (`yamaar-model/src/clip.rs:193-195`).

## Consequences
Model-level changes (typed IDs, `Assignment`, Patterns, State Manager) with a format bump (ADR-0006). Existing tests that pin contradicting behaviour are *rewritten with justification*, never deleted silently.
