//! On Linux, functions that would otherwise tie a program to the newest
//! glibc of the computer that built it. `src/older.c` says which and why.
//! Elsewhere this crate is empty.
//!
//! `script/release/check-glibc.sh` measures what the finished programs need,
//! and stops a release that needs a newer glibc than this keeps to.
#![no_std]
