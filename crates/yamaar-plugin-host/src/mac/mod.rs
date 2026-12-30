//! The macOS calls the host needs, declared here (no crate, no Objective-C or C++ source): CoreFoundation, bundles, and the
//! Objective-C runtime for windows and views. NOT RUN: written against Apple's headers and compiled for both processors, but
//! never executed on a Mac.
pub mod bundle;
pub mod objc;
