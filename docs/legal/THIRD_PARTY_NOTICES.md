# THIRD_PARTY_NOTICES

## Inter (typeface), included since 2026-12-24
`Inter-Regular.otf` and `Inter-Bold.otf`, version 4.0, from the official release `Inter-4.0.zip` of https://github.com/rsms/inter (SHA-256 of the archive: `ff970a5d4561a04f102a7cb781adbd6ac4e9b6c460914c7a101f15acb7f7d1a4`). They are in `crates/yamaar-gfx/assets/fonts/`, unmodified, and are embedded in the application.

Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)

This Font Software is licensed under the SIL Open Font License, Version 1.1. The full text is in `crates/yamaar-gfx/assets/fonts/Inter-OFL-1.1.txt`.

What the licence text says, as read for this project (no legal advice): the fonts may be used, embedded and sold **with** software, also commercially; they may not be sold by themselves; every copy must contain the copyright notice and the licence, as a text file or in a form the user can easily see; the names of the authors may not be used to promote a product. The licence file names no Reserved Font Name. The licence covers the fonts only, not the documents or the program that use them. **A release must therefore include `Inter-OFL-1.1.txt`.**

| File | SHA-256 |
|---|---|
| `Inter-Regular.otf` | `be6d709dcb730ddaf050cbdae6fe89bd56d5d14dc66885639bbf6f06bd03521b` |
| `Inter-Bold.otf` | `00fd6f4691ee8884a33b46bf45851b341927c37c30064f558e1befb242971c49` |

## Earlier entries
They describe their checkpoints and are not changed.

Checkpoint 06 adds no third-party code. Runtime-loaded OS libraries used by the GUI: libX11 (Linux), user32/gdi32 (Windows), AppKit/CoreGraphics (macOS) — see LICENSE_AUDIT_REPORT.md.
Runtime-loaded system library (not distributed by us): ALSA `libasound` (LGPL-2.1) on Linux — see LICENSE_AUDIT_REPORT.md.
No third-party source or binary is included in this checkpoint. The build links the Rust standard library (Apache-2.0 OR MIT per the Rust Project COPYRIGHT; std-specific notices unverified, see APPROVED_DEPENDENCIES.md). Distribution of binaries must include the Rust std notices — TODO before release.
CP08ck adds no third-party code or binary.
CP08cj adds no third-party code or binary.
CP08ci adds no third-party code or binary.
CP08ch adds no third-party code or binary.
CP08cg adds no third-party code or binary.
CP08cf adds no third-party code or binary.
CP08ce adds no third-party code or binary.
CP08cd adds no third-party code or binary.
CP08ct adds no third-party code or binary.
CP08cs adds no third-party code or binary.
CP08cr adds no third-party code or binary.
CP08cq adds no third-party code or binary.
CP08cp adds no third-party code or binary.
CP08co adds no third-party code or binary.
CP08cn adds no third-party code or binary.
CP08cm adds no third-party code or binary.
CP08cl adds no third-party code or binary.
CP08cc adds no third-party code or binary.

CP08cb adds no third-party code or binary.

CP08ca adds no third-party code or binary.

CP08bz adds no third-party code or binary.

CP08by adds no third-party code or binary.

CP08bx adds no third-party code or binary.
CP08bw adds no third-party code or binary.
CP08bv adds no third-party code or binary.
CP08bu adds no third-party code or binary.
CP08bt adds no third-party code or binary.
CP08bs adds no third-party code or binary.
CP08br adds no third-party code or binary.
CP08bq adds no third-party code or binary.
CP08bo adds no third-party code or binary.
CP08bn adds no third-party code or binary.
CP08bm adds no third-party code or binary.
CP08bl adds no third-party code or binary.
CP08bk adds no third-party code or binary.
CP08bj adds no third-party code or binary.
CP08bi adds no third-party code or binary.
CP08bh adds no third-party code or binary.
CP08bg adds no third-party code or binary.
CP08bf adds no third-party code or binary.
CP08be adds no third-party code or binary.
CP08bd adds no third-party code or binary.
CP08bc adds no third-party code or binary.
CP08bb adds no third-party code or binary.
CP08ba adds no third-party code or binary.
CP08az adds no third-party code or binary.
CP08ay adds no third-party code or binary (one more function of the system ALSA library is looked up at run time).

CP08ax adds no third-party code or binary (standard library only).

CP08aw adds no third-party code or binary (standard library only; no new system library).
CP08av adds no third-party code or binary. `yamaar-midi-io` and the new audio-device code call the system's ALSA library (`libasound.so.2`, LGPL-2.1) through `dlopen` at run time on Linux only; it is not bundled. Licence text not re-read in this checkpoint.

## LV2 and Audio Units
No third-party code, binary or library was added. The LV2 interface (structure layouts, URIs, the meaning of its terms) was re-declared in Rust from the published specification and its headers, which are under the ISC licence; no header text is included. The parts of AudioToolbox, CoreFoundation, AppKit and the Objective-C runtime that the macOS code calls were declared from Apple's published interface, and are the system's own libraries at run time. The test plug-ins in `crates/yamaar-test-plugins` are our own code. Real plug-ins were run for testing from the distribution's packages; none is included. "Audio Units" is a term of Apple Inc.

## CP09d
No third-party code, binary or system library was added. Only our own fixture plug-ins were run; no plug-in was downloaded.

## CP09c
No third-party code, binary or system library was added. No plug-in was downloaded; only our own fixture module was run.

## VST3 (CP09b)
Still no Steinberg SDK code. The additional interfaces (`IBStream`, `IEventList`, `Event`, `IEditController` state calls, `IComponentHandler`, `IParameterChanges`, `IConnectionPoint`) were re-declared by reading the public SDK headers / documentation (the `Event` layout and the `IEventList` id were checked against the text of `ivstevents.h` as published on a mirror); struct sizes are derived from C layout rules. The test plug-ins are our own code. The owner must still check the VST3 licence and trademark terms.

## VST3 (CP09a)
No Steinberg SDK code is included or linked. The VST3 binary interface (ids, structure layouts, vtable order) was re-declared from reading the public SDK headers and checked against them. "VST" is a trademark of Steinberg Media Technologies GmbH; the owner must check the VST3 licence and trademark terms before any commercial release.
