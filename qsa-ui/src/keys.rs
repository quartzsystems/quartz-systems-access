// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Keys and their modifiers, as the 5250 display and the keyboard map name
//! them, apart from any toolkit. The codes are FLTK's (X11's keysyms, a
//! character's own code for a printable key), so FLTK's keys map across
//! one for one, and the names are FLTK's too.

#![allow(non_upper_case_globals)]

use std::ops::{BitOr, BitOrAssign};

/// A key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key(i32);

impl Key {
    pub const None: Key = Key(0);
    pub const BackSpace: Key = Key(0xff08);
    pub const Tab: Key = Key(0xff09);
    pub const Enter: Key = Key(0xff0d);
    pub const Pause: Key = Key(0xff13);
    pub const ScrollLock: Key = Key(0xff14);
    pub const Escape: Key = Key(0xff1b);
    pub const Home: Key = Key(0xff50);
    pub const Left: Key = Key(0xff51);
    pub const Up: Key = Key(0xff52);
    pub const Right: Key = Key(0xff53);
    pub const Down: Key = Key(0xff54);
    pub const PageUp: Key = Key(0xff55);
    pub const PageDown: Key = Key(0xff56);
    pub const End: Key = Key(0xff57);
    pub const Print: Key = Key(0xff61);
    pub const Insert: Key = Key(0xff63);
    pub const Menu: Key = Key(0xff67);
    pub const NumLock: Key = Key(0xff7f);
    /// The keypad's keys are this plus the character on them.
    pub const KP: Key = Key(0xff80);
    pub const KPEnter: Key = Key(0xff8d);
    /// F1; F2 to F24 follow it.
    pub const F1: Key = Key(0xffbe);
    pub const ShiftL: Key = Key(0xffe1);
    pub const ShiftR: Key = Key(0xffe2);
    pub const ControlL: Key = Key(0xffe3);
    pub const ControlR: Key = Key(0xffe4);
    pub const CapsLock: Key = Key(0xffe5);
    pub const MetaL: Key = Key(0xffe7);
    pub const MetaR: Key = Key(0xffe8);
    pub const AltL: Key = Key(0xffe9);
    pub const AltR: Key = Key(0xffea);
    pub const Delete: Key = Key(0xffff);

    /// The key's code.
    pub const fn bits(self) -> i32 {
        self.0
    }

    /// The key with code `code`.
    pub const fn from_i32(code: i32) -> Key {
        Key(code)
    }

    /// The key of a character: its code.
    pub const fn from_char(c: char) -> Key {
        Key(c as i32)
    }
}

/// Modifiers held with a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut(i32);

impl Shortcut {
    pub const None: Shortcut = Shortcut(0);
    pub const Shift: Shortcut = Shortcut(0x0001_0000);
    pub const Ctrl: Shortcut = Shortcut(0x0004_0000);
    pub const Alt: Shortcut = Shortcut(0x0008_0000);
    pub const Meta: Shortcut = Shortcut(0x0040_0000);

    /// The modifiers' bits, FLTK's.
    pub const fn bits(self) -> i32 {
        self.0
    }

    /// The modifiers of bits `bits` (FLTK's), the four above only.
    pub const fn from_bits(bits: i32) -> Shortcut {
        Shortcut(bits & (0x0001_0000 | 0x0004_0000 | 0x0008_0000 | 0x0040_0000))
    }

    /// Whether all of `other` is held.
    pub const fn contains(self, other: Shortcut) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether any of `other` is held.
    pub const fn intersects(self, other: Shortcut) -> bool {
        self.0 & other.0 != 0
    }
}

impl BitOr for Shortcut {
    type Output = Shortcut;
    fn bitor(self, other: Shortcut) -> Shortcut {
        Shortcut(self.0 | other.0)
    }
}

impl BitOrAssign for Shortcut {
    fn bitor_assign(&mut self, other: Shortcut) {
        self.0 |= other.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_combine_and_are_found() {
        let s = Shortcut::Ctrl | Shortcut::Shift;
        assert!(s.contains(Shortcut::Ctrl));
        assert!(!s.contains(Shortcut::Alt));
        assert!(s.intersects(Shortcut::Alt | Shortcut::Shift));
        assert_eq!(Shortcut::from_bits(s.bits() | 0x20), s);
        assert_eq!(Key::from_char('a').bits(), 0x61);
    }
}
