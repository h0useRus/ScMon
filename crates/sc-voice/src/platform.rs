//! Playing a clip on this computer (Windows; Linux has no sound yet, Android brings its own).

/// Whether [`Player`] makes sound here.
pub const SOUND: bool = cfg!(windows);

#[derive(Debug, Default)]
pub struct Player;

#[cfg(windows)]
impl crate::Play for Player {
    fn file(&mut self, path: &std::path::Path) -> bool {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
        use windows::core::HSTRING;
        let p = HSTRING::from(path.as_os_str());
        // SAFETY: a null-terminated path that lives through the call, which loads the file.
        unsafe { PlaySoundW(&p, None, SND_FILENAME | SND_NODEFAULT | SND_ASYNC).as_bool() }
    }

    fn clip(&mut self, wav: &'static [u8]) -> bool {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        use windows::core::PCWSTR;
        // SAFETY: a whole wav file (tested) that lives as long as the program, as SND_ASYNC needs.
        unsafe {
            PlaySoundW(
                PCWSTR(wav.as_ptr().cast()),
                None,
                SND_MEMORY | SND_NODEFAULT | SND_ASYNC,
            )
            .as_bool()
        }
    }
}

#[cfg(not(windows))]
impl crate::Play for Player {
    fn file(&mut self, _path: &std::path::Path) -> bool {
        false
    }

    fn clip(&mut self, _wav: &'static [u8]) -> bool {
        false
    }
}
