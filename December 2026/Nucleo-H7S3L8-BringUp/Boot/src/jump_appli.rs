const APPLI_BASE_ADDR: u32 = 0x7000_0000;
use crate::xspi2;
use cortex_m::peripheral::SYST;
use core::fmt::Write;


/// Validate vector table at 0x7000_0000 and jump to the external application.
/// Returns `false` if external flash does not contain a valid ARM Cortex-M application.
#[inline(never)]
pub fn try_jump_to_app
(
    syst: &mut SYST,
    scb: &mut cortex_m::peripheral::SCB,
    cpuid: &mut cortex_m::peripheral::CPUID,
    log: &mut impl Write
) -> bool
{
    let app_base = xspi2::XSPI2_MEM_BASE;

    // Read the first two 32-bit words from external flash directly over Memory-Mapped XSPI2
    let app_msp   = core::hint::black_box(unsafe { core::ptr::read_volatile(app_base as *const u32) });
    let app_reset = core::hint::black_box(unsafe { core::ptr::read_volatile((app_base + 4) as *const u32) });
    // cortex_m::asm::bkpt();
    
    let _ = writeln!(log, "App MSP      : 0x{:08X}", app_msp);
    crate::uart3::flush();
    let _ = writeln!(log, "App Reset    : 0x{:08X}", app_reset);
    crate::uart3::flush();


    // Sanity-check vector table so blank/erased flash (0xFFFF_FFFF) won't cause a HardFault:
    //   - Initial SP must point inside STM32H7S3 SRAM (DTCM 0x200x_xxxx or AXI SRAM 0x240x_xxxx)
    //   - Reset handler must live inside 32 MB XSPI2 flash and have Thumb bit 0 set
    let msp_valid   = (app_msp & 0xF000_0000) == 0x2000_0000;
    let reset_valid = (app_reset >= app_base)
        && (app_reset < (app_base + 0x0200_0000))
        && ((app_reset & 1) == 1);

    if !msp_valid || !reset_valid
    {
        return false;
    }

// 1. Cleanly stop bootloader SysTick so no stale tick fires during handoff
    cortex_m::interrupt::disable();
    syst.disable_counter();
    syst.disable_interrupt();
    syst.clear_current();
    cortex_m::peripheral::SCB::clear_pendst();

    // 2. Enable L1 Instruction & Data caches for full-speed XIP execution
    scb.enable_icache();
    scb.enable_dcache(cpuid);

    // 3. Relocate Vector Table, restore PRIMASK = 0 (reset state), and jump
    unsafe
    {
        scb.vtor.write(app_base);
        cortex_m::asm::dsb();
        cortex_m::asm::isb();

        // Restore default Cortex-M reset state (interrupts unmasked) for the app
        cortex_m::interrupt::enable();

        // Loads MSP from [app_base] and branches to Reset Handler at [app_base + 4]
        cortex_m::asm::bootload(app_base as *const u32);
    }
}


#[allow(dead_code)]
pub unsafe fn jump_to_application(scb: &mut cortex_m::peripheral::SCB, syst: &mut cortex_m::peripheral::SYST) -> !
{
    // Read the application's initial stack pointer and reset handler from its vector table
    let app_msp   = unsafe { core::ptr::read_volatile(APPLI_BASE_ADDR as *const u32) };
    let app_reset = unsafe { core::ptr::read_volatile((APPLI_BASE_ADDR + 4) as *const u32) };

    // Disable interrupts and stop SysTick before handover
    cortex_m::interrupt::disable();
    syst.disable_counter();
    syst.disable_interrupt();
    syst.clear_current();

    // Relocate VTOR to the application vector table and jump atomically
    // Note: bootstrap() expects the *values* loaded from the vector table, cast to pointers
    unsafe
    {
        scb.vtor.write(APPLI_BASE_ADDR);
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        cortex_m::asm::bootstrap(app_msp as *const u32, app_reset as *const u32);
    }
}
