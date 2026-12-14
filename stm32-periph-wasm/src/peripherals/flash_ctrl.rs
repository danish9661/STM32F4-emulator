use crate::system::System;
use super::Peripheral;

/// STM32WB0 FLASH_CTRL (stm32wb05/09.svd FLASH_CTRL @0x40001000):
/// COMMAND@0x00 / CONFIG@0x04 / IRQSTAT@0x08 / IRQMASK@0x0C /
/// IRQRAW@0x10 / SIZE@0x14 / ADDRESS@0x18 / LFSRVAL@0x24 /
/// PAGEPROT0@0x34 / PAGEPROT1@0x38 / DATA0..3@0x40.
///
/// Modeled as verbatim stores (CONFIG is load-bearing: HAL_RCC_
/// ClockConfig RMWs the wait-state bits [5:4] via
/// __HAL_FLASH_SET_WAIT_STATES and reads them back to confirm —
/// against a benign hole the check fails and ClockConfig returns
/// error). Flash programming through COMMAND/DATA is NOT executed
/// (stored only; the guest flash window keeps its own protection
/// semantics in cpu/mem.rs). IRQSTAT reads 0 (no flash-operation
/// completion events modeled); SIZE reads its store (default 0 —
/// HAL_FLASH_GetFlashSize readers see 0, documented residual).
pub struct FlashCtrl {
    store: [u32; 20],
}

impl Default for FlashCtrl {
    fn default() -> Self { Self { store: [0; 20] } }
}

impl FlashCtrl {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "FLASH_CTRL" { Some(Box::new(Self::default())) } else { None }
    }
}

impl Peripheral for FlashCtrl {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        match offset {
            0x08 | 0x10 => 0, // IRQSTAT / IRQRAW: no events modeled
            0x00 | 0x04 | 0x0C | 0x14 | 0x18 | 0x24 | 0x34 | 0x38 | 0x40..=0x4C => {
                self.store[(offset / 4) as usize]
            }
            _ => 0,
        }
    }
    fn write(&mut self, _sys: &System, offset: u32, value: u32) {
        match offset {
            0x04 | 0x0C | 0x14 | 0x18 | 0x24 | 0x34 | 0x38 | 0x40..=0x4C => {
                self.store[(offset / 4) as usize] = value;
            }
            _ => {} // COMMAND executes nothing here; IRQSTAT is w1c-status
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // WB0 FLASH_CTRL: CONFIG wait-state RMW round-trips (the
    // HAL_RCC_ClockConfig confirm read), COMMAND stores nothing,
    // status reads 0.
    #[test]
    fn flash_ctrl_config_roundtrip() {
        let sys = crate::system::test_dummy_system();
        let mut boxed = FlashCtrl::new("FLASH_CTRL").unwrap();
        let p = boxed.as_any_mut().downcast_mut::<FlashCtrl>().unwrap();
        let v = (p.read(&sys, 0x04) & !0x30) | 0x10;
        p.write(&sys, 0x04, v);
        assert_eq!(p.read(&sys, 0x04) & 0x30, 0x10, "CONFIG wait-state bits round-trip");
        p.write(&sys, 0x00, 0xDEAD);
        assert_eq!(p.read(&sys, 0x00), 0, "COMMAND reads back 0 (not executed)");
        assert_eq!(p.read(&sys, 0x08), 0, "IRQSTAT reads 0");
        assert!(FlashCtrl::new("FLASH").is_none(), "only FLASH_CTRL claims");
    }
}
