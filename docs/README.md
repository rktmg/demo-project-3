# YamAarStudio documentation

Status words: **IMPLEMENTED**, **PARTIALLY IMPLEMENTED**, **PLANNED**, **UNVERIFIED**. Source and tests outrank documents. Last rebuilt against the Campaign 11.1 source checkpoint plus its comment-only consistency correction; see [status/DOCUMENTATION-AUDIT.md](status/DOCUMENTATION-AUDIT.md) for what was verified.

## Start here

| If you want to | Read |
|---|---|
| build and run it | [getting-started/REQUIREMENTS.md](getting-started/REQUIREMENTS.md), [BUILD.md](getting-started/BUILD.md), [INSTALLATION.md](getting-started/INSTALLATION.md), [FIRST-RUN.md](getting-started/FIRST-RUN.md) |
| use it | [user-guide/](user-guide/STUDIO-MODE.md) |
| understand the design | [architecture/OVERVIEW.md](architecture/OVERVIEW.md) |
| change code | [../AGENTS.md](../AGENTS.md), [development/ADDING-FEATURES.md](development/ADDING-FEATURES.md), [development/CODE-STYLE.md](development/CODE-STYLE.md) |
| find a bug | [development/DEBUGGING.md](development/DEBUGGING.md), [development/TROUBLESHOOTING.md](development/TROUBLESHOOTING.md) |
| know what works and what is proven | [status/IMPLEMENTATION-STATUS.md](status/IMPLEMENTATION-STATUS.md), [testing/VERIFICATION.md](testing/VERIFICATION.md), [status/KNOWN-LIMITATIONS.md](status/KNOWN-LIMITATIONS.md) |

## Map

* **getting-started/**: REQUIREMENTS, INSTALLATION, BUILD, FIRST-RUN.
* **user-guide/**: [STUDIO-MODE](user-guide/STUDIO-MODE.md), [BEAT-STATION](user-guide/BEAT-STATION.md), [PLAYLIST](user-guide/PLAYLIST.md), [PIANO-ROLL](user-guide/PIANO-ROLL.md), [MIXER](user-guide/MIXER.md), [AUDIO-RECORDING](user-guide/AUDIO-RECORDING.md), [MIDI](user-guide/MIDI.md), [EFFECTS](user-guide/EFFECTS.md), [PROJECT-MANAGEMENT](user-guide/PROJECT-MANAGEMENT.md). Plus [LANGUAGES](LANGUAGES.md) (kept at this path because the Settings page mentions it).
* **architecture/**: [OVERVIEW](architecture/OVERVIEW.md), [PROJECT-MANAGER](architecture/PROJECT-MANAGER.md), [DATA-FLOW](architecture/DATA-FLOW.md), [SERIALIZATION](architecture/SERIALIZATION.md), [MIXER-ROUTING](architecture/MIXER-ROUTING.md), [AUDIO-ENGINE](architecture/AUDIO-ENGINE.md), [AUDIO-DEVICES](architecture/AUDIO-DEVICES.md), [GUI-ARCHITECTURE](architecture/GUI-ARCHITECTURE.md), [TOOLTIPS](architecture/TOOLTIPS.md), [PLUGIN-HOST](architecture/PLUGIN-HOST.md), [CRATE-REFERENCE](architecture/CRATE-REFERENCE.md), [MEDIA-CODECS](architecture/MEDIA-CODECS.md), [NEBULA-SYNTH](architecture/NEBULA-SYNTH.md).
* **development/**: [CODE-STYLE](development/CODE-STYLE.md), [ADDING-FEATURES](development/ADDING-FEATURES.md), [DEBUGGING](development/DEBUGGING.md), [TROUBLESHOOTING](development/TROUBLESHOOTING.md), [PERFORMANCE](development/PERFORMANCE.md), [RELEASE-PROCESS](development/RELEASE-PROCESS.md), [CI](development/CI.md).
* **testing/**: [TESTING-GUIDE](testing/TESTING-GUIDE.md), [TEST-MATRIX](testing/TEST-MATRIX.md), [VERIFICATION](testing/VERIFICATION.md), [EXTERNAL-VERIFICATION](testing/EXTERNAL-VERIFICATION.md), and dated evidence in `testing/evidence/campaign-11-1/`.
* **platforms/**: [LINUX](platforms/LINUX.md), [WINDOWS](platforms/WINDOWS.md), [MACOS](platforms/MACOS.md).
* **decisions/**: [index and the 15 ADRs](decisions/README.md).
* **status/**: [IMPLEMENTATION-STATUS](status/IMPLEMENTATION-STATUS.md), [KNOWN-LIMITATIONS](status/KNOWN-LIMITATIONS.md), [ROADMAP](status/ROADMAP.md), [DOCUMENTATION-AUDIT](status/DOCUMENTATION-AUDIT.md), [TRACEABILITY-VERIFICATION](status/TRACEABILITY-VERIFICATION.md), [SOURCE-TRACEABILITY](status/SOURCE-TRACEABILITY.md).
* **legal/**: [DEPENDENCIES](legal/DEPENDENCIES.md), [LICENSE-DECISION](legal/LICENSE-DECISION.md), [VST3-PROVENANCE](legal/VST3-PROVENANCE.md), [THIRD_PARTY_NOTICES](legal/THIRD_PARTY_NOTICES.md), [LICENSE_AUDIT_REPORT](legal/LICENSE_AUDIT_REPORT.md).

## Documentation rules

One source of truth per fact; link instead of copying. Describe only what the source does. Mark unrun platform/hardware/plug-in claims UNVERIFIED. Do not rewrite historical records (ADRs, evidence); supersede them. Previous documentation is preserved in the backup delivered with the rebuild, not in this tree.
