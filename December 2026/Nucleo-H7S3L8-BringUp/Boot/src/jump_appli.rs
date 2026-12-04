const APPLI_BASE_ADDR: u32 = 0x7000_0000;

#[allow(dead_code)]
pub unsafe fn jump_to_application(scb: &mut cortex_m::peripheral::SCB, syst: &mut cortex_m::peripheral::SYST) -> !
{
    // Read the application's initial stack pointer and reset handler from its vector table
    let app_msp = unsafe { core::ptr::read_volatile(APPLI_BASE_ADDR as *const u32) };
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
