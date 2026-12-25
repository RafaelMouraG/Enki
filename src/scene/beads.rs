//! The day at the bottom of the tank: a bead for every session of the daily
//! goal. Finished ones are solid, the one under way fills up, the rest are empty
//! glass, and a wider gap marks where a long break falls.

/// Enough for the highest goal and a few sessions more.
pub const MAX_BEADS: usize = 32;
/// Extra room where a long break falls, in steps between beads.
const REST_GAP: f32 = 0.55;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Day {
    /// Sessions finished today.
    pub done: u32,
    /// Sessions planned for the day.
    pub goal: u32,
    /// Sessions from the last finished one to the next long break.
    pub until_rest: u32,
    /// Sessions between long breaks.
    pub set: u32,
}

impl Day {
    /// One for each session of the goal, and more on a good day.
    pub fn beads(&self) -> usize {
        (self.goal.max(self.done).max(1) as usize).min(MAX_BEADS)
    }

    /// Whether a long break falls right before this bead.
    fn rests_before(&self, bead: usize) -> bool {
        let from_rest = bead as i64 - i64::from(self.done) - i64::from(self.until_rest);
        bead > 0 && from_rest.rem_euclid(i64::from(self.set.max(1))) == 0
    }

    /// Center of each bead from the middle of the row, in steps between beads.
    pub fn places(&self) -> Vec<f32> {
        let mut at = 0.;
        let mut places = Vec::with_capacity(self.beads());
        for bead in 0..self.beads() {
            if bead > 0 {
                at += 1.;
            }
            if self.rests_before(bead) {
                at += REST_GAP;
            }
            places.push(at);
        }
        for place in &mut places {
            *place -= at / 2.;
        }
        places
    }
}

/// Where the interface wants the beads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeadsBox {
    pub center_x: f32,
    pub center_y: f32,
    /// Distance between neighbours.
    pub step: f32,
    pub radius: f32,
    pub day: Day,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gaps(day: Day) -> Vec<usize> {
        let places = day.places();
        (1..places.len())
            .filter(|&ix| places[ix] - places[ix - 1] > 1.01)
            .collect()
    }

    #[test]
    fn long_breaks_leave_a_gap() {
        let day = Day {
            done: 0,
            goal: 8,
            until_rest: 4,
            set: 4,
        };
        assert_eq!(day.beads(), 8);
        assert_eq!(gaps(day), [4]);
        // Five done, one of them in the current set.
        let later = Day {
            done: 5,
            until_rest: 3,
            ..day
        };
        assert_eq!(gaps(later), [4]);
        // The set started over after two.
        let restarted = Day {
            done: 2,
            until_rest: 4,
            ..day
        };
        assert_eq!(gaps(restarted), [2, 6]);
    }

    #[test]
    fn the_row_is_centered_and_grows_past_the_goal() {
        let day = Day {
            done: 11,
            goal: 8,
            until_rest: 1,
            set: 4,
        };
        let places = day.places();
        assert_eq!(places.len(), 11);
        assert!((places[0] + places[10]).abs() < 1e-4);
        let absurd = Day { done: 900, ..day };
        assert_eq!(absurd.beads(), MAX_BEADS);
        // No goal and no set can't divide by zero.
        assert_eq!(Day::default().places(), [0.]);
    }
}
