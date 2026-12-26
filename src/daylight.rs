//! Day and night on the island, by the clock.

use serde::{Deserialize, Serialize};
use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::math::{mix, smooth};

/// What the user chose
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Daylight {
    /// By the clock
    #[default]
    Auto,
    Day,
    Night,
}

impl Daylight {
    pub fn now(self) -> Light {
        let time = unsafe { GetLocalTime() };
        self.at(f64::from(time.wHour) + f64::from(time.wMinute) / 60.0)
    }

    /// `hour` goes from 0 to 24. The sun is up from 6 to 18, and the light
    /// changes for an hour before and after that.
    fn at(self, hour: f64) -> Light {
        match self {
            Self::Day => Light::DAY,
            Self::Night => Light::NIGHT,
            Self::Auto => {
                // The evening is the morning backwards
                let since = if hour < 12.0 { hour } else { 24.0 - hour };
                let up = smooth(since, 5.0, 6.0);
                Light { dusk: up * (1.0 - smooth(since, 6.0, 7.0)), dark: 1.0 - up }
            }
        }
    }
}

/// How bright each of red, green and blue is
const NIGHT: [f64; 3] = [0.40, 0.48, 0.74];
const DUSK: [f64; 3] = [1.0, 0.80, 0.66];
const LAMP: [f64; 3] = [1.0, 0.90, 0.64];

/// Both go from 0 to 1. They stay the same all day and all night, so that the
/// island needn't be painted again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    /// The low sun in the morning and the evening
    pub dusk: f64,
    pub dark: f64,
}

impl Light {
    pub const DAY: Self = Self { dusk: 0.0, dark: 0.0 };
    pub const NIGHT: Self = Self { dusk: 0.0, dark: 1.0 };

    /// How bright the lantern is
    pub fn lamp(self) -> f64 {
        smooth(self.dark.max(0.5 * self.dusk), 0.25, 0.75)
    }

    /// How something of this color looks. `near` is how much of the
    /// lantern's light reaches it, from 0 to 1.
    pub fn on(self, color: u32, near: f64) -> u32 {
        let [_, colors @ ..] = color.to_be_bytes();
        let mut out = [0; 4];
        for i in 0..3 {
            let sky = mix(mix(1.0, DUSK[i], self.dusk), NIGHT[i], self.dark);
            let light = mix(sky, sky.max(LAMP[i]), near * self.lamp());
            out[i + 1] = (f64::from(colors[i]) * light).round() as u8;
        }
        u32::from_be_bytes(out)
    }

    /// A step towards `goal`, which changes neither by more than `by`
    pub fn towards(self, goal: Self, by: f64) -> Self {
        let far = (goal.dusk - self.dusk).abs().max((goal.dark - self.dark).abs());
        if far <= by {
            return goal;
        }
        let k = by / far;
        Self { dusk: mix(self.dusk, goal.dusk, k), dark: mix(self.dark, goal.dark, k) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_clock_or_the_user() {
        for hour in [7.0, 12.0, 17.0] {
            assert_eq!(Daylight::Auto.at(hour), Light::DAY, "{hour}");
        }
        for hour in [0.0, 5.0, 19.0, 23.99] {
            assert_eq!(Daylight::Auto.at(hour), Light::NIGHT, "{hour}");
        }
        for hour in [6.0, 18.0] {
            assert_eq!(Daylight::Auto.at(hour), Light { dusk: 1.0, dark: 0.0 }, "{hour}");
        }
        assert_eq!((Daylight::Day.at(0.0), Daylight::Night.at(12.0)), (Light::DAY, Light::NIGHT));
        assert!(Daylight::Auto.now().dark <= 1.0);
    }

    #[test]
    fn changes_slowly_and_only_around_sunrise_and_sunset() {
        let day: Vec<Light> = (0..=1440).map(|m| Daylight::Auto.at(f64::from(m) / 60.0)).collect();
        let changes = day.windows(2).filter(|l| l[0] != l[1]).count();
        assert!((200..=240).contains(&changes), "{changes}");
        for l in day.windows(2) {
            assert!((l[0].dusk - l[1].dusk).abs() < 0.04 && (l[0].dark - l[1].dark).abs() < 0.04);
        }
    }

    #[test]
    fn colors_get_dark_at_night_except_at_the_lantern() {
        let sum = |c: u32| c.to_be_bytes().map(u32::from).iter().sum::<u32>();
        let grass = 0x9FCF6E;
        assert_eq!((Light::DAY.on(grass, 0.0), Light::DAY.on(grass, 1.0)), (grass, grass));
        let (far, near) = (Light::NIGHT.on(grass, 0.0), Light::NIGHT.on(grass, 1.0));
        assert!(sum(far) * 10 < sum(grass) * 6 && sum(near) * 10 > sum(grass) * 8, "{far:x} {near:x}");
        assert_eq!((Light::DAY.lamp(), Light::NIGHT.lamp()), (0.0, 1.0));
    }

    #[test]
    fn arrives_at_the_new_light() {
        let mut light = Light::DAY;
        for _ in 0..9 {
            light = light.towards(Light::NIGHT, 0.1);
            assert_ne!(light, Light::NIGHT);
        }
        light = light.towards(Light::NIGHT, 0.1001);
        assert_eq!(light, Light::NIGHT);
    }
}
