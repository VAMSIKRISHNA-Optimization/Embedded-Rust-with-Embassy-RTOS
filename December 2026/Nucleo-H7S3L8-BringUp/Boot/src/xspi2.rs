/*  XSPI2 DRIVER (MACRONIX MX25UW25645G 32 MB OCTO-SPI NOR FLASH ON PORT N) --------------------------------------------------------------- */
use cortex_m::peripheral::SYST;
use stm32_metapac::{GPION, PWR, RCC, SYSCFG, XSPI2};
use stm32_metapac::gpio::vals as gpio_vals;
use stm32_metapac::xspi::vals as xspi_vals;

use crate::delay_ms;

// Expected JEDEC ID for Macronix MX25UW25645G (Manufacturer, Memory Type, Density = 256 Mbit / 32 MB)
pub const EXPECTED_JEDEC_ID: [u8; 3] = [0xC2, 0x81, 0x39];

// NUCLEO-H7S3L8 XSPI2 Pin Map on Port N (All Alternate Function 9)
// PN0: DQS0 | PN1: NCS1 | PN2..PN5: IO0..IO3 | PN6: CLK | PN8..PN11: IO4..IO7
const XSPI2_PINS: [usize; 11] = [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11];
const XSPI2_AF: u8 = 9;

// RM0477 Register Bit Masks (used directly to avoid stm32-metapac version naming differences)
const RCC_APB4ENR_SBSEN: u32         = 1 << 1;  // SBS (SYSCFG) peripheral clock enable
const RCC_AHB5ENR_XSPIMEN: u32       = 1 << 14; // XSPIM peripheral clock enable
const SBS_CCCSR_XSPI2_COMP_EN: u32   = 1 << 4;  // XSPI2 I/O compensation cell enable
const SBS_CCCSR_XSPI2_CODESEL: u32   = 1 << 5;  // 0 = cell code, 1 = SW code
const SBS_CCCSR_XSPI2_COMP_RDY: u32  = 1 << 10; // XSPI2 I/O compensation cell ready flag
const XSPI_CR_CSSEL: u32             = 1 << 24; // 0 = NCS1, 1 = NCS2
const XSPI_DCR1_DLYBYP: u32          = 1 << 3;  // 1 = Bypass Delay Block (DLYB)
const XSPI_CCR_IDTR: u32             = 1 << 3;  // 1 = Double Transfer Rate on Instruction phase

/// Initialize VDDXSPI2 power rail, CSI + SBS/SYSCFG compensation cell, Port N AF9 pins,
/// and XSPI2 peripheral at 9.375 MHz, then software-reset MX25UW25645G into 1-bit SPI mode.
pub fn init_xspi2(syst: &mut SYST)
{
    // 1. Enable SBS (SYSCFG) clock and VDDXSPI2 1.8 V I/O supply (off by default after POR)
    RCC.apb4enr().modify(|w| w.0 |= RCC_APB4ENR_SBSEN);
    let _ = RCC.apb4enr().read();

    PWR.csr2().modify(|w| w.set_en_xspim2(true));
    delay_ms(syst, 5); // Allow VDDXSPI2 I/O supply domain to stabilize

    // 2. Enable CSI oscillator (required by SBS I/O compensation cells per RM0477)
    RCC.cr().modify(|w| w.set_csion(true));
    while !RCC.cr().read().csirdy() {}

    // 3. Configure and enable XSPI2 I/O compensation cell (cell code mode)
    SYSCFG.cccsr().modify(|w|
    {
        w.0 &= !SBS_CCCSR_XSPI2_CODESEL; // Use hardware cell code
        w.0 |= SBS_CCCSR_XSPI2_COMP_EN;  // Enable XSPI2 compensation cell
    });

    // Wait up to 20 ms for compensation cell ready flag
    for _ in 0..20
    {
        if (SYSCFG.cccsr().read().0 & SBS_CCCSR_XSPI2_COMP_RDY) != 0
        {
            break;
        }
        delay_ms(syst, 1);
    }

    // 4. Enable peripheral clocks: GPION (AHB4), XSPIM + XSPI2 (AHB5)
    RCC.ahb4enr().modify(|w| w.set_gpionen(true));
    let _ = RCC.ahb4enr().read();

    RCC.ahb5enr().modify(|w|
    {
        w.0 |= RCC_AHB5ENR_XSPIMEN;
        w.set_xspi2en(true);
    });
    let _ = RCC.ahb5enr().read();

    // Note: RCC_CCIPR1.XSPI2SEL defaults to HCLK5 (300 MHz).
    // Note: XSPIM_CR defaults to non-multiplexed direct mode (Port 2 -> XSPI2).

    // 5. Configure Port N pins as AF9, Push-Pull, Very High Speed
    for &pin in &XSPI2_PINS
    {
        GPION.moder().modify(|w| w.set_moder(pin, gpio_vals::Moder::ALTERNATE));
        GPION.otyper().modify(|w| w.set_ot(pin, gpio_vals::Ot::PUSH_PULL));
        GPION.ospeedr().modify(|w| w.set_ospeedr(pin, gpio_vals::Ospeedr::VERY_HIGH_SPEED));
        GPION.pupdr().modify(|w|
        {
            // Keep NCS1 (PN1) pulled high when idle; floating on clock/data/DQS
            let pull = if pin == 1 { gpio_vals::Pupdr::PULL_UP } else { gpio_vals::Pupdr::FLOATING };
            w.set_pupdr(pin, pull);
        });

        if pin < 8
        {
            GPION.afr(0).modify(|w| w.set_afr(pin, XSPI2_AF));
        }
        else
        {
            GPION.afr(1).modify(|w| w.set_afr(pin - 8, XSPI2_AF));
        }
    }

    // 6. Disable XSPI2 before updating DCR1/DCR2
    while XSPI2.sr().read().busy() {}
    XSPI2.cr().modify(|w| w.set_en(false));
    while XSPI2.sr().read().busy() {}

    // 7. Device Configuration Register 1:
    //    - MTYP    = 0b001 (Macronix)
    //    - DEVSIZE = 24    (2^(24 + 1) = 32 MB = 256 Mbit)
    //    - CSHT    = 1     (2 clock cycles minimum Chip Select high time)
    //    - DLYBYP  = 1     (Bypass unconfigured Delay Block for 1-bit bring-up)
    XSPI2.dcr1().write(|w|
    {
        w.set_mtyp(xspi_vals::Mtyp::from_bits(0b001));
        w.set_devsize(24);
        w.set_csht(xspi_vals::Csht::from_bits(1));
        w.0 |= XSPI_DCR1_DLYBYP;
    });

    // 8. Device Configuration Register 2:
    //    - PRESCALER = 31 -> 300 MHz HCLK5 / (31 + 1) = 9.375 MHz ultra-safe bring-up clock
    XSPI2.dcr2().write(|w|
    {
        w.set_prescaler(31);
    });

    // 9. Select NCS1 (CSSEL = 0), FIFO threshold = 1 byte (FTHRES = 0), and enable XSPI2
    XSPI2.cr().modify(|w|
    {
        w.0 &= !XSPI_CR_CSSEL;
        w.set_fthres(xspi_vals::Fthres::from_bits(0));
        w.set_en(true);
    });

    // 10. Force MX25UW25645G back into default 1-bit SPI mode (recovers from 8-bit OPI
    //     if CubeIDE/EXTMEM or a prior run left the flash in Octal mode across ST-LINK reset)
    reset_flash_to_1bit(syst);
}

/// Send an instruction-only command (no address, no alternate bytes, no data phase)
fn send_cmd_only(imode: u8, isize: u8, idtr: bool, instruction: u32)
{
    while XSPI2.sr().read().busy() {}
    XSPI2.fcr().write(|w|
    {
        w.set_ctcf(true);
        w.set_ctef(true);
    });

    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b00)));
    XSPI2.tcr().write(|w| w.set_dcyc(0));
    XSPI2.ccr().write(|w|
    {
        w.set_imode(xspi_vals::CcrImode::from_bits(imode));
        w.set_isize(xspi_vals::CcrIsize::from_bits(isize));
        w.set_admode(xspi_vals::CcrAdmode::from_bits(0b000));
        w.set_abmode(xspi_vals::CcrAbmode::from_bits(0b000));
        w.set_dmode(xspi_vals::CcrDmode::from_bits(0b000));
        if idtr
        {
            w.0 |= XSPI_CCR_IDTR;
        }
    });

    // Triggers immediately since ADMODE = 0, ABMODE = 0, DMODE = 0
    XSPI2.ir().write(|w| w.set_instruction(instruction));

    while !XSPI2.sr().read().tcf() {}
    XSPI2.fcr().write(|w| w.set_ctcf(true));
    while XSPI2.sr().read().busy() {}
}

/// Software-reset Macronix MX25UW25645G from DTR OPI, STR OPI, or 1-bit SPI into 1-bit SPI
pub fn reset_flash_to_1bit(syst: &mut SYST)
{
    // 1. If flash is in 8-line DTR OPI mode: RSTEN (0x6699) -> RST (0x9966)
    send_cmd_only(0b100, 0b01, true, 0x6699);
    send_cmd_only(0b100, 0b01, true, 0x9966);
    delay_ms(syst, 1);

    // 2. If flash is in 8-line STR OPI mode: RSTEN (0x6699) -> RST (0x9966)
    send_cmd_only(0b100, 0b01, false, 0x6699);
    send_cmd_only(0b100, 0b01, false, 0x9966);
    delay_ms(syst, 1);

    // 3. If flash is already in 1-line SPI mode: RSTEN (0x66) -> RST (0x99)
    send_cmd_only(0b001, 0b00, false, 0x66);
    send_cmd_only(0b001, 0b00, false, 0x99);

    // Wait tREADY2 (worst-case recovery time = 35 ms if an erase was interrupted)
    delay_ms(syst, 50);
}

/// Issue 1-bit SPI RDID (0x9F) command and read 3-byte JEDEC ID
pub fn read_jedec_id() -> [u8; 3]
{
    // 1. Ensure peripheral is idle and clear stale status flags
    while XSPI2.sr().read().busy() {}
    XSPI2.fcr().write(|w|
    {
        w.set_ctcf(true);
        w.set_ctef(true);
    });

    // 2. Configure DLR, TCR, and CCR while FMODE = 0b00 (matches HAL_XSPI_Command)
    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b00)));
    XSPI2.dlr().write(|w| w.set_dl(3 - 1));
    XSPI2.tcr().write(|w| w.set_dcyc(0));
    XSPI2.ccr().write(|w|
    {
        w.set_imode(xspi_vals::CcrImode::from_bits(0b001));   // 1-line instruction
        w.set_isize(xspi_vals::CcrIsize::from_bits(0b00));    // 8-bit instruction
        w.set_admode(xspi_vals::CcrAdmode::from_bits(0b000)); // No address
        w.set_abmode(xspi_vals::CcrAbmode::from_bits(0b000)); // No alternate bytes
        w.set_dmode(xspi_vals::CcrDmode::from_bits(0b001));   // 1-line data
    });

    // 3. Switch to Indirect Read (FMODE = 0b01) and write IR to trigger the transaction
    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b01)));
    XSPI2.ir().write(|w| w.set_instruction(0x9F));

    // 4. Read 3 bytes using 8-bit volatile reads so the XSPI FIFO pops 1 byte per access
    let dr_byte_ptr = XSPI2.dr().as_ptr() as *const u8;
    let mut id = [0u8; 3];

    for byte in &mut id
    {
        loop
        {
            let sr = XSPI2.sr().read();
            if sr.ftf() || sr.tcf()
            {
                break;
            }
        }
        *byte = unsafe { core::ptr::read_volatile(dr_byte_ptr) };
    }

    // 5. Wait for Transfer Complete, clear flag, and wait for idle
    while !XSPI2.sr().read().tcf() {}
    XSPI2.fcr().write(|w| w.set_ctcf(true));
    while XSPI2.sr().read().busy() {}

    id
}