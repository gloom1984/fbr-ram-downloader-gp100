//! The registers behind the HBM memory clock, on GV100 and GP100.

use std::ops::Range;

/// BAR0 is 16 MiB on every board this tool knows.
pub const BAR0_SIZE: usize = 16 << 20;

/// Chip ID register, read before and after every step as a canary.
pub const PMC_BOOT_0: u32 = 0x00_0000;
/// What [`PMC_BOOT_0`] reads on a GV100.
pub const BOOT0_GV100: u32 = 0x1400_00A1;
/// What [`PMC_BOOT_0`] reads on a GP100.
pub const BOOT0_GP100: u32 = 0x1300_00A1;

/// Which HBM2 generation a card carries. The register layout, the canary, the
/// programming sequence and the clock formula differ between the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    /// Tesla V100: 16 partitions, one write-only multicast programming register.
    Gv100,
    /// Tesla P100: four HBM2 sites, programmed one site at a time.
    Gp100,
}

/// Multicast HBM PLL coefficient: one write reaches all 16 memory partitions.
/// It is write-only. Reading it hangs the GV100 register bus (the PRI ring).
pub const HBMPLL_COEFF_MC: u32 = 0x98_BC98;
/// The multicast window around [`HBMPLL_COEFF_MC`]. Nothing in it is ever read.
pub const NO_READ: Range<u32> = 0x98_8000..0x98_C000;

/// Memory partitions (FBPAs) on every Tesla V100: four HBM2 stacks.
pub const FBPA_COUNT: usize = 16;
const FBPA_CFG: u32 = 0x90_3C90;
const FBPA_COEFF: u32 = 0x90_3C98;
const FBPA_STRIDE: u32 = 0x4000;
/// PLL_LOCK in a partition's PLL CFG register.
pub const CFG_PLL_LOCK: u32 = 1 << 5;

/// HBM PLLs, each driving two partitions, each with a free-running 36-bit
/// DRAM cycle counter.
pub const HBM_PLL_COUNT: usize = 8;
const DRAM_COUNTER: u32 = 0x13_0000;
const DRAM_COUNTER_STRIDE: u32 = 0x100;

/// PLL reference clock.
pub const REF_MHZ: f64 = 27.0;
/// The PLL dividers every GV100 board boots with: its memory clock is set by
/// NDIV alone, 13.5 MHz a step.
pub const STOCK_MDIV: u8 = 2;
pub const STOCK_PLDIV: u8 = 1;

/// Unicast PLL CFG register of memory partition `i`.
pub fn fbpa_cfg(i: usize) -> u32 {
    FBPA_CFG + i as u32 * FBPA_STRIDE
}

/// Unicast PLL coefficient register of memory partition `i`.
pub fn fbpa_coeff(i: usize) -> u32 {
    FBPA_COEFF + i as u32 * FBPA_STRIDE
}

/// Low 32 bits of HBM PLL `j`'s DRAM cycle counter.
pub fn dram_counter_lo(j: usize) -> u32 {
    DRAM_COUNTER + j as u32 * DRAM_COUNTER_STRIDE + 0x34
}

/// High bits (35:32) of HBM PLL `j`'s DRAM cycle counter.
pub fn dram_counter_hi(j: usize) -> u32 {
    DRAM_COUNTER + j as u32 * DRAM_COUNTER_STRIDE + 0x38
}

/// The HBM2 sites a GP100 card uses, as FBPX numbers.
pub const GP100_SITES: [u8; 4] = [2, 6, 10, 14];
const GP100_FBPX_CFG: u32 = 0x90_1248;
const GP100_FBPX_COEFF: u32 = 0x90_1250;
/// The GP100 broadcast PLL window (`0x9A1248`/`0x9A1250` and their block).
/// Reading or writing it can hang the PRI ring, so nothing in it is ever
/// touched: GP100 cards are programmed site by site, by unicast write.
pub const GP100_BROADCAST: Range<u32> = 0x9A_1000..0x9A_2000;
const GV100_SITES: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

impl Chip {
    /// What [`PMC_BOOT_0`] reads on this chip: the canary value.
    pub fn boot0(self) -> u32 {
        match self {
            Chip::Gv100 => BOOT0_GV100,
            Chip::Gp100 => BOOT0_GP100,
        }
    }

    /// The PLL dividers the chip's boards ship with.
    pub fn stock_mdiv(self) -> u8 {
        match self {
            Chip::Gv100 => STOCK_MDIV,
            Chip::Gp100 => 1,
        }
    }

    pub fn stock_pldiv(self) -> u8 {
        1
    }

    /// The memory partitions this chip has, in read order. A GV100's partition
    /// index is its site; a GP100 uses FBPX sites 2, 6, 10 and 14.
    pub fn sites(self) -> &'static [u8] {
        match self {
            Chip::Gv100 => &GV100_SITES,
            Chip::Gp100 => &GP100_SITES,
        }
    }

    /// Unicast PLL CFG register of memory site `site`.
    pub fn cfg(self, site: u8) -> u32 {
        match self {
            Chip::Gv100 => fbpa_cfg(site as usize),
            Chip::Gp100 => GP100_FBPX_CFG + u32::from(site) * FBPA_STRIDE,
        }
    }

    /// Unicast PLL coefficient register of memory site `site`.
    pub fn coeff(self, site: u8) -> u32 {
        match self {
            Chip::Gv100 => fbpa_coeff(site as usize),
            Chip::Gp100 => GP100_FBPX_COEFF + u32::from(site) * FBPA_STRIDE,
        }
    }

    /// The one register a single write programs on this chip, when it has one:
    /// a GV100's multicast coefficient. A GP100 has none (broadcast is
    /// forbidden), so it is programmed site by site.
    pub fn multicast(self) -> Option<u32> {
        match self {
            Chip::Gv100 => Some(HBMPLL_COEFF_MC),
            Chip::Gp100 => None,
        }
    }

    /// The memory clock a coefficient sets on this chip. A GV100: 27 MHz ×
    /// NDIV / MDIV / PLDIV. A GP100: 27 MHz × NDIV / 2 — its /2 output divider
    /// is fixed hardware, not in the register, and the stock dividers are 1/1.
    pub fn mhz(self, coeff: Coeff) -> f64 {
        match self {
            Chip::Gv100 => coeff.mhz(),
            Chip::Gp100 => REF_MHZ * f64::from(coeff.ndiv()) / 2.0,
        }
    }

    /// The highest NDIV this tool sets on this chip: 1107 MHz on GV100; on
    /// GP100, 850.5 MHz — 864 MHz (NDIV 64) failed text-diff tests at a
    /// 1328 MHz core, so 64 and up are refused.
    pub fn max_ndiv(self) -> u8 {
        match self {
            Chip::Gv100 => 82,
            Chip::Gp100 => 63,
        }
    }

    /// The validated daily clock: 1053 MHz on GV100, 837 MHz on GP100.
    pub fn daily_ndiv(self) -> u8 {
        match self {
            Chip::Gv100 => 78,
            Chip::Gp100 => 62,
        }
    }

    /// The sprint clock: 1080 MHz on GV100, 850.5 MHz on GP100.
    pub fn sprint_ndiv(self) -> u8 {
        match self {
            Chip::Gv100 => 80,
            Chip::Gp100 => 63,
        }
    }

    /// Whether the card's real clock can be measured from DRAM cycle
    /// counters. Only GV100's are known; a GP100 is verified by register
    /// readback and PLL lock alone.
    pub fn has_meter(self) -> bool {
        matches!(self, Chip::Gv100)
    }

    /// Offsets that must never be read: a GV100's write-only multicast
    /// window, a GP100's broadcast window.
    pub fn no_read(self) -> Range<u32> {
        match self {
            Chip::Gv100 => NO_READ,
            Chip::Gp100 => GP100_BROADCAST,
        }
    }

    /// Offsets that must never be written: a GP100's broadcast window. (A
    /// GV100's multicast window is exactly what [`Chip::multicast`] writes.)
    pub fn no_write(self) -> Range<u32> {
        match self {
            Chip::Gv100 => 0..0,
            Chip::Gp100 => GP100_BROADCAST,
        }
    }

    /// Why a GP100 stops at NDIV 63, for the refusal message.
    pub fn ceiling_reason(self) -> Option<&'static str> {
        match self {
            Chip::Gv100 => None,
            Chip::Gp100 => Some("864 MHz failed text-diff tests at a 1328 MHz core"),
        }
    }
}

/// All-ones (BAR not answering) or 0xBADxxxxx (a PRI error) is not a register value.
pub fn is_bus_error(value: u32) -> bool {
    value == u32::MAX || value & 0xFFF0_0000 == 0xBAD0_0000
}

/// An HBM PLL coefficient: PLDIV in bits 21:16, NDIV in 15:8, MDIV in 7:0.
/// Memory clock = 27 MHz × NDIV / MDIV / PLDIV, so stock `0x14102` is 877.5 MHz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coeff(pub u32);

impl Coeff {
    pub fn ndiv(self) -> u8 {
        (self.0 >> 8) as u8
    }

    pub fn mdiv(self) -> u8 {
        self.0 as u8
    }

    pub fn pldiv(self) -> u8 {
        ((self.0 >> 16) & 0x3F) as u8
    }

    /// The same coefficient with a new NDIV. Everything else is kept.
    pub fn with_ndiv(self, ndiv: u8) -> Coeff {
        Coeff((self.0 & !0xFF00) | (u32::from(ndiv) << 8))
    }

    pub fn mhz(self) -> f64 {
        let divider = f64::from(self.mdiv().max(1)) * f64::from(self.pldiv().max(1));
        REF_MHZ * f64::from(self.ndiv()) / divider
    }
}
