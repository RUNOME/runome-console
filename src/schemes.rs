//! Sets of colors that look good together.

use rtk::Color;

use crate::colors::{BASIC_COUNT, ColorSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scheme {
    pub name: &'static str,
    pub colors: ColorSet,
}

impl Scheme {
    const fn new(name: &'static str, [text, background, cursor]: [u32; 3], basic: [u32; BASIC_COUNT]) -> Self {
        let mut colors = [Color::BLACK; BASIC_COUNT];
        let mut index = 0;
        while index < BASIC_COUNT {
            colors[index] = Color::from_rgb(basic[index]);
            index += 1;
        }
        let colors = ColorSet {
            text: Color::from_rgb(text),
            background: Color::from_rgb(background),
            cursor: Color::from_rgb(cursor),
            basic: colors,
        };
        Self { name, colors }
    }
}

const RUNOME: [u32; BASIC_COUNT] = [
    0x24_1f_31, 0xc0_1c_28, 0x2e_c2_7e, 0xf5_c2_11, 0x1e_78_e4, 0x98_41_bb, 0x0a_b9_dc, 0xc0_bf_bc, 0x5e_5c_65,
    0xed_33_3b, 0x57_e3_89, 0xf8_e4_5c, 0x51_a1_ff, 0xc0_61_cb, 0x4f_d2_fd, 0xf6_f5_f4,
];

/// The first one is used until the user picks another. All of them are dark.
pub const SCHEMES: [Scheme; 12] = [
    Scheme::new("RUNOME", [0xff_ff_ff, 0x1d_1d_20, 0xff_ff_ff], RUNOME),
    Scheme::new(
        "Rust",
        [0xea_df_d7, 0x1c_15_12, 0xe0_70_3a],
        [
            0x2a_20_1b, 0xc0_39_2b, 0x8a_9a_5b, 0xd0_8b_2e, 0x6f_8f_a3, 0xb0_62_7a, 0x7f_a3_9a, 0xd9_cb_c0, 0x6b_57_4c,
            0xe0_5a_47, 0xa9_bc_74, 0xed_aa_4a, 0x93_b3_c7, 0xd0_87_99, 0x9f_c4_ba, 0xf7_ef_e9,
        ],
    ),
    Scheme::new("Black", [0xff_ff_ff, 0x00_00_00, 0xff_ff_ff], RUNOME),
    Scheme::new(
        "Ubuntu",
        [0xee_ee_ec, 0x30_0a_24, 0xee_ee_ec],
        [
            0x2e_34_36, 0xcc_00_00, 0x4e_9a_06, 0xc4_a0_00, 0x34_65_a4, 0x75_50_7b, 0x06_98_9a, 0xd3_d7_cf, 0x55_57_53,
            0xef_29_29, 0x8a_e2_34, 0xfc_e9_4f, 0x72_9f_cf, 0xad_7f_a8, 0x34_e2_e2, 0xee_ee_ec,
        ],
    ),
    Scheme::new(
        "Solarized",
        [0x83_94_96, 0x00_2b_36, 0x93_a1_a1],
        [
            0x07_36_42, 0xdc_32_2f, 0x85_99_00, 0xb5_89_00, 0x26_8b_d2, 0xd3_36_82, 0x2a_a1_98, 0xee_e8_d5, 0x00_2b_36,
            0xcb4b16, 0x58_6e_75, 0x65_7b_83, 0x83_94_96, 0x6c_71_c4, 0x93_a1_a1, 0xfd_f6_e3,
        ],
    ),
    Scheme::new(
        "Gruvbox",
        [0xeb_db_b2, 0x28_28_28, 0xeb_db_b2],
        [
            0x28_28_28, 0xcc_24_1d, 0x98_97_1a, 0xd7_99_21, 0x45_85_88, 0xb1_62_86, 0x68_9d_6a, 0xa8_99_84, 0x92_83_74,
            0xfb_49_34, 0xb8_bb_26, 0xfa_bd_2f, 0x83_a5_98, 0xd3_86_9b, 0x8e_c0_7c, 0xeb_db_b2,
        ],
    ),
    Scheme::new(
        "Dracula",
        [0xf8_f8_f2, 0x28_2a_36, 0xf8_f8_f2],
        [
            0x21_22_2c, 0xff_55_55, 0x50_fa_7b, 0xf1_fa_8c, 0xbd_93_f9, 0xff_79_c6, 0x8b_e9_fd, 0xf8_f8_f2, 0x62_72_a4,
            0xff_6e_6e, 0x69_ff_94, 0xff_ff_a5, 0xd6_ac_ff, 0xff_92_df, 0xa4_ff_ff, 0xff_ff_ff,
        ],
    ),
    Scheme::new(
        "Nord",
        [0xd8_de_e9, 0x2e_34_40, 0xd8_de_e9],
        [
            0x3b_42_52, 0xbf_61_6a, 0xa3_be_8c, 0xeb_cb_8b, 0x81_a1_c1, 0xb4_8e_ad, 0x88_c0_d0, 0xe5_e9_f0, 0x4c_56_6a,
            0xbf_61_6a, 0xa3_be_8c, 0xeb_cb_8b, 0x81_a1_c1, 0xb4_8e_ad, 0x8f_bc_bb, 0xec_ef_f4,
        ],
    ),
    Scheme::new(
        "One Dark",
        [0xab_b2_bf, 0x28_2c_34, 0x52_8b_ff],
        [
            0x3f_44_51, 0xe0_6c_75, 0x98_c3_79, 0xe5_c0_7b, 0x61_af_ef, 0xc6_78_dd, 0x56_b6_c2, 0xab_b2_bf, 0x5c_63_70,
            0xe0_6c_75, 0x98_c3_79, 0xe5_c0_7b, 0x61_af_ef, 0xc6_78_dd, 0x56_b6_c2, 0xff_ff_ff,
        ],
    ),
    Scheme::new(
        "Tokyo Night",
        [0xc0_ca_f5, 0x1a_1b_26, 0xc0_ca_f5],
        [
            0x15_16_1e, 0xf7_76_8e, 0x9e_ce_6a, 0xe0_af_68, 0x7a_a2_f7, 0xbb_9a_f7, 0x7d_cf_ff, 0xa9_b1_d6, 0x41_48_68,
            0xf7_76_8e, 0x9e_ce_6a, 0xe0_af_68, 0x7a_a2_f7, 0xbb_9a_f7, 0x7d_cf_ff, 0xc0_ca_f5,
        ],
    ),
    Scheme::new(
        "Catppuccin",
        [0xcd_d6_f4, 0x1e_1e_2e, 0xf5_e0_dc],
        [
            0x45_47_5a, 0xf3_8b_a8, 0xa6_e3_a1, 0xf9_e2_af, 0x89_b4_fa, 0xf5_c2_e7, 0x94_e2_d5, 0xba_c2_de, 0x58_5b_70,
            0xf3_8b_a8, 0xa6_e3_a1, 0xf9_e2_af, 0x89_b4_fa, 0xf5_c2_e7, 0x94_e2_d5, 0xa6_ad_c8,
        ],
    ),
    Scheme::new(
        "Monokai",
        [0xf8_f8_f2, 0x27_28_22, 0xf8_f8_f0],
        [
            0x27_28_22, 0xf9_26_72, 0xa6_e2_2e, 0xf4_bf_75, 0x66_d9_ef, 0xae_81_ff, 0xa1_ef_e4, 0xf8_f8_f2, 0x75_71_5e,
            0xf9_26_72, 0xa6_e2_2e, 0xf4_bf_75, 0x66_d9_ef, 0xae_81_ff, 0xa1_ef_e4, 0xf9_f8_f5,
        ],
    ),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_scheme_is_dark_and_easy_to_read() {
        const MAX_BACKGROUND: f32 = 0.25;
        const MIN_DISTANCE: f32 = 0.35;
        for Scheme { name, colors } in SCHEMES {
            let background = colors.background.brightness();
            assert!(background < MAX_BACKGROUND, "{name}");
            assert!(colors.text.brightness() - background > MIN_DISTANCE, "{name}");
        }
    }

    #[test]
    fn names_are_used_once() {
        let names: HashSet<&str> = SCHEMES.iter().map(|scheme| scheme.name).collect();
        assert_eq!(names.len(), SCHEMES.len());
    }
}
