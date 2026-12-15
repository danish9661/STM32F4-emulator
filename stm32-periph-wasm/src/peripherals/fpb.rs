use crate::system::System;
use super::Peripheral;

/// Flash Patch and Breakpoint unit (CoreSight FPB, ARMv7-M ARM):
/// 6 code comparators on this core class. FP_CTRL at +0x00 (KEY in
/// bits[15:8] must be written 0xA5 for the ENABLE bit to take effect;
/// NUM_COMP0/NUM_CODE1 read back 6), FP_REMAP at +0x04 (stored only —
/// instruction remapping is out of scope), FP_COMP0..5 at +0x08..+0x1C
/// (bit 0 = ENABLE, bits[31:2] = breakpoint word address).
///
/// Enabled comparators feed the shared debug-fabric breakpoint list
/// (word-granular match, like the silicon COMP[29:2] compare), so a
/// guest-programmed FPB breakpoint halts the core exactly like a host
/// breakpoint. ETM/TPIU neighbors stay unmapped-benign: no trace
/// fabric exists here to program (documented in FEATURES.md).
pub struct Fpb {
    enable: bool,
    remap: u32,
    comps: [u32; 6],
}

pub const NUM_COMP: u32 = 6;

impl Fpb {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "FPB" {
            // Fresh instance = fresh comparators: drop any FPB-synced
            // breakpoints a previous instance programmed (host ones
            // survive — a debugger session outlives a target reset).
            crate::debug_fabric::clear_fpb_breakpoints();
            Some(Box::new(Self {
                enable: false,
                remap: 0,
                comps: [0; 6],
            }))
        } else {
            None
        }
    }

    fn sync(&self) {
        for (n, c) in self.comps.iter().enumerate() {
            if self.enable && c & 1 != 0 {
                crate::debug_fabric::set_fpb_breakpoint(n as u32, Some(c & !3));
            } else {
                crate::debug_fabric::set_fpb_breakpoint(n as u32, None);
            }
        }
    }
}

impl Peripheral for Fpb {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            // NUM_LIT2[15:12]=0 | NUM_CODE1[11:8]=6 | NUM_COMP0[7:4]=6
            0x00 => 0x660 | (self.enable as u32),
            0x04 => self.remap,
            0x08..=0x1C if (offset - 8) % 4 == 0 => {
                self.comps[((offset - 8) / 4) as usize]
            }
            _ => 0,
        }
    }

    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                // KEY[15:8] must be 0xA5 or the write is ignored
                // (silicon rule — a stray ENABLE write cannot arm).
                if (value >> 8) & 0xFF == 0xA5 {
                    self.enable = value & 1 != 0;
                    self.sync();
                }
            }
            0x04 => self.remap = value,
            0x08..=0x1C if (offset - 8) % 4 == 0 => {
                self.comps[((offset - 8) / 4) as usize] = value;
                self.sync();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peripherals::Peripheral;

    // FPB programming storage + KEY gate + fabric sync: only an
    // enabled comparator under a keyed FP_CTRL arms a breakpoint.
    #[test]
    fn fpb_key_gate_and_sync() {
        let _g = crate::debug_fabric::fab_lock();
        crate::debug_fabric::reset_all();
        let sys = crate::system::test_dummy_system();
        let mut boxed = Fpb::new("FPB").unwrap();
        let f = boxed.as_any_mut().downcast_mut::<Fpb>().unwrap();
        assert_eq!(f.read(&sys, 0x00), 0x660, "reset FP_CTRL: 6 comps, disabled");
        // COMP0 programmed but FP_CTRL never keyed: no arm.
        f.write(&sys, 0x08, 0x0800_0105);
        assert!(!crate::debug_fabric::armed(), "unkeyed COMP does not arm");
        // ENABLE write without the KEY nibble: still disarmed.
        f.write(&sys, 0x00, 0x0001);
        assert_eq!(f.read(&sys, 0x00) & 1, 0, "ENABLE needs KEY=0xA5");
        // Keyed enable: COMP0 arms (word match covers both halfwords).
        f.write(&sys, 0x00, 0xA501);
        assert_eq!(f.read(&sys, 0x00), 0x661, "FP_CTRL enabled readback");
        assert_eq!(f.read(&sys, 0x08), 0x0800_0105, "COMP0 storage round-trips");
        let (hit_lo, hit_hi) = {
            let a = crate::debug_fabric::check_breakpoint(0x0800_0104);
            crate::debug_fabric::resume_at(0x0800_0104);
            let _ = crate::debug_fabric::check_breakpoint(0x0800_0104); // step-over
            let b = crate::debug_fabric::check_breakpoint(0x0800_0106);
            (a, b)
        };
        let trips = crate::debug_fabric::take_trips();
        // Disable via keyed write clears the arm.
        f.write(&sys, 0x00, 0xA500);
        let armed_after = crate::debug_fabric::armed();
        crate::debug_fabric::reset_all();
        assert!(hit_lo, "FPB word base halfword trips");
        assert!(hit_hi, "FPB word second halfword trips");
        assert_eq!(trips[0], crate::debug_fabric::TRIP_BP_FPB, "FPB trip code");
        assert!(!armed_after, "keyed disable disarms");
    }
}
