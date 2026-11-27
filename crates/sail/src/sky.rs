//! The new tab's skies, by day, at dusk and by night. Painted by
//! `scripts/render-sky.swift`, built into the app and decoded only when a
//! new tab shows one.

use std::sync::Arc;

use gpui::{Image, ImageFormat};

use crate::clock::LocalTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Day,
    Dusk,
    Night,
}

impl Sky {
    /// The sky of this hour: dusk around sunrise and sunset, which come
    /// earlier in winter.
    pub fn at(time: LocalTime) -> Self {
        // The hours of light, roughly, in Italy month by month.
        let (sunrise, sunset) = match time.month {
            12 | 1 => (8, 17),
            2 | 11 => (7, 17),
            3 | 10 => (7, 18),
            4 | 9 => (6, 19),
            _ => (6, 20),
        };
        match time.hour {
            hour if hour + 1 == sunrise || hour == sunrise => Sky::Dusk,
            hour if hour == sunset - 1 || hour == sunset => Sky::Dusk,
            hour if hour > sunrise && hour < sunset - 1 => Sky::Day,
            _ => Sky::Night,
        }
    }

    /// The sky to show now; `SAIL_SKY=day|dusk|night` picks one, to try
    /// them.
    pub fn now(time: LocalTime) -> Self {
        match std::env::var("SAIL_SKY").as_deref() {
            Ok("day") => Sky::Day,
            Ok("dusk") => Sky::Dusk,
            Ok("night") => Sky::Night,
            _ => Sky::at(time),
        }
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            Sky::Day => include_bytes!("../../../assets/sky/day.jpg"),
            Sky::Dusk => include_bytes!("../../../assets/sky/dusk.jpg"),
            Sky::Night => include_bytes!("../../../assets/sky/night.jpg"),
        }
    }

    /// The picture, made once: the same image each frame, so GPUI decodes
    /// it once too.
    pub fn image(self) -> Arc<Image> {
        thread_local! {
            static IMAGES: std::cell::RefCell<Vec<(Sky, Arc<Image>)>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        IMAGES.with_borrow_mut(|images| {
            if let Some((_, image)) = images.iter().find(|(sky, _)| *sky == self) {
                return image.clone();
            }
            let image = Arc::new(Image::from_bytes(ImageFormat::Jpeg, self.bytes().to_vec()));
            images.push((self, image.clone()));
            image
        })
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
        assert_eq!(at(11, 3), Sky::Night);
        assert_eq!(at(11, 7), Sky::Dusk);
        assert_eq!(at(11, 12), Sky::Day);
        assert_eq!(at(11, 16), Sky::Dusk);
        assert_eq!(at(11, 17), Sky::Dusk);
        assert_eq!(at(11, 19), Sky::Night);
        assert_eq!(at(7, 18), Sky::Day);
        assert_eq!(at(7, 20), Sky::Dusk);
        assert_eq!(at(7, 22), Sky::Night);
    }

    #[test]
    fn skies_are_built_in() {
        for sky in [Sky::Day, Sky::Dusk, Sky::Night] {
            assert_eq!(&sky.bytes()[..2], &[0xFF, 0xD8]);
        }
    }
}
