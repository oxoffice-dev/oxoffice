//! The clock a calculation reads. Its own test binary: the clock is set once
//! for the whole process, so no other test may share it.

use oxoffice_xlsx_calc::{set_clock, system_time};

mod system {
    use super::*;

    #[test]
    fn a_clock_that_is_set_gives_the_time_a_calculation_reads() {
        // Before a clock is set, the system's is read.
        assert!(system_time(0).year >= 2026, "the system clock is read");

        // 2027-01-15 08:00:00 UTC.
        set_clock(|| 1_800_000_000.0);
        let now = system_time(0);
        assert_eq!(
            (
                now.year, now.month, now.day, now.hour, now.minute, now.second
            ),
            (2027, 1, 15, 8, 0, 0)
        );
        let shifted = system_time(90);
        assert_eq!((shifted.hour, shifted.minute), (9, 30));

        // Only the first clock counts.
        set_clock(|| 0.0);
        assert_eq!(system_time(0).year, 2027);
    }
}
