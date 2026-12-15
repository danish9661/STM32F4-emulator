use crate::system::System;
use super::Peripheral;
use std::collections::HashMap;

// DSI host (DSI/DSIHOST @0x40016C00, IRQ98) and MDIOS
// (@0x40017800, IRQ109) register-store skeletons. Present in the
// F767/F769 SVDs (F469 spells DSIHOST) but previously benign-0
// unclaimed; silicon guests probing them read resets that don't
// exist to the model. The skeleton law (GPDMA-skeleton pattern):
// claim the SVD window, seed SVD reset values, store writes
// verbatim — NO datapath (no DSI link layer, no MDIOS mailbox
// transfer semantics). Readback fidelity is the value; anything
// firmware does with the link itself is unmodelled.
//
// Reset census (stm32f767.svd register list): DSI_VR@0x00 =
// 0x3133302A (version, read-only), DSI_WPCR4@0x424 = 0x3133302A,
// every other listed DSI register 0; every listed MDIOS register 0.
pub struct DsiHost {
    store: HashMap<u32, u32>,
}

impl DsiHost {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "DSI" || name == "DSIHOST" {
            let mut store = HashMap::new();
            store.insert(0x00, 0x3133_302Au32); // DSI_VR
            store.insert(0x424, 0x3133_302Au32); // DSI_WPCR4
            Some(Box::new(Self { store }))
        } else { None }
    }
}

impl Peripheral for DsiHost {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        self.store.get(&(offset & !3)).copied().unwrap_or(0)
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        let off = offset & !3;
        if off == 0x00 { return; } // DSI_VR is read-only version
        self.store.insert(off, value);
    }
}

/// MDIOS (media independent interface) skeleton: same verbatim
/// store law, all SVD resets 0 (stm32f767.svd census).
pub struct Mdios {
    store: HashMap<u32, u32>,
}

impl Mdios {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "MDIOS" {
            Some(Box::new(Self { store: HashMap::new() }))
        } else { None }
    }
}

impl Peripheral for Mdios {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        self.store.get(&(offset & !3)).copied().unwrap_or(0)
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        self.store.insert(offset & !3, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsi_mdios_skeleton_resets_and_stores() {
        let sys = crate::system::test_dummy_system();
        let mut d = DsiHost::new("DSI").unwrap();
        assert!(DsiHost::new("DSIHOST").is_some());
        assert!(DsiHost::new("MDIOS").is_none());
        let d = d.as_any_mut().downcast_mut::<DsiHost>().unwrap();
        assert_eq!(d.read(&sys, 0x00), 0x3133_302A, "DSI_VR SVD reset");
        assert_eq!(d.read(&sys, 0x424), 0x3133_302A, "DSI_WPCR4 SVD reset");
        assert_eq!(d.read(&sys, 0x04), 0, "DSI_CR reset 0");
        d.write(&sys, 0x00, 0xFFFF_FFFF);
        assert_eq!(d.read(&sys, 0x00), 0x3133_302A, "DSI_VR write ignored");
        d.write(&sys, 0x04, 0x1234);
        assert_eq!(d.read(&sys, 0x04), 0x1234, "DSI_CR store roundtrip");

        let mut m = Mdios::new("MDIOS").unwrap();
        assert!(Mdios::new("DSI").is_none());
        let m = m.as_any_mut().downcast_mut::<Mdios>().unwrap();
        assert_eq!(m.read(&sys, 0x00), 0, "MDIOS_CR reset 0");
        m.write(&sys, 0x00, 0xABCD);
        assert_eq!(m.read(&sys, 0x00), 0xABCD, "MDIOS_CR store roundtrip");
    }
}
