Reference outputs of the ORIGINAL JUCE (v12, phase-12 tree) `Engine/AudioEdit.cpp` and `Engine/Resampler.cpp`, produced at
development time by a small C++ harness compiled with g++ -O2 -std=c++20 against that tree (which stays read-only). The harness
source was removed from this repository in the Rust-only cleanup (it is in git history before that commit); the output files here
are the golden data the Rust tests use and do not need it. `*.f32` are raw little-endian f32, channels one after
another; `gen_out.txt` is what the harness printed (frame counts, tempo estimate, warp map values). `warp_reference.rs` compares
the Rust port with these files. Regenerate: `g++ -O2 -std=c++20 -I<juce>/Source gen.cpp <juce>/Source/Engine/AudioEdit.cpp
<juce>/Source/Engine/Resampler.cpp -o gen && ./gen <this dir>`.
