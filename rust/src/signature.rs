//! The song's time signature, the one place that says how long a bar is, where
//! its beats fall and which of them the click accents. A beat in the rest of
//! the engine is a quarter note; bars and beats here are counted in those.

use serde::{Deserialize, Serialize};

macro_rules! signatures {
    ($($name:ident = $text:literal: $over:literal / $under:literal),* $(,)?) => {
        /// One per song; 4/4 unless it says otherwise.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
        pub enum TimeSignature {
            #[default]
            #[serde(rename = "4/4")]
            FourFour,
            $(#[serde(rename = $text)] $name,)*
        }
        impl TimeSignature {
            pub const ALL: [Self; 10] = [$(Self::$name,)* Self::FourFour];
            /// The numbers as written: beats over note value.
            pub fn parts(self) -> (u8, u8) {
                match self {
                    Self::FourFour => (4, 4),
                    $(Self::$name => ($over, $under),)*
                }
            }
        }
    };
}
signatures!(
    TwoFour = "2/4": 2 / 4,
    ThreeFour = "3/4": 3 / 4,
    FiveFour = "5/4": 5 / 4,
    SixFour = "6/4": 6 / 4,
    SevenFour = "7/4": 7 / 4,
    SixEight = "6/8": 6 / 8,
    SevenEight = "7/8": 7 / 8,
    NineEight = "9/8": 9 / 8,
    TwelveEight = "12/8": 12 / 8,
);

impl TimeSignature {
    pub fn new(over: u8, under: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.parts() == (over, under))
    }
    pub fn is_common(&self) -> bool {
        *self == Self::FourFour
    }
    /// A bar's length in quarter-note beats (7/8: 3.5).
    pub fn bar(self) -> f64 {
        let (over, under) = self.parts();
        f64::from(over) * 4.0 / f64::from(under)
    }
    /// 6/8, 9/8 and 12/8: eighths felt in threes.
    pub fn compound(self) -> bool {
        let (over, under) = self.parts();
        under == 8 && over % 3 == 0
    }
    /// The bar's sixteenth steps (the drum machine's).
    pub fn steps(self) -> u8 {
        (self.bar() * 4.0) as u8
    }
    /// The quarter-note beats between two clicks: the written note value.
    pub fn click(self) -> f64 {
        4.0 / f64::from(self.parts().1)
    }
    /// The beats of one felt beat: a dotted quarter in 6/8, 9/8 and 12/8, else
    /// the written note value (an eighth in 7/8).
    pub fn felt(self) -> f64 {
        if self.compound() {
            1.5
        } else {
            self.click()
        }
    }
    /// Whether a click `at` beats from a bar line is accented: the bar line,
    /// and in compound time every dotted beat.
    pub fn accented(self, at: f64) -> bool {
        let every = if self.compound() { 1.5 } else { self.bar() };
        let into = at.rem_euclid(self.bar()).rem_euclid(every);
        into < 1e-6 || every - into < 1e-6
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_clicks_and_accents() {
        let accents = |s: TimeSignature| {
            (0..)
                .map(|i| f64::from(i) * s.click())
                .take_while(|&at| at < s.bar())
                .map(|at| u8::from(s.accented(at)))
                .collect::<Vec<_>>()
        };
        assert_eq!(TimeSignature::ALL.len(), 10);
        for s in TimeSignature::ALL {
            let (over, under) = s.parts();
            assert_eq!(TimeSignature::new(over, under), Some(s));
            assert_eq!(accents(s).len(), usize::from(over), "{s:?}: a click each {under}th");
            assert_eq!(serde_json::to_string(&s).unwrap(), format!("\"{over}/{under}\""));
        }
        assert_eq!(accents(TimeSignature::FourFour), [1, 0, 0, 0]);
        assert_eq!(accents(TimeSignature::SixEight), [1, 0, 0, 1, 0, 0]);
        assert_eq!(accents(TimeSignature::SevenEight), [1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(TimeSignature::SevenEight.bar(), 3.5);
        assert_eq!(TimeSignature::TwelveEight.steps(), 24);
    }
}
