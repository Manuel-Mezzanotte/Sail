//! The new tab's skies: in the morning, at noon, at sunset and by night,
//! as paintings woven from ASCII characters (`scripts/weave-sky.swift`), or
//! the paintings themselves.
//! Built into the app and decoded only while a new tab shows one; the sky
//! of an hour gone is let go.

use std::sync::Arc;

use gpui::{App, Image, ImageFormat};

use crate::clock::LocalTime;

/// The sky shown, woven or painted, and its picture.
type Shown = ((Sky, bool), Arc<Image>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Morning,
    Noon,
    Sunset,
    Night,
}

impl Sky {
    /// The sky of this hour, by the hours of light of its month: the
    /// morning around sunrise, the sunset around sundown.
    pub fn at(time: LocalTime) -> Self {
        // Sunrise and sunset, roughly, in Italy month by month.
        let (sunrise, sunset) = match time.month {
            12 | 1 => (8, 17),
            2 | 11 => (7, 17),
            3 | 10 => (7, 18),
            4 | 9 => (6, 19),
            _ => (6, 20),
        };
        let hour = time.hour;
        if hour + 1 >= sunrise && hour <= sunrise + 2 {
            Sky::Morning
        } else if hour > sunrise + 2 && hour + 1 < sunset {
            Sky::Noon
        } else if hour + 1 >= sunset && hour <= sunset + 1 {
            Sky::Sunset
        } else {
            Sky::Night
        }
    }

    /// The sky to show now; `SAIL_SKY=morning|noon|sunset|night` picks
    /// one, to try them.
    pub fn now(time: LocalTime) -> Self {
        match std::env::var("SAIL_SKY").as_deref() {
            Ok("morning") => Sky::Morning,
            Ok("noon") => Sky::Noon,
            Ok("sunset") => Sky::Sunset,
            Ok("night") => Sky::Night,
            _ => Sky::at(time),
        }
    }

    /// The sky woven of characters, or the painting it was woven from.
    pub(crate) fn bytes(self, woven: bool) -> &'static [u8] {
        match (self, woven) {
            (Sky::Morning, true) => include_bytes!("../../../assets/sky/morning.jpg"),
            (Sky::Noon, true) => include_bytes!("../../../assets/sky/noon.jpg"),
            (Sky::Sunset, true) => include_bytes!("../../../assets/sky/sunset.jpg"),
            (Sky::Night, true) => include_bytes!("../../../assets/sky/night.jpg"),
            (Sky::Morning, false) => include_bytes!("../../../assets/sky/paintings/morning.jpg"),
            (Sky::Noon, false) => include_bytes!("../../../assets/sky/paintings/noon.jpg"),
            (Sky::Sunset, false) => include_bytes!("../../../assets/sky/paintings/sunset.jpg"),
            (Sky::Night, false) => include_bytes!("../../../assets/sky/paintings/night.jpg"),
        }
    }

    /// The picture, made once: the same image each frame, so GPUI decodes
    /// it once. When the hour brings another sky, the old one's decoded
    /// pixels (about 9 MB) are dropped.
    pub fn image(self, woven: bool, cx: &mut App) -> Arc<Image> {
        thread_local! {
            static SHOWN: std::cell::RefCell<Option<Shown>> = const { std::cell::RefCell::new(None) };
        }
        let key = (self, woven);
        let (image, old) = SHOWN.with_borrow_mut(|shown| match shown {
            Some((shown_key, image)) if *shown_key == key => (image.clone(), None),
            _ => {
                let image = Arc::new(Image::from_bytes(ImageFormat::Jpeg, self.bytes(woven).to_vec()));
                let old = shown.replace((key, image.clone())).map(|(_, old)| old);
                (image, old)
            }
        });
        if let Some(old) = old {
            old.remove_asset(cx);
        }
        image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(month: u32, hour: u32) -> Sky {
        Sky::at(LocalTime {
            year: 2026,
            month,
            day: 1,
            weekday: 0,
            hour,
            minute: 0,
            second: 0,
        })
    }

    #[test]
    fn follows_the_hours_of_light() {
        // November: sunrise at 7, sunset at 17.
        assert_eq!(at(11, 3), Sky::Night);
        assert_eq!(at(11, 6), Sky::Morning);
        assert_eq!(at(11, 9), Sky::Morning);
        assert_eq!(at(11, 10), Sky::Noon);
        assert_eq!(at(11, 15), Sky::Noon);
        assert_eq!(at(11, 16), Sky::Sunset);
        assert_eq!(at(11, 18), Sky::Sunset);
        assert_eq!(at(11, 19), Sky::Night);
        // July: sunrise at 6, sunset at 20.
        assert_eq!(at(7, 5), Sky::Morning);
        assert_eq!(at(7, 13), Sky::Noon);
        assert_eq!(at(7, 21), Sky::Sunset);
        assert_eq!(at(7, 22), Sky::Night);
    }

    #[test]
    fn skies_are_built_in() {
        for sky in [Sky::Morning, Sky::Noon, Sky::Sunset, Sky::Night] {
            assert_eq!(&sky.bytes(true)[..2], &[0xFF, 0xD8]);
            assert_eq!(&sky.bytes(false)[..2], &[0xFF, 0xD8]);
        }
    }
}
