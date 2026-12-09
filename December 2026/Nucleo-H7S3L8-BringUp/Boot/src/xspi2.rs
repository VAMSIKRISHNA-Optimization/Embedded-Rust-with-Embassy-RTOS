/*  XSPI2 DRIVER (MACRONIX MX25UW25645G 32 MB OCTO-SPI NOR FLASH ON PORT N) --------------------------------------------------------------- */
use cortex_m::peripheral::SYST;
use stm32_metapac::{GPION, PWR, RCC, SYSCFG, XSPI2};
use stm32_metapac::gpio::vals as gpio_vals;
use stm32_metapac::xspi::vals as xspi_vals;

use crate::delay_ms;

/// External XSPI2 flash base address in STM32H7S3 memory map (32 MB: 0x7000_0000 .. 0x71FF_FFFF)
pub const XSPI2_MEM_BASE: u32 = 0x7000_0000;

// Expected 1-bit SPI JEDEC ID for Macronix MX25UW25645G (Manufacturer, Memory Type, Density = 32 MB)
pub const EXPECTED_JEDEC_ID: [u8; 3] = [0xC2, 0x81, 0x39];

// Expected 8-bit Octal DTR JEDEC ID (each byte is output on both rising and falling clock edges)
pub const EXPECTED_OCTAL_DTR_JEDEC_ID: [u8; 6] = [0xC2, 0xC2, 0x81, 0x81, 0x39, 0x39];

// Dummy cycles used for Octal DTR memory reads (CR2[0x300] = 0x00 -> 20 dummy cycles, supports up to 200 MHz)
pub const OCTAL_DTR_DUMMY_CYCLES: u8 = 20;

// NUCLEO-H7S3L8 XSPI2 Pin Map on Port N (All Alternate Function 9)
// PN0: DQS0 | PN1: NCS1 | PN2..PN5: IO0..IO3 | PN6: CLK | PN8..PN11: IO4..IO7
const XSPI2_PINS: [usize; 11] = [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11];
const XSPI2_AF: u8 = 9;

// RM0477 Register Bit Masks
const RCC_APB4ENR_SBSEN: u32         = 1 << 1;  // SBS (SYSCFG) peripheral clock enable
const RCC_AHB5ENR_XSPIMEN: u32       = 1 << 14; // XSPIM peripheral clock enable
const SBS_CCCSR_XSPI2_COMP_EN: u32   = 1 << 4;  // XSPI2 I/O compensation cell enable
const SBS_CCCSR_XSPI2_CODESEL: u32   = 1 << 5;  // 0 = cell code, 1 = SW code
const SBS_CCCSR_XSPI2_COMP_RDY: u32  = 1 << 10; // XSPI2 I/O compensation cell ready flag
const SBS_PMCR_XSPI2_HSLV: u32       = 1 << 9;  // 1.8 V High-Speed Low-Voltage I/O optimization for XSPI2
const XSPI_CR_CSSEL: u32             = 1 << 24; // 0 = NCS1, 1 = NCS2
const XSPI_DCR1_DLYBYP: u32          = 1 << 3;  // 1 = Bypass Delay Block (DLYB)
const XSPI_TCR_DHQC: u32             = 1 << 28; // 1 = Delay Hold Quarter Cycle (required for DTR)
const XSPI_CCR_IDTR: u32             = 1 << 3;  // 1 = DTR on Instruction phase
const XSPI_CCR_ADDTR: u32            = 1 << 11; // 1 = DTR on Address phase
const XSPI_CCR_DDTR: u32             = 1 << 27; // 1 = DTR on Data phase
const XSPI_CCR_DQSE: u32             = 1 << 29; // 1 = Enable DQS data strobe from flash

/// Stage 1: Initialize VDDXSPI2 power rail, CSI + compensation cell, Port N AF9 pins,
/// and XSPI2 peripheral at 9.375 MHz, then software-reset MX25UW25645G into 1-bit SPI mode.
pub fn init_xspi2(syst: &mut SYST)
{
    // 1. Enable SBS (SYSCFG) clock and VDDXSPI2 1.8 V I/O supply (off by default after POR)
    RCC.apb4enr().modify(|w| w.0 |= RCC_APB4ENR_SBSEN);
    let _ = RCC.apb4enr().read();

    PWR.csr2().modify(|w| w.set_en_xspim2(true));
    delay_ms(syst, 5);

    // 2. Enable CSI oscillator (required by SBS I/O compensation cells per RM0477)
    RCC.cr().modify(|w| w.set_csion(true));
    while !RCC.cr().read().csirdy() {}

    // 3. Configure and enable XSPI2 I/O compensation cell
    SYSCFG.cccsr().modify(|w|
    {
        w.0 &= !SBS_CCCSR_XSPI2_CODESEL;
        w.0 |= SBS_CCCSR_XSPI2_COMP_EN;
    });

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

    // 5. Configure Port N pins as AF9, Push-Pull, Very High Speed
    for &pin in &XSPI2_PINS
    {
        GPION.moder().modify(|w| w.set_moder(pin, gpio_vals::Moder::ALTERNATE));
        GPION.otyper().modify(|w| w.set_ot(pin, gpio_vals::Ot::PUSH_PULL));
        GPION.ospeedr().modify(|w| w.set_ospeedr(pin, gpio_vals::Ospeedr::VERY_HIGH_SPEED));
        GPION.pupdr().modify(|w|
        {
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

    // 7. DCR1: Macronix (0b001), 32 MB (24), CSHT = 2 cycles (1), bypass Delay Block (DQS used in DTR)
    XSPI2.dcr1().write(|w|
    {
        w.set_mtyp(xspi_vals::Mtyp::from_bits(0b001));
        w.set_devsize(24);
        w.set_csht(xspi_vals::Csht::from_bits(1));
        w.0 |= XSPI_DCR1_DLYBYP;
    });

    // 8. DCR2: PRESCALER = 31 -> 300 MHz / 32 = 9.375 MHz safe bring-up clock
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

    // 10. Force MX25UW25645G back into default 1-bit SPI mode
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

    XSPI2.ir().write(|w| w.set_instruction(instruction));

    while !XSPI2.sr().read().tcf() {}
    XSPI2.fcr().write(|w| w.set_ctcf(true));
    while XSPI2.sr().read().busy() {}
}

/// Software-reset Macronix MX25UW25645G from DTR OPI, STR OPI, or 1-bit SPI into 1-bit SPI
pub fn reset_flash_to_1bit(syst: &mut SYST)
{
    // 1. 8-line DTR OPI: RSTEN (0x6699) -> RST (0x9966)
    send_cmd_only(0b100, 0b01, true, 0x6699);
    send_cmd_only(0b100, 0b01, true, 0x9966);
    delay_ms(syst, 1);

    // 2. 8-line STR OPI: RSTEN (0x6699) -> RST (0x9966)
    send_cmd_only(0b100, 0b01, false, 0x6699);
    send_cmd_only(0b100, 0b01, false, 0x9966);
    delay_ms(syst, 1);

    // 3. 1-line SPI: RSTEN (0x66) -> RST (0x99)
    send_cmd_only(0b001, 0b00, false, 0x66);
    send_cmd_only(0b001, 0b00, false, 0x99);

    delay_ms(syst, 50);
}

/// Issue 1-bit SPI RDID (0x9F) command and read 3-byte JEDEC ID
pub fn read_jedec_id() -> [u8; 3]
{
    while XSPI2.sr().read().busy() {}
    XSPI2.fcr().write(|w|
    {
        w.set_ctcf(true);
        w.set_ctef(true);
    });

    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b00)));
    XSPI2.dlr().write(|w| w.set_dl(3 - 1));
    XSPI2.tcr().write(|w| w.set_dcyc(0));
    XSPI2.ccr().write(|w|
    {
        w.set_imode(xspi_vals::CcrImode::from_bits(0b001));
        w.set_isize(xspi_vals::CcrIsize::from_bits(0b00));
        w.set_admode(xspi_vals::CcrAdmode::from_bits(0b000));
        w.set_abmode(xspi_vals::CcrAbmode::from_bits(0b000));
        w.set_dmode(xspi_vals::CcrDmode::from_bits(0b001));
    });

    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b01)));
    XSPI2.ir().write(|w| w.set_instruction(0x9F));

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

    while !XSPI2.sr().read().tcf() {}
    XSPI2.fcr().write(|w| w.set_ctcf(true));
    while XSPI2.sr().read().busy() {}

    id
}

/// Helper (called in 1-bit SPI mode): Write 1 byte to Macronix Configuration Register 2 (WRCR2 = 0x72)
fn write_flash_cr2_1bit(addr: u32, value: u8)
{
    // 1. Send Write Enable (WREN = 0x06) in 1-bit SPI mode
    send_cmd_only(0b001, 0b00, false, 0x06);

    // 2. Configure Indirect Write (FMODE = 0b00) for 1 byte at 32-bit address
    while XSPI2.sr().read().busy() {}
    XSPI2.fcr().write(|w|
    {
        w.set_ctcf(true);
        w.set_ctef(true);
    });

    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b00)));
    XSPI2.dlr().write(|w| w.set_dl(1 - 1));
    XSPI2.tcr().write(|w| w.set_dcyc(0));
    XSPI2.ccr().write(|w|
    {
        w.set_imode(xspi_vals::CcrImode::from_bits(0b001));   // 1-line instruction
        w.set_isize(xspi_vals::CcrIsize::from_bits(0b00));    // 8-bit instruction
        w.set_admode(xspi_vals::CcrAdmode::from_bits(0b001)); // 1-line address
        w.set_adsize(xspi_vals::CcrAdsize::from_bits(0b11));  // 32-bit address (required by WRCR2)
        w.set_abmode(xspi_vals::CcrAbmode::from_bits(0b000)); // No alternate bytes
        w.set_dmode(xspi_vals::CcrDmode::from_bits(0b001));   // 1-line data
    });

    // 3. Write IR (0x72) then AR (addr); writing the 1 data byte into DR triggers the transfer
    XSPI2.ir().write(|w| w.set_instruction(0x72));
    XSPI2.ar().write(|w| w.set_address(addr));

    while !XSPI2.sr().read().ftf() {}
    let dr_byte_ptr = XSPI2.dr().as_ptr() as *mut u8;
    unsafe { core::ptr::write_volatile(dr_byte_ptr, value) };

    while !XSPI2.sr().read().tcf() {}
    XSPI2.fcr().write(|w| w.set_ctcf(true));
    while XSPI2.sr().read().busy() {}
}

/// Stage 2: Switch Macronix MX25UW25645G into 8-bit Octal DTR mode, enable 1.8 V HSLV I/O
/// optimization, and raise XSPI2 clock from 9.375 MHz to 75 MHz (150 MB/s DTR).
pub fn enable_octal_dtr_mode(syst: &mut SYST)
{
    // 1. Set CR2[0x0000_0300] = 0x00 -> 20 dummy cycles (supports up to 200 MHz)
    write_flash_cr2_1bit(0x0000_0300, 0x00);
    delay_ms(syst, 1);

    // 2. Set CR2[0x0000_0000] = 0x02 -> Enable 8-bit Octal DTR (DTR OPI) on the flash chip
    write_flash_cr2_1bit(0x0000_0000, 0x02);
    delay_ms(syst, 1);

    // 3. Enable 1.8 V High-Speed Low-Voltage I/O optimization for XSPI2 (required above 50 MHz)
    SYSCFG.pmcr().modify(|w| w.0 |= SBS_PMCR_XSPI2_HSLV);

    // 4. Briefly disable XSPI2 to raise clock prescaler to 75 MHz (300 MHz / (3 + 1))
    while XSPI2.sr().read().busy() {}
    XSPI2.cr().modify(|w| w.set_en(false));
    while XSPI2.sr().read().busy() {}

    XSPI2.dcr2().write(|w|
    {
        w.set_prescaler(3);
    });

    XSPI2.cr().modify(|w| w.set_en(true));
}

/// Verify Stage 2: Read 6-byte JEDEC ID in 8-bit Octal DTR mode (RDID = 0x9F60, 4-byte addr, 4 dummy cycles)
pub fn read_jedec_id_octal_dtr() -> [u8; 6]
{
    while XSPI2.sr().read().busy() {}
    XSPI2.fcr().write(|w|
    {
        w.set_ctcf(true);
        w.set_ctef(true);
    });

    // Configure DLR, TCR, and CCR while FMODE = 0b00
    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b00)));
    XSPI2.dlr().write(|w| w.set_dl(6 - 1));
    XSPI2.tcr().write(|w|
    {
        w.set_dcyc(4);             // Macronix OPI RDID (0x9F60) uses 4 dummy cycles
        w.0 |= XSPI_TCR_DHQC;      // 1/4-cycle output hold shift for DTR timing margin
    });
    XSPI2.ccr().write(|w|
    {
        w.set_imode(xspi_vals::CcrImode::from_bits(0b100));   // 8-line instruction
        w.set_isize(xspi_vals::CcrIsize::from_bits(0b01));    // 16-bit instruction (0x9F60)
        w.set_admode(xspi_vals::CcrAdmode::from_bits(0b100)); // 8-line address
        w.set_adsize(xspi_vals::CcrAdsize::from_bits(0b11));  // 32-bit address (0x0000_0000)
        w.set_abmode(xspi_vals::CcrAbmode::from_bits(0b000)); // No alternate bytes
        w.set_dmode(xspi_vals::CcrDmode::from_bits(0b100));   // 8-line data
        w.0 |= XSPI_CCR_IDTR | XSPI_CCR_ADDTR | XSPI_CCR_DDTR | XSPI_CCR_DQSE;
    });

    // Switch to Indirect Read (0b01); writing AR triggers the transaction since ADMODE != 0
    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b01)));
    XSPI2.ir().write(|w| w.set_instruction(0x9F60));
    XSPI2.ar().write(|w| w.set_address(0x0000_0000));

    let dr_byte_ptr = XSPI2.dr().as_ptr() as *const u8;
    let mut id = [0u8; 6];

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

    while !XSPI2.sr().read().tcf() {}
    XSPI2.fcr().write(|w| w.set_ctcf(true));
    while XSPI2.sr().read().busy() {}

    id
}


/// Stage 3: Switch XSPI2 into Memory-Mapped Mode (XIP) using Macronix 8DTRD (0xEE11).
/// After this call, reading 0x7000_0000..0x71FF_FFFF transparently fetches from external flash.
pub fn enable_memory_mapped_mode()
{
    while XSPI2.sr().read().busy() {}
    XSPI2.fcr().write(|w|
    {
        w.set_ctcf(true);
        w.set_ctef(true);
    });

    // 1. Configure read timing and frame format while FMODE = 0b00
    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b00)));

    XSPI2.tcr().write(|w|
    {
        w.set_dcyc(OCTAL_DTR_DUMMY_CYCLES); // 20 dummy cycles (matches CR2[0x300] = 0x00)
        w.0 |= XSPI_TCR_DHQC;               // 1/4-cycle output hold for DTR
    });

    XSPI2.ccr().write(|w|
    {
        w.set_imode(xspi_vals::CcrImode::from_bits(0b100));   // 8-line instruction
        w.set_isize(xspi_vals::CcrIsize::from_bits(0b01));    // 16-bit instruction
        w.set_admode(xspi_vals::CcrAdmode::from_bits(0b100)); // 8-line address
        w.set_adsize(xspi_vals::CcrAdsize::from_bits(0b11));  // 32-bit address
        w.set_abmode(xspi_vals::CcrAbmode::from_bits(0b000)); // No alternate bytes
        w.set_dmode(xspi_vals::CcrDmode::from_bits(0b100));   // 8-line data
        w.0 |= XSPI_CCR_IDTR | XSPI_CCR_ADDTR | XSPI_CCR_DDTR | XSPI_CCR_DQSE;
    });

    // 2. Load Macronix 8-I/O DTR Read opcode (0xEE11)
    XSPI2.ir().write(|w| w.set_instruction(0xEE11));

    // 3. Enter Memory-Mapped Mode (FMODE = 0b11)
    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b11)));

    // 4. Flush CPU pipeline so subsequent reads/fetches from 0x7000_0000 see the mapped flash
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}