//! What a private key leaves behind. Moved values and the curve arithmetic copy the key, and the
//! one-time number inside each signature that gives the key away, onto the stack, where no destructor
//! reaches them. This reads the stack under a call after it has returned: all that making a key or
//! signing used must have been overwritten.
#![allow(unsafe_code)]

use std::hint::black_box;

use df_hyperliquid_core::account::LocalKey;

/// What is looked at, more than any call here uses.
const DEPTH: usize = 256 * 1024;
/// The first bytes under the caller, which the functions of this test use themselves.
const OWN: usize = 4 * 1024;
const PATTERN: u8 = 0xa5;

/// Fills the stack under the caller with a pattern.
#[inline(never)]
fn fill() {
    let mut pattern = [PATTERN; DEPTH + 2 * OWN];
    black_box(&mut pattern);
}

/// The stack under the caller, nearest byte first.
#[inline(never)]
fn under(top: usize) -> Vec<u8> {
    let mut seen = Vec::with_capacity(DEPTH);
    for down in OWN..DEPTH {
        // SAFETY: `fill` has just used this part of the thread's own stack, so it is mapped, and a
        // volatile read of a byte of it has no other effect.
        seen.push(unsafe { std::ptr::read_volatile((top - down) as *const u8) });
    }
    seen
}

/// How many bytes `call` left under itself that are neither the pattern nor zero.
#[inline(never)]
fn left_by(call: impl FnOnce()) -> usize {
    let here = 0u8;
    let top = black_box(&raw const here) as usize;
    fill();
    call();
    under(top).into_iter().filter(|byte| *byte != PATTERN && *byte != 0).count()
}

/// A call that overwrites nothing of what it used.
#[inline(never)]
fn untidy() {
    let mut used = [1u8; 40_000];
    black_box(&mut used);
}

/// The overwriting itself may leave a return address or two. A key is longer.
const LESS_THAN_A_KEY: usize = 32;

#[test]
fn a_key_and_its_signatures_leave_nothing_on_the_stack() {
    let look = || {
        assert!(left_by(untidy) > 30_000, "this test sees what a call leaves");
        let secret = Box::new([7u8; 32]);
        // The first use computes a table of public points far down the stack.
        let key = LocalKey::from_bytes(&secret).unwrap();
        let made = left_by(|| assert_eq!(LocalKey::from_bytes(&secret).unwrap().address(), key.address()));
        assert!(made < LESS_THAN_A_KEY, "making a key left {made} bytes");
        let signed = left_by(|| assert!(key.sign_digest(&[9; 32]).is_ok()));
        assert!(signed < LESS_THAN_A_KEY, "a signature left {signed} bytes");
    };
    std::thread::Builder::new().stack_size(4 * 1024 * 1024).spawn(look).unwrap().join().unwrap();
}
