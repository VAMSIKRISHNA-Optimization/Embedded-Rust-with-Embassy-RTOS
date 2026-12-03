const APPLI_BASE_ADDR: u32 = 0x7000_0000;

unsafe fn jump_to_application(scb: &mut cortex_m::peripheral::SCB, syst: &mut cortex_m::peripheral::SYST) -> !
{
    let app_msp = core::ptr::read_volatile(APPLI_BASE_ADDR as *const u32);
    let app_reset = core::ptr::read_volatile((APPLI_BASE_ADDR + 4) as *const u32);

    // 1. Basic sanity check: reset vector must reside in XSPI2 range with Thumb bit set
    if (app_reset < APPLI_BASE_ADDR) || (app_reset >= APPLI_BASE_ADDR + 0x0200_0000) || ((app_reset & 1) == 0)
    {
        loop { cortex_m::asm::nop(); } // Trap safely instead of HardFaulting
    }

    // 2. Quiesce interrupts and SysTick used by Boot
    cortex_m::interrupt::disable();
    syst.disable_counter();
    syst.disable_interrupt();

    // 3. Relocate Vector Table to external flash
    scb.vtor.write(APPLI_BASE_ADDR);
    cortex_m::asm::dsb();
    cortex_m::asm::isb();

    // 4. Load Application MSP and branch to Application Reset_Handler
    unsafe { cortex_m::register::msp::write(app_msp); }
    let entry: extern "C" fn() -> ! = core::mem::transmute(app_reset);
    entry()
}
