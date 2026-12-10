/*  SYSTEM ATTRIBUTES --------------------------------------------------------------------------------------------------------------------- */
#![no_std]
#![no_main]

#![allow(non_camel_case_types)]
/*  --------------------------------------------------------------------------------------------------------------------------------------- */

/*  MODULES ------------------------------------------------------------------------------------------------------------------------------- */
mod hw_init;    // Hardware initialization routines (clocks, power, GPIO, SysTick)
mod xspi2;      // XSPI2 peripheral initialization routines (Port N AF9 pins, VDDXSPI2 power isolation)
mod MPU;        // Configure MPU Region 0 for 32 MB XSPI2 Flash at 0x7000_0000
mod jump_appli; // Jump to Application in external flash (VDDXSPI2 must be enabled first)
mod uart3;      // UART3 peripheral initialization routines (PD8 TX only, no RX)
/*  --------------------------------------------------------------------------------------------------------------------------------------- */


/*  IMPORTS ------------------------------------------------------------------------------------------------------------------------------- */
    // 1. Core & Panic Handler Imports
    use panic_halt as _;

    // 2. Cortex-M Core Imports
    use cortex_m::asm;
    use cortex_m_rt::entry;

    // 3. STM32H7S3L8 Peripheral Access Crate (PAC) Imports
    use stm32_metapac::GPIOD;
    
    // 4. Local Module Imports
    use crate::hw_init::{init_power_and_vos0, init_clocks_600mhz, init_systick, init_leds, delay_ms};

    // 5. UART3 Imports
    use core::fmt::Write;
/*  --------------------------------------------------------------------------------------------------------------------------------------- */


/*  CONSTANTS & CLOCK PARAMETERS ---------------------------------------------------------------------------------------------------------- */
    // Nucleo-H7S3L8 User LED Pin Indices on Port D
    const LD1_GREEN_PIN         : usize = 10; // PD10
    const LD2_YELLOW_PIN        : usize = 13; // PD13
    // const LD3_RED_PIN           : usize = 15; // PD15
/*  --------------------------------------------------------------------------------------------------------------------------------------- */

 
/*  CORTEX-M ENTRY POINT ------------------------------------------------------------------------------------------------------------------ */
#[entry]
fn main() -> !
{
    // 0. Take ownership of Cortex-M7 core peripherals (SCB, SYST, etc.)
    let mut cp = cortex_m::Peripherals::take().unwrap();

    // Optional 1-second startup escape hatch on default 64 MHz HSI
    asm::delay(64_000_000);

    // 1. Enable Cortex-M7 Instruction Cache (invalidates cache + executes DSB/ISB internally)
    cp.SCB.enable_icache();

    // 2. Initialize Internal LDO Power & VOS High Core Voltage
    init_power_and_vos0();

    // 3. Lock 24 MHz HSE + PLL1 to 600 MHz
    init_clocks_600mhz();

    // 4. UATR3 Initialization (PD8 TX only, no RX)
    uart3::init_uart3();
    let mut log = uart3::Uart3;

    // 4. Configure SysTick for exact 1 ms hardware ticks (must run AFTER 600 MHz clock switch)
    init_systick(&mut cp.SYST);

    // 5. Initialize On-Board User LEDs (PD10 & PD13)
    init_leds();

    // 6. Initialize XSPI2 and Verify Macronix MX25UW25645G JEDEC ID [0xC2, 0x81, 0x39]
        // Stage 1: Bring up XSPI2 and verify 1-bit JEDEC ID
        xspi2::init_xspi2(&mut cp.SYST);
        let jedec_id = core::hint::black_box(xspi2::read_jedec_id());
        let stage1_ok = jedec_id == xspi2::EXPECTED_JEDEC_ID;
        let _ = writeln!(log, "Stage 1 JEDEC: {:02X?}", jedec_id);
        crate::uart3::flush();

        // Stage 2: Switch to 8-bit Octal DTR at 75 MHz and verify Octal DTR JEDEC ID
        xspi2::enable_octal_dtr_mode(&mut cp.SYST);
        let octal_id = core::hint::black_box(xspi2::read_jedec_id_octal_dtr());
        let xspi_ok = stage1_ok && (octal_id == xspi2::EXPECTED_OCTAL_DTR_JEDEC_ID);
        let _ = writeln!(log, "Stage 2 DTR  : {:02X?}", octal_id);
        crate::uart3::flush();
        
        // Stage 3: Enter Memory-Mapped Mode, configure MPU, and jump once (BEFORE loop)
        if xspi_ok
        {
            xspi2::enable_memory_mapped_mode();
            MPU::configure_mpu_for_xspi2(&mut cp.MPU);

            let first_word: u32 = core::hint::black_box(unsafe {
                core::ptr::read_volatile(xspi2::XSPI2_MEM_BASE as *const u32)
            });
            let _ = first_word;

            // Only returns if external flash is empty/invalid
            jump_appli::try_jump_to_app(&mut cp.SYST, &mut cp.SCB, &mut cp.CPUID, &mut log);
        }

    // 7. Diagnostic Blink Loop (reached only if XSPI failed or no valid app is at 0x7000_0000)
    loop
    {
        if xspi_ok
        {
            GPIOD.bsrr().write(|w| {
                w.set_bs(LD1_GREEN_PIN, true);
                w.set_br(LD2_YELLOW_PIN, true);
            });
            delay_ms(&mut cp.SYST, 500);
            GPIOD.bsrr().write(|w| {
                w.set_br(LD1_GREEN_PIN, true);
            });
            delay_ms(&mut cp.SYST, 500);
        }
        else
        {
            GPIOD.bsrr().write(|w| {
                w.set_bs(LD2_YELLOW_PIN, true);
                w.set_br(LD1_GREEN_PIN, true);
            });
            delay_ms(&mut cp.SYST, 100);
            GPIOD.bsrr().write(|w| {
                w.set_br(LD2_YELLOW_PIN, true);
            });
            delay_ms(&mut cp.SYST, 100);
        }
    }
}
/*  --------------------------------------------------------------------------------------------------------------------------------------- */



