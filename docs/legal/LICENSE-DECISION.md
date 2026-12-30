# Campaign 11.1: project license decision report (no license has been chosen or added)

**This is information for the owner's decision, not legal advice and not a recommendation.** Nothing in the repository was changed: every crate still says `LicenseRef-Proprietary` (a placeholder) and there is still no LICENSE file.

## Facts that constrain the choice
- **No inbound third-party code**: 24 first-party crates, no registry/git dependency (cargo-audit and cargo-deny confirmed in Campaign 11). So no dependency forces a license (no copyleft inheritance to worry about).
- **VST3**: no Steinberg SDK source is compiled in (see docs/legal/VST3-PROVENANCE.md). The current SDK (3.8.x, header repository `vst3_pluginterfaces` at tag v3.8.1_build_84) is MIT-licensed, which does not restrict the license of a host that uses it. Using the "VST" name or logo is a separate trademark matter.
- **Third-party plug-ins loaded at run time** keep their own licenses; hosting them in a separate worker process does not change this, and a GPL plug-in being loaded is a question for that plug-in's terms, not for this project's license (legal review if you plan to bundle any).
- **Copyright holder**: the owner must hold (or have assignments for) all code in the repository before licensing it; contributors' rights are not recorded anywhere in the repository.
- Operating-system libraries are loaded, not shipped (ALSA, X11, CoreAudio, Cocoa, Win32).

## Options and their implications
| Option | Others may | Obligations on you / on users | Typical fit | Things to know |
|---|---|---|---|---|
| **Proprietary EULA (closed source)** | use the binary under your terms only | you write and maintain the terms (warranty disclaimer, liability limits, redistribution, plug-in/third-party notices) | commercial product, paid or free | needs a real EULA text and lawyer review; source ZIP deliveries like these must stay private; no outside contributions without a CLA |
| **MIT** | do almost anything, including closing the source | keep the copyright + permission notice | maximum adoption, no revenue protection | cannot later force forks to share changes; commercial competitors can repackage it |
| **Apache-2.0** | like MIT, plus an express patent grant | keep notices, state changes; patent-retaliation clause | commercial-friendly with patent clarity | longer text; NOTICE file handling |
| **MPL-2.0** | use in closed products; changes to MPL **files** must be shared | file-level copyleft | middle ground | modified files stay open, the rest of a combined product can stay closed |
| **GPL-3.0** | use, change, redistribute | whoever distributes must offer source under GPL; derivative works GPL | keep improvements open | strongly limits closed commercial use of the code by others; interaction with proprietary plug-ins and app stores needs separate analysis |
| **AGPL-3.0** | as GPL, plus network use triggers source offer | as GPL | rarely relevant to a desktop DAW | - |
| **Dual licensing (open + commercial)** | open users under GPL/AGPL; buyers under a commercial license | you must own all copyrights (CLA) | open core with paid closed use | needs copyright assignment from every contributor |
| **Source-available (e.g. BSL-style)** | read/use under restrictions, converts later | restrictions are custom text | delayed opening | not "open source" by OSI definition; custom text needs legal review |

## What is needed once you decide
1. Put the license text in `LICENSE` at the repository root (the exact SPDX text, with the correct year and holder).
2. Replace `license = "LicenseRef-Proprietary"` in `Cargo.toml` (workspace) with the SPDX id (or `license-file`); update `deny.toml` `allow` accordingly and re-run `cargo deny check`.
3. For an EULA: write it, then use `license-file = "EULA.txt"`.
4. Keep the MIT notice of any Steinberg header text you later copy; follow the VST usage guidelines before using "VST" on packaging or in the about box.
5. Record contributor/assignment status.

## Questions only you (or a lawyer) can answer
Who owns the code (employer, contractors, AI-assisted contributions)? Is source distribution intended? Are paid plug-in bundles planned? Which jurisdictions? Is the "YamAar" name registered?
