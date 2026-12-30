# Installation

**There is no installer and no packaged release.** `docs/legal/` and `docs/development/RELEASE-PROCESS.md` explain why a release cannot be cut yet (no licence decision, no signing, no native Windows/macOS evidence).

YamAarStudio is used from a source checkout:

1. Check [REQUIREMENTS.md](REQUIREMENTS.md).
2. Build it: [BUILD.md](BUILD.md).
3. Start it: [FIRST-RUN.md](FIRST-RUN.md).

The build produces these executables in `target/release/` (or `target/debug/`), all defined by `[[bin]]` entries in the crate manifests:

| Executable | Crate | Purpose |
|---|---|---|
| `yamaar-gui` | `yamaar-app` | the application window and the headless screenshot/self-test modes |
| `yamaar` | `yamaar-app` | command-line tool: device list, tone test, project playback, offline render |
| `yamaar-plugin-worker` | `yamaar-plugin-worker` | the plug-in worker process (scanning, validation, plug-in audio for playback and renders). The application looks for it next to the running program or in `YAMAAR_PLUGIN_WORKER` |
| `yamaar-plugin-scan` | `yamaar-plugin-sandbox` | command-line plug-in scanner |
| `yamaar-plugin-run` | `yamaar-plugin-engine` | command-line plug-in runner used by tests and diagnostics |

Keep `yamaar-plugin-worker` in the same directory as `yamaar-gui` (or in `../libexec/yamaarstudio/` or `../lib/yamaarstudio/` relative to it), from the same build. Without it no plug-in is scanned, loaded or rendered; the application says so and never runs plug-ins inside itself instead. On Windows the file is `yamaar-plugin-worker.exe`.

Plug-ins are looked for in the standard folders of each system: VST3 and LV2 on Linux, VST3 on Windows, VST3 and Audio Units on macOS. The list, and the variables that replace it, is in [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md), *Formats and platforms*. Hosting on Windows and macOS is experimental: it has not been run on those systems.
