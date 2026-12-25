//! Kani proof for the Windows key names. What the proofs are and how to run them: tests/README.md.

use super::*;

/// Whatever Windows (or a program faking key presses) sends, naming the key never crashes the capture thread. Covers
/// every virtual key, every scancode and both values of the extended flag.
#[kani::proof]
fn naming_a_key_never_panics() {
    let name = code_name(kani::any(), kani::any(), kani::any());
    kani::cover!(name.is_some(), "a key with a name");
    kani::cover!(name.is_none(), "a key without a name");
}
