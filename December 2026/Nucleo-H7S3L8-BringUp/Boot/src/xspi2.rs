/*  XSPI2 DRIVER (MACRONIX MX25UW25645G 32 MB OCTO-SPI NOR FLASH ON PORT N) --------------------------------------------------------------- */
use stm32_metapac::{GPION, PWR, RCC, XSPI2};
use stm32_metapac::gpio::vals as gpio_vals;
use stm32_metapac::xspi::vals as xspi_vals;

// Expected JEDEC ID for Macronix MX25UW25645G (Manufacturer, Memory Type, Density = 256 Mbit / 32 MB)
pub const EXPECTED_JEDEC_ID: [u8; 3] = [0xC2, 0x81, 0x39];

// NUCLEO-H7S3L8 XSPI2 Pin Map on Port N (All Alternate Function 9)
// PN0: DQS0 | PN1: NCS1 | PN2..PN5: IO0..IO3 | PN6: CLK | PN8..PN11: IO4..IO7
const XSPI2_PINS: [usize; 11] = [0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11];
const XSPI2_AF: u8 = 9;

/// Initialize VDDXSPI2 power isolation, Port N AF9 pins, and XSPI2 peripheral at 18.75 MHz
pub fn init_xspi2()
{
    // 1. Enable VDDXSPI2 I/O supply isolation (off by default after POR)
    PWR.csr2().modify(|w|
    {
        w.set_en_xspim2(true);
    });

    // 2. Enable peripheral clocks: GPION (AHB4), XSPIM + XSPI2 (AHB5)
    RCC.ahb4enr().modify(|w|
    {
        w.set_gpionen(true);
    });
    let _ = RCC.ahb4enr().read();

    RCC.ahb5enr().modify(|w|
    {
        w.0 |= 1 << 14; // XSPIMEN: Enable XSPI I/O Manager peripheral clock
        w.set_xspi2en(true);
    });
    let _ = RCC.ahb5enr().read();

    // Note: RCC_CCIPR1.XSPI2SEL defaults to HCLK5 (300 MHz).
    // Note: XSPIM_CR defaults to non-multiplexed direct mode (Port 2 -> XSPI2).

    // 3. Configure Port N pins as AF9, Push-Pull, Very High Speed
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

    // 4. Disable XSPI2 before updating DCR1/DCR2
    while XSPI2.sr().read().busy() {}
    XSPI2.cr().modify(|w| w.set_en(false));
    while XSPI2.sr().read().busy() {}

    // 5. Device Configuration Register 1:
    //    - MTYP    = 0b000 (Micron / standard 1-bit SPI byte ordering)
    //    - DEVSIZE = 24    (2^(24 + 1) = 32 MB = 256 Mbit)
    //    - CSHT    = 1     (2 clock cycles minimum Chip Select high time)
    XSPI2.dcr1().write(|w|
    {
        w.set_mtyp(xspi_vals::Mtyp::from_bits(0b000));
        w.set_devsize(24);
        w.set_csht(xspi_vals::Csht::from_bits(1));
    });

    // 6. Device Configuration Register 2:
    //    - PRESCALER = 15 -> 300 MHz HCLK5 / (15 + 1) = 18.75 MHz safe bring-up clock
    XSPI2.dcr2().write(|w|
    {
        w.set_prescaler(15);
    });

    // 7. Set FIFO threshold = 1 byte (FTHRES = 0) and enable XSPI2
    XSPI2.cr().modify(|w|
    {
        w.set_fthres(xspi_vals::Fthres::from_bits(0));
        w.set_en(true);
    });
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

    // 2. Set Data Length = 3 bytes (DLR stores N - 1)
    XSPI2.dlr().write(|w| w.set_dl(3 - 1));

    // 3. Select Indirect Read mode (FMODE = 0b01)
    XSPI2.cr().modify(|w| w.set_fmode(xspi_vals::Fmode::from_bits(0b01)));

    // 4. Zero dummy cycles for standard 1-bit SPI 0x9F
    XSPI2.tcr().write(|w| w.set_dcyc(0));

    // 5. Configure Communication Register:
    //    - IMODE  = 0b001 (1-line instruction), ISIZE = 0b00 (8-bit)
    //    - ADMODE = 0b000 (no address)
    //    - ABMODE = 0b000 (no alternate bytes)
    //    - DMODE  = 0b001 (1-line data)
    XSPI2.ccr().write(|w|
        {
            w.set_imode(xspi_vals::CcrImode::from_bits(0b001));
            w.set_isize(xspi_vals::CcrIsize::from_bits(0b00));
            w.set_admode(xspi_vals::CcrAdmode::from_bits(0b000));
            w.set_abmode(xspi_vals::CcrAbmode::from_bits(0b000));
            w.set_dmode(xspi_vals::CcrDmode::from_bits(0b001));
        });
    // 6. Writing IR triggers the transaction immediately (since ADMODE = 0)
    XSPI2.ir().write(|w| w.set_instruction(0x9F));

    // 7. Read 3 bytes using 8-bit volatile reads so the XSPI FIFO pops 1 byte per access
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

    // 8. Wait for Transfer Complete, clear flag, and wait for idle
    while !XSPI2.sr().read().tcf() {}
    XSPI2.fcr().write(|w| w.set_ctcf(true));
    while XSPI2.sr().read().busy() {}

    id
}