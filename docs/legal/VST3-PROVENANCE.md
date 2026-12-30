# Campaign 11.1: VST3 interface provenance check

## What was checked
- Project side: `crates/yamaar-plugin-host/src/vst3/` (17 files, 5 203 lines). `abi.rs` states the declarations were "written from the published interface layout ... no code is taken from the SDK".
- SDK side: the public header repository `steinbergmedia/vst3_pluginterfaces`, cloned today (HEAD `4f547e8e102b47de4a8b8aaf343c73b700786372`, tag `v3.8.1_build_84`), license file = **MIT, "Copyright (c) 2026, Steinberg Media Technologies GmbH"**. Each header carries a pointer to the license terms in the repository.
- Method (mechanical, reproducible): every source/comment line of at least 40 characters in the VST3 host modules (1 371 lines, whitespace and comment markers normalised) was compared with every line of every `.h` file of the SDK headers. **0 lines occur verbatim in the SDK.** Script: in `docs/legal/vst3_similarity_check.py`.

## What this does and does not show
- It supports "no source text was copied from the 3.8.1 headers". It is a **text heuristic**: it cannot detect translated or reformatted copying, and says nothing about copying from other SDK versions.
- Interface identifiers (16-byte class/interface ids), result codes, method order and struct layouts are dictated by binary compatibility and are the same in any implementation; whether a particular such fact is protectable is a legal question (not answered here).
- Older SDK releases (<= 3.7.x) were offered under Steinberg's proprietary agreement or GPLv3. No older SDK was compared, and the repository does not record which version the original author consulted.

## Unresolved questions for the owner / counsel
1. Which SDK version was the "published interface layout" taken from (pre-3.8 dual-licensed or 3.8+ MIT)? If pre-3.8, did the author accept the proprietary agreement or rely on GPLv3 terms? (Not recorded.)
2. Whether, given the MIT grant for 3.8+, any attribution notice is wanted in the repository for the re-declared layouts (MIT requires the notice only if copyright-protected text is copied; none was found verbatim).
3. Trademark: "VST" is Steinberg's trademark; use of the name/logo in product names, packaging, website or about box must follow Steinberg's usage guidelines (optional to use, mandatory to follow if used). The repository today uses "VST3" in documentation and UI strings describing plug-in compatibility; no logo.
4. Whether bundling or shipping any third-party plug-in (e.g. as demo content) is intended: each has its own license.
No legal conclusion is drawn here.
