use serde::{Deserialize, Serialize};

/// Represents one of the 7 custom film recipe slots (C1–C7) on Fujifilm X-Trans IV bodies (like X-T30).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FujiCustomRecipe {
    /// Slot index 1..=7 (C1..C7)
    pub slot: u8,
    pub name: String,
    pub film_simulation: FilmSimulation,
    pub grain_effect: GrainEffect,
    pub color_chrome_effect: StrengthSetting,
    pub dynamic_range: DynamicRangeSetting,
    pub white_balance: WhiteBalanceRecipe,
    /// Highlight tone (-2 to +4 on X-T30)
    pub highlight_tone: i8,
    /// Shadow tone (-2 to +4 on X-T30)
    pub shadow_tone: i8,
    /// Color saturation (-4 to +4)
    pub color: i8,
    /// Sharpness (-4 to +4)
    pub sharpness: i8,
    /// High ISO Noise Reduction (-4 to +4)
    pub noise_reduction: i8,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FilmSimulation {
    ProviaStandard,
    VelviaVivid,
    AstiaSoft,
    ClassicChrome,
    ProNegHi,
    ProNegStd,
    Acros,
    AcrosYellow,
    AcrosRed,
    AcrosGreen,
    Monochrome,
    Sepia,
    EternaCinema,
}

impl FilmSimulation {
    pub fn to_ptp_code(self) -> u16 {
        match self {
            Self::ProviaStandard => 0x0001,
            Self::VelviaVivid => 0x0002,
            Self::AstiaSoft => 0x0003,
            Self::ProNegHi => 0x0004,
            Self::ProNegStd => 0x0005,
            Self::Monochrome => 0x0006,
            Self::ClassicChrome => 0x000A,
            Self::Acros => 0x000B,
            Self::AcrosYellow => 0x000C,
            Self::AcrosRed => 0x000D,
            Self::AcrosGreen => 0x000E,
            Self::EternaCinema => 0x000F,
            Self::Sepia => 0x0007,
        }
    }

    pub fn from_ptp_code(code: u16) -> Self {
        match code {
            0x0002 => Self::VelviaVivid,
            0x0003 => Self::AstiaSoft,
            0x0004 => Self::ProNegHi,
            0x0005 => Self::ProNegStd,
            0x0006 => Self::Monochrome,
            0x0007 => Self::Sepia,
            0x000A => Self::ClassicChrome,
            0x000B => Self::Acros,
            0x000C => Self::AcrosYellow,
            0x000D => Self::AcrosRed,
            0x000E => Self::AcrosGreen,
            0x000F => Self::EternaCinema,
            _ => Self::ProviaStandard,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GrainEffect {
    Off,
    Weak,
    Strong,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StrengthSetting {
    Off,
    Weak,
    Strong,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DynamicRangeSetting {
    Auto,
    Dr100,
    Dr200,
    Dr400,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WhiteBalanceRecipe {
    pub mode: String,
    pub kelvin: u16,
    /// Red shift (-9..=+9)
    pub shift_red: i8,
    /// Blue shift (-9..=+9)
    pub shift_blue: i8,
}

/// Curated X-Trans IV (X-T30) starter film recipes ready for one-click export or USB backup sync.
pub fn builtin_xt30_recipes() -> Vec<FujiCustomRecipe> {
    vec![
        FujiCustomRecipe {
            slot: 1,
            name: "Kodachrome 64".into(),
            film_simulation: FilmSimulation::ClassicChrome,
            grain_effect: GrainEffect::Weak,
            color_chrome_effect: StrengthSetting::Strong,
            dynamic_range: DynamicRangeSetting::Dr200,
            white_balance: WhiteBalanceRecipe {
                mode: "Daylight".into(),
                kelvin: 5200,
                shift_red: 2,
                shift_blue: -5,
            },
            highlight_tone: 1,
            shadow_tone: 2,
            color: 2,
            sharpness: 1,
            noise_reduction: -4,
        },
        FujiCustomRecipe {
            slot: 2,
            name: "Eterna Studio".into(),
            film_simulation: FilmSimulation::EternaCinema,
            grain_effect: GrainEffect::Off,
            color_chrome_effect: StrengthSetting::Weak,
            dynamic_range: DynamicRangeSetting::Dr400,
            white_balance: WhiteBalanceRecipe {
                mode: "Kelvin".into(),
                kelvin: 5400,
                shift_red: 1,
                shift_blue: -2,
            },
            highlight_tone: -1,
            shadow_tone: 1,
            color: 2,
            sharpness: 0,
            noise_reduction: -2,
        },
        FujiCustomRecipe {
            slot: 3,
            name: "Portra 400 Warm".into(),
            film_simulation: FilmSimulation::ClassicChrome,
            grain_effect: GrainEffect::Weak,
            color_chrome_effect: StrengthSetting::Strong,
            dynamic_range: DynamicRangeSetting::Dr400,
            white_balance: WhiteBalanceRecipe {
                mode: "Kelvin".into(),
                kelvin: 5200,
                shift_red: 3,
                shift_blue: -6,
            },
            highlight_tone: -1,
            shadow_tone: -2,
            color: 2,
            sharpness: -2,
            noise_reduction: -4,
        },
        FujiCustomRecipe {
            slot: 4,
            name: "Ilford HP5 Acros".into(),
            film_simulation: FilmSimulation::AcrosYellow,
            grain_effect: GrainEffect::Strong,
            color_chrome_effect: StrengthSetting::Off,
            dynamic_range: DynamicRangeSetting::Dr200,
            white_balance: WhiteBalanceRecipe {
                mode: "Auto".into(),
                kelvin: 5500,
                shift_red: 0,
                shift_blue: 0,
            },
            highlight_tone: 2,
            shadow_tone: 3,
            color: 0,
            sharpness: 1,
            noise_reduction: -4,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialize_and_deserialize_recipes() {
        let recipes = builtin_xt30_recipes();
        let json = serde_json::to_string_pretty(&recipes).expect("serialize recipes");
        let parsed: Vec<FujiCustomRecipe> = serde_json::from_str(&json).expect("parse recipes");
        assert_eq!(parsed, recipes);
        assert_eq!(
            FilmSimulation::from_ptp_code(FilmSimulation::ClassicChrome.to_ptp_code()),
            FilmSimulation::ClassicChrome
        );
    }
}
