# Project management

Status: **IMPLEMENTED** (Linux). Windows/macOS file-system behaviour **UNVERIFIED**.

## Files

* Project files are JSON text, extension `.yamaarproject`, root tag `YamAarStudioProject`. Current written version: **22**. All versions 1 to 21 can be read.
* **New** projects are written as version 22 from their first save.
* **Opening an older project never rewrites it.** The first Save only explains what conversion would do (counts of lanes, Unassigned clips, rack references) and asks you to **Save again to confirm**; the confirming Save keeps the original as `<file>.v<N>.bak`, converts, writes, reads the file back and checks that nothing was lost. Older versions of the program cannot open the converted file; downgrading is not supported.
* A project from a **newer** program version can be edited in memory but is not saved by this version: Save and Save As refuse it, so nothing on disk is overwritten.

## Saving safely

* Saves are atomic (temp file + rename).
* With **Keep a backup** on, the previous file becomes `<file>.bak` (only if it still parses).
* A damaged file is moved to `<file>.damaged-<stamp>` and `<file>.bak` is tried.
* **Auto-save** writes recovery copies (`.yrec`, two alternating checksummed slots per project) into the settings folder's `recovery/` directory at 15, 30, 60 (default), 120 or 300 seconds, only while the switch is on and the project changed. It never touches the project file. A clean quit or manual save removes obsolete copies; leftovers after a crash are offered on the Projects page next start; copies older than 14 days are deleted at start.

## Everything else

Recent projects, templates (`crates/yamaar-app/src/templates.rs`), notes panel (saved in the project), Browser panel (files, projects, inserts, devices, plug-ins). Settings folder: `YAMAAR_CONFIG_DIR` overrides it.

See [../architecture/SERIALIZATION.md](../architecture/SERIALIZATION.md).
