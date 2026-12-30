# ADR-0032: One workflow, Studio; Beat Lab Mode removed

Status: Accepted (owner decision, 2026-12-30). Supersedes the two-workspace parts of ADR-0018 and, for the user interface only, the lane controls of ADR-0002.

## Context

The application had two workspaces over one project: Studio (track rows, linear timeline) and Beat Lab (Playlist lanes, PAT / SONG, Pencil). The owner decided to keep Studio only.

## Decision

1. Beat Lab Mode, its mode switch, lane rows, Pencil and PAT / SONG toolbar are removed.
2. Patterns, pattern clips and the Channel Rack (Beat Station) stay and are Studio features. What could only be done from Beat Lab moves to Studio first: editing a pattern's notes in the piano roll, routing a rack channel to a Mixer Insert, browsing empty Mixer Inserts, and looping the selected pattern alone.
3. The project format does not change (written version 22). Lane data (`beatLabLanes`, clip and track `lane`) is read, preserved and written back. It is no longer shown as rows.
4. A lane's stored Mute / Solo keeps changing what is heard, as before. Studio says so when a project that has any is open, and offers one undoable command that clears lane Mute / Solo.
5. Names in the file format and in code that start with `beatLab` / `beat_lab` but describe shared data (Mixer Inserts, lanes) are kept.

## Consequences

Projects open and sound as they did; `yamaar-app/tests/legacy_lane_compat.rs` holds this with fixtures and an audio baseline recorded before the removal. Lane names, colours and icons are kept in the file but have no screen.
