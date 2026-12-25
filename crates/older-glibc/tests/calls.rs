//! The functions of `src/older.c`, called as C code in the app calls them.
#![cfg(all(target_os = "linux", target_env = "gnu"))]

use std::ffi::{c_char, c_int, c_long, c_ulong};

use alfonso_older_glibc as _;

unsafe extern "C" {
    fn __isoc23_strtol(text: *const c_char, end: *mut *mut c_char, base: c_int) -> c_long;
    fn __isoc23_strtoul(text: *const c_char, end: *mut *mut c_char, base: c_int) -> c_ulong;
    fn __isoc23_sscanf(text: *const c_char, format: *const c_char, ...) -> c_int;
}

#[test]
fn numbers_are_read_as_the_older_functions_read_them() {
    let none = std::ptr::null_mut();
    // SAFETY: every text ends in a NUL, no end is asked for, and each format
    // names the types of the places it is given.
    unsafe {
        assert_eq!(__isoc23_strtol(c"-42 rest".as_ptr(), none, 10), -42);
        assert_eq!(__isoc23_strtoul(c"ff".as_ptr(), none, 16), 255);
        // The newer copy of this reads a binary number here, the older one
        // stops after its first digit.
        assert_eq!(__isoc23_strtol(c"0b101".as_ptr(), none, 0), 0);
        let (mut whole, mut part): (c_int, f32) = (0, 0.);
        let read = __isoc23_sscanf(
            c"7 0.5".as_ptr(),
            c"%d %f".as_ptr(),
            &raw mut whole,
            &raw mut part,
        );
        assert_eq!((read, whole, part), (2, 7, 0.5));
    }
}

#[test]
fn lengths_are_right() {
    let (x, y) = std::hint::black_box((3_f64, 4_f64));
    assert_eq!(x.hypot(y), 5.);
    assert_eq!((x as f32).hypot(y as f32), 5.);
    // Neither squares its way out of range, nor loses an end that is one.
    let far = std::hint::black_box(1e300_f64);
    assert_eq!((3. * far).hypot(4. * far), 5. * far);
    assert_eq!(
        f64::INFINITY.hypot(std::hint::black_box(f64::NAN)),
        f64::INFINITY
    );
}

/// The standard library still starts programs with its two newer functions
/// answered by ours.
#[test]
fn a_program_still_starts() {
    let code = std::process::Command::new("sh")
        .args(["-c", "exit 7"])
        .status()
        .unwrap()
        .code();
    assert_eq!(code, Some(7));
}
