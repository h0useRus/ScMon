//! Playing a clip on this computer (Windows; Linux has no sound yet, Android brings its own).

use std::sync::Arc;

/// Whether [`Player`] makes sound here.
pub const SOUND: bool = cfg!(windows);

/// Keeps what is being played.
#[derive(Debug, Default)]
pub struct Player(#[cfg(windows)] Option<Arc<[u8]>>);

#[cfg(windows)]
impl crate::Play for Player {
    fn file(&mut self, path: &std::path::Path) -> bool {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
        use windows::core::HSTRING;
        let p = HSTRING::from(path.as_os_str());
        // SAFETY: a null-terminated path that lives through the call, which loads the file.
        let ok =
            unsafe { PlaySoundW(&p, None, SND_FILENAME | SND_NODEFAULT | SND_ASYNC).as_bool() };
        if ok {
            self.0 = None;
        }
        ok
    }

    fn clip(&mut self, wav: Arc<[u8]>) -> bool {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        use windows::core::PCWSTR;
        // SAFETY: a whole wav file (`pcm` found its samples inside it) that is kept until another
        // one plays or this player stops it (`Drop`), as SND_ASYNC needs.
        let ok = unsafe {
            PlaySoundW(
                PCWSTR(wav.as_ptr().cast()),
                None,
                SND_MEMORY | SND_NODEFAULT | SND_ASYNC,
            )
            .as_bool()
        };
        // The one before has ended with the call, unless it failed: then it may still be read.
        if ok {
            self.0 = Some(wav);
        }
        ok
    }
}

#[cfg(windows)]
impl Drop for Player {
    fn drop(&mut self) {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_FLAGS};
        use windows::core::PCWSTR;
        if self.0.is_some() {
            // SAFETY: no sound: stops the one that plays from our memory.
            let _ = unsafe { PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0)) };
        }
    }
}

#[cfg(not(windows))]
impl crate::Play for Player {
    fn file(&mut self, _path: &std::path::Path) -> bool {
        false
    }

    fn clip(&mut self, _wav: Arc<[u8]>) -> bool {
        false
    }
}
