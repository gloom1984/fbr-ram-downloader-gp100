//! Checked access to a card's registers.
//!
//! [`Bar0`] is the raw 32-bit access a backend provides. [`Regs`] is the only way
//! the rest of the crate touches it, so every access is checked for alignment and
//! range, and nothing can read a GV100's write-only multicast window or touch a
//! GP100's broadcast window.

use crate::error::Error;
use crate::regs::{Chip, BAR0_SIZE, PMC_BOOT_0};

/// Raw register access, implemented by the mmap backend and the simulator.
pub trait Bar0 {
    fn read32(&self, off: u32) -> u32;
    fn write32(&self, off: u32, val: u32);
}

impl<T: Bar0 + ?Sized> Bar0 for &T {
    fn read32(&self, off: u32) -> u32 {
        (**self).read32(off)
    }

    fn write32(&self, off: u32, val: u32) {
        (**self).write32(off, val)
    }
}

impl<T: Bar0 + ?Sized> Bar0 for Box<T> {
    fn read32(&self, off: u32) -> u32 {
        (**self).read32(off)
    }

    fn write32(&self, off: u32, val: u32) {
        (**self).write32(off, val)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadOnly,
    ReadWrite,
}

/// A card's registers, behind the checks. The chip decides the canary value
/// and which offsets are forbidden.
pub struct Regs<B> {
    bar: B,
    access: Access,
    chip: Chip,
}

impl<B: Bar0> Regs<B> {
    pub fn new(bar: B, access: Access, chip: Chip) -> Self {
        Self { bar, access, chip }
    }

    /// Which HBM2 generation this card carries.
    pub fn chip(&self) -> Chip {
        self.chip
    }

    pub fn read(&self, off: u32) -> Result<u32, Error> {
        check(off)?;
        if self.chip.no_read().contains(&off) {
            return Err(Error::Forbidden(off));
        }
        Ok(self.bar.read32(off))
    }

    pub fn write(&self, off: u32, val: u32) -> Result<(), Error> {
        check(off)?;
        if self.access == Access::ReadOnly {
            return Err(Error::ReadOnly);
        }
        if self.chip.no_write().contains(&off) {
            return Err(Error::NoBroadcast(off));
        }
        self.bar.write32(off, val);
        Ok(())
    }

    /// Fails unless PMC_BOOT_0 reads as this card's chip.
    pub fn canary(&self) -> Result<(), Error> {
        let expected = self.chip.boot0();
        match self.read(PMC_BOOT_0)? {
            value if value == expected => Ok(()),
            found => Err(Error::Canary { found, expected }),
        }
    }
}

fn check(off: u32) -> Result<(), Error> {
    if !off.is_multiple_of(4) {
        return Err(Error::Misaligned(off));
    }
    if off as usize + 4 > BAR0_SIZE {
        return Err(Error::OutOfRange(off));
    }
    Ok(())
}
