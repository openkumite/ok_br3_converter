//! Readable labels for motion IDs.
//!
//! Motion IDs are one space shared by the common bank (CHR/CMN/0000.MOT) and each fighter's own
//! bank (own clips override the common clip with the same ID). Fighter scripts start them with
//! `op04.02 r2, #id` + `call 0xb94` (op11.05 = set motion). The game stores no names: labels for
//! the common IDs were assigned by inspecting the clips (pose, duration, root travel), and the
//! fighter-specific ranges are labelled by range. ID + 200 is the beast-form version of an ID.

/// Labels for the common motion IDs 0..199.
fn base(id: u32) -> Option<&'static str> {
    Some(match id {
        0 => "stand",
        1 => "walk forward",
        2 => "walk back",
        3 => "step back",
        4 => "step forward",
        5 => "turn",
        6 => "run start",
        7 => "turn around",
        8 => "crouch turn",
        14 => "dash forward",
        15 => "dash back",
        16 => "crouch",
        17 => "stand to crouch",
        18 => "crouch to stand",
        19 => "jump takeoff",
        23 => "crouch walk back",
        24 => "crouch walk forward",
        25 => "crouch hold",
        28 | 29 => "guard",
        30 | 31 => "back roll recovery",
        32 | 34 => "guard hit (stand)",
        33 | 35 => "guard hit (stand, light)",
        36 => "guard hit (crouch)",
        37 => "guard hit (crouch, light)",
        38 => "turn away",
        39 => "guard break",
        40 | 41 => "knocked down",
        42 | 43 => "knocked down (tumble)",
        46 => "down bounce",
        48..=50 => "stagger",
        51..=59 => "hit reaction (special)",
        60..=62 => "fall",
        64 | 67 | 70 | 80 => "hit reaction (stand, light)",
        65 | 68 | 71 | 81 => "hit reaction (stand, medium)",
        66 | 69 | 72 | 82 => "hit reaction (stand, heavy)",
        73 | 76 => "hit reaction (crouch, light)",
        74 | 77 => "hit reaction (crouch, medium)",
        75 | 78 => "hit reaction (crouch, heavy)",
        79 | 83 => "stagger recovery",
        84 | 87 => "launched",
        85 | 86 => "knocked away",
        88 | 89 | 91 => "KO collapse",
        90 => "fall (short)",
        92 => "stumble forward",
        94 | 95 => "spin hit",
        96 => "landing on back",
        97 | 98 => "flinch",
        102 => "down (face up)",
        103 | 104 => "lying down",
        105 | 106 => "down roll",
        107 => "stagger back",
        108 | 109 => "KO (knees then down)",
        110..=112 => "get up",
        113..=122 => "get up (roll)",
        125 | 126 => "thrown (start)",
        128..=141 => "thrown",
        142 | 143 => "down hit",
        144..=199 => "attack",
        _ => return None,
    })
}

/// Label for a motion ID, or None when nothing sensible is known.
pub fn label(id: u32) -> Option<String> {
    match id {
        0..=199 => base(id).map(str::to_string),
        200..=399 => base(id - 200).map(|b| if id - 200 >= 144 { "beast attack".to_string() } else { format!("{b} (beast)") }),
        400..=415 => Some("placeholder".to_string()),
        416..=431 => Some("special / throw".to_string()),
        432..=499 => Some("intro / win pose".to_string()),
        _ => None,
    }
}
