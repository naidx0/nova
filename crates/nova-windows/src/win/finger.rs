//! A finger or a pen, as its device itself tells it. A program that takes them by itself, as every browser does, gets no
//! mouse from Windows, and then nothing else says that the person is there.

use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::UI::Input::*;

/// The page of these devices, and on it a touch screen, a pen, and that something lies on.
pub const PAGE: u16 = 0x0d;
pub const TOUCH: u16 = 0x04;
pub const PEN: u16 = 0x02;
const LIES_ON: u16 = 0x42;

/// Whether what came in is a finger or a pen that lies on. One that only hovers does not count.
pub fn lies_on(input: HRAWINPUT, head: &RAWINPUTHEADER) -> bool {
    let mut size = head.dwSize;
    let mut all = room(size);
    let mut long = 0;
    // SAFETY: each time Windows says first how much it writes, and has room for that.
    let about = unsafe {
        GetRawInputData(input, RID_INPUT, Some(all.as_mut_ptr().cast()), &mut size, size_of_val(head) as u32);
        GetRawInputDeviceInfoW(Some(head.hDevice), RIDI_PREPARSEDDATA, None, &mut long);
        let mut about = room(long);
        GetRawInputDeviceInfoW(Some(head.hDevice), RIDI_PREPARSEDDATA, Some(about.as_mut_ptr().cast()), &mut long);
        about
    };
    let mut bytes: Vec<u8> = all.iter().flat_map(|eight| eight.to_ne_bytes()).skip(size_of_val(head)).collect();
    let (numbers, reports) = bytes.split_at_mut(8);
    // How long each report is, and how many came.
    let [long, many] = [0, 4].map(|at| u32::from_ne_bytes([0, 1, 2, 3].map(|n| numbers[at + n])) as usize);
    reports.chunks_exact_mut(long.max(1)).take(many).any(|report| says_it_lies_on(&about, report))
}

/// Room for so many bytes, where numbers may stand.
fn room(bytes: u32) -> Vec<u64> {
    vec![0; (bytes as usize).div_ceil(8).max(4)]
}

/// `about`: what Windows knows of the device. A report that cannot be read counts: an agent that stops for nothing is
/// better than one that goes on under a finger.
fn says_it_lies_on(about: &[u64], report: &mut [u8]) -> bool {
    let (mut found, mut many) = ([0; 64], 64);
    let about = PHIDP_PREPARSED_DATA(about.as_ptr() as isize);
    // SAFETY: both live until this returns, and at most 64 are written.
    let read = unsafe { HidP_GetUsages(HidP_Input, PAGE, None, found.as_mut_ptr(), &mut many, about, report) };
    match read {
        HIDP_STATUS_SUCCESS => found[..many as usize].contains(&LIES_ON),
        // Something else about the device, as how full its battery is.
        HIDP_STATUS_INCOMPATIBLE_REPORT_ID | HIDP_STATUS_USAGE_NOT_FOUND => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Windows makes of the description of a touch screen: report 1 has one bit for "lies on" and one for "is near".
    fn screen() -> Vec<u64> {
        let mut all: Vec<u8> = b"HidP KDR".to_vec();
        let mut words = |words: &[u16]| all.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        words(&[TOUCH, PAGE, 0, 0]);
        // For what comes in: the first part, how many, the last, and how long a report is. Nothing goes out.
        words(&[0, 2, 2, 2, 2, 0, 2, 0, 2, 0, 2, 0]);
        // Where the groups stand, behind both parts, and that there is one.
        words(&[2 * 104, 1]);
        for (bit, usage) in [(0u16, LIES_ON), (1, 0x32)] {
            // The page, the report and the bit in it, one bit once, in byte 1.
            words(&[PAGE, 1 | bit << 8, 1, 1, 1, 1, 2, 0, 2, 0, PAGE, TOUCH]);
            // A button that says how it stands.
            words(&[0b1100, 0]);
            words(&[0; 16]);
            words(&[usage, usage, 0, 0, 0, 0, bit, bit]);
            words(&[0; 14]);
        }
        // And the last bytes make whole numbers of it.
        words(&[TOUCH, PAGE, 0, 0, 0, 0, 1, 0, 0, 0]);
        all.chunks(8).map(|eight| u64::from_le_bytes(eight.try_into().expect("whole"))).collect()
    }

    /// Bytes made here, read by Windows itself. No real touch screen ever said this.
    #[test]
    fn a_finger_counts_when_it_lies_on_and_not_when_it_is_only_near() {
        let screen = screen();
        assert!(says_it_lies_on(&screen, &mut [1, 0b11]), "it lies on");
        assert!(!says_it_lies_on(&screen, &mut [1, 0b10]), "it is near");
        assert!(!says_it_lies_on(&screen, &mut [1, 0]), "it has gone");
        assert!(!says_it_lies_on(&screen, &mut [2, 0b11]), "another report, about something else");
        assert!(says_it_lies_on(&[0; 8], &mut [1, 0]), "of a device that cannot be read each report counts");
    }
}
